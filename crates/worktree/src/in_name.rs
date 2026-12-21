//! A task's commits in the person's own name, for sending them somewhere (Push branch, Open draft PR). In the task's
//! branch they are by this program, for the agent that made them (`commit_all`), which a person's pre-push check may
//! refuse for a public remote: its list of addresses is the person's own. What goes out is the same history with the
//! person as author and committer, the agent named in an `Assisted-by:` line, and nothing else changed: the same files,
//! messages, dates and shape. The branch itself is not touched.
//!
//! It is the same every time for the same commits (the dates are the commits' own), so the commit a person was shown
//! before a push is the one that goes, and a later push of more work goes on top of the earlier one.

use std::collections::HashMap;

use super::*;

/// One commit as git keeps it: what `commit-tree` needs to make it again.
struct Raw {
    tree: String,
    parents: Vec<String>,
    author: (String, String, String),
    committer: (String, String, String),
    message: String,
}

/// `Name <mail> 1700000000 +0000` as its three parts.
fn who(line: &str) -> Option<(String, String, String)> {
    let (name, rest) = line.split_once(" <")?;
    let (mail, date) = rest.split_once("> ")?;
    Some((name.to_string(), mail.to_string(), date.trim().to_string()))
}

fn read(repo: &Path, sha: &str) -> Result<Raw, String> {
    let text = git(repo, &["cat-file", "commit", sha])?;
    let (head, message) = text.split_once("\n\n").unwrap_or((text.as_str(), ""));
    let mut raw = Raw {
        tree: String::new(),
        parents: Vec::new(),
        author: Default::default(),
        committer: Default::default(),
        message: message.to_string(),
    };
    for line in head.lines() {
        if let Some(t) = line.strip_prefix("tree ") {
            raw.tree = t.to_string();
        } else if let Some(p) = line.strip_prefix("parent ") {
            raw.parents.push(p.to_string());
        } else if let Some(a) = line.strip_prefix("author ") {
            raw.author =
                who(a).ok_or_else(|| format!("commit {sha} has an author git did not write"))?;
        } else if let Some(c) = line.strip_prefix("committer ") {
            raw.committer =
                who(c).ok_or_else(|| format!("commit {sha} has a committer git did not write"))?;
        }
    }
    if raw.tree.is_empty() {
        return Err(format!("commit {sha} could not be read"));
    }
    Ok(raw)
}

/// The commit to send instead of `head`: the commits of `head` that none of `not` (refs, such as the base and the
/// remote's base) has, made again in the name of `person` (name, mail) where this program committed them; the others
/// as they are, on what was made again. `head` itself when nothing is this program's, or `person` is this program.
pub fn in_name_of(
    repo: &Path,
    head: &str,
    not: &[String],
    person: (&str, &str),
) -> Result<String, String> {
    if person.1 == EMAIL {
        return Ok(head.to_string());
    }
    let mut args = vec!["rev-list", "--reverse", "--topo-order", head];
    let known: Vec<String> = not
        .iter()
        .filter(|r| {
            one_line(
                repo,
                &[
                    "rev-parse",
                    "--verify",
                    "--quiet",
                    &format!("{r}^{{commit}}"),
                ],
            )
            .is_ok()
        })
        .cloned()
        .collect();
    if !known.is_empty() {
        args.push("--not");
        args.extend(known.iter().map(String::as_str));
    }
    let mut made: HashMap<String, String> = HashMap::new();
    let mut last = head.to_string();
    for sha in git(repo, &args)?
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
    {
        let raw = read(repo, sha)?;
        let parents: Vec<String> = raw
            .parents
            .iter()
            .map(|p| made.get(p).cloned().unwrap_or_else(|| p.clone()))
            .collect();
        let ours = raw.committer.1 == EMAIL;
        if !ours && parents == raw.parents {
            last = sha.to_string();
            continue;
        }
        let mut message = raw.message.clone();
        let (author, committer) = if ours {
            // The agent that made it stays named in the message.
            if raw.author.1 == AGENT_EMAIL && !raw.author.0.trim().is_empty() {
                let line = format!("Assisted-by: {} (Workroom)", raw.author.0.trim());
                if !message.contains(&line) {
                    message = format!("{}\n\n{line}\n", message.trim_end());
                }
            }
            (
                (
                    person.0.to_string(),
                    person.1.to_string(),
                    raw.author.2.clone(),
                ),
                (
                    person.0.to_string(),
                    person.1.to_string(),
                    raw.committer.2.clone(),
                ),
            )
        } else {
            (raw.author.clone(), raw.committer.clone())
        };
        let mut tree_args = vec!["commit-tree".to_string(), raw.tree.clone()];
        for p in &parents {
            tree_args.push("-p".into());
            tree_args.push(p.clone());
        }
        tree_args.push("-F".into());
        tree_args.push("-".into());
        let tree_args: Vec<&str> = tree_args.iter().map(String::as_str).collect();
        let new = commit_tree(repo, &tree_args, &message, &author, &committer)?;
        made.insert(sha.to_string(), new.clone());
        last = new;
    }
    // rev-list's last commit is `head` whenever `head` is not already in one of `not`.
    Ok(made.get(head).cloned().unwrap_or(last).trim().to_string())
}

/// The commit to send instead of `head`, in the person's own name as their git settings give it (`person_identity`).
pub fn in_persons_name(repo: &Path, head: &str, not: &[String]) -> Result<String, String> {
    let (name, mail) = person_identity(repo);
    in_name_of(repo, head, not, (&name, &mail))
}

/// `commit-tree` with the author and committer given, dates included, and the message on its standard input.
fn commit_tree(
    repo: &Path,
    args: &[&str],
    message: &str,
    author: &(String, String, String),
    committer: &(String, String, String),
) -> Result<String, String> {
    use std::io::Write;
    let at = |d: &str| {
        if d.starts_with('@') {
            d.to_string()
        } else {
            format!("@{d}")
        }
    };
    let mut child = command(repo, args)
        .env("GIT_AUTHOR_NAME", &author.0)
        .env("GIT_AUTHOR_EMAIL", &author.1)
        .env("GIT_AUTHOR_DATE", at(&author.2))
        .env("GIT_COMMITTER_NAME", &committer.0)
        .env("GIT_COMMITTER_EMAIL", &committer.1)
        .env("GIT_COMMITTER_DATE", at(&committer.2))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("git could not be started: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(message.as_bytes());
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("git could not be started: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(format!(
            "git commit-tree failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// The person's own name and mail for git, as their settings give them (this program's when they give none).
pub fn person_name(repo: &Path) -> (String, String) {
    person_identity(repo)
}

/// The commit a ref names.
pub fn rev_parse(repo: &Path, name: &str) -> Result<String, String> {
    one_line(
        repo,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{name}^{{commit}}"),
        ],
    )
    .map_err(|_| format!("{name} is not a commit here"))
}
