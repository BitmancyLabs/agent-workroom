//! A task's work as the one commit that is sent somewhere (Push branch, Open draft PR), in the person's own name.
//!
//! **One commit, never the task's own.** The task's branch holds a commit for each turn of its agent, and what one turn
//! wrote and a later one took away (a scratch folder, a file with a secret in it) stands in them for good, though the
//! change the person read no longer has it. A Finish makes one commit for the same reason ([`merge`]). What was
//! there before the task began goes along as it is: the base's own commits, where they are not online yet.
//!
//! **In the person's name**, with their address: a pre-push check for a public remote allows their own. The agent that
//! wrote it is named in an `Assisted-by:` line, by its program ([`Message`]). The task's branch is not touched.
//!
//! **The same every time** for the same work, its date being that of the work's newest commit: the commit a person was
//! shown before a push is the one that goes. A later push of more work goes on top of the last one sent
//! ([`last_sent`]), so it needs no force.

use super::*;
use std::collections::BTreeMap;

/// The name of each account's program, by the account's id, which the commits of its turns are made under.
pub type Programs = BTreeMap<String, String>;

static NO_PROGRAMS: Programs = Programs::new();

/// What a commit made for the project says. An account's id is the person's own word (a customer's name, say) and none of
/// the project's readers' business: each agent is named by its program, and one that `programs` does not know is "Agent".
/// Text alone knows none.
#[derive(Clone, Copy)]
pub struct Message<'a> {
    pub text: &'a str,
    pub programs: &'a Programs,
}

impl<'a> From<&'a str> for Message<'a> {
    fn from(text: &'a str) -> Self {
        let programs = &NO_PROGRAMS;
        Message { text, programs }
    }
}

impl<'a> Message<'a> {
    /// What the message calls the agent whose turns were committed under `id`.
    pub(crate) fn agent(self, id: &str) -> &'a str {
        self.programs.get(id).map_or("Agent", String::as_str)
    }
}

/// Where the commit that was last sent of a branch is kept, for each address it went to (`SENT/PLACE/BRANCH`).
const SENT: &str = "refs/workroom/sent";

/// The commits the work at `tip` stands on: `was`, which the change the person reads is counted from, and where it parted
/// from each of `refs` (the base, the base online). Those that another one of them has already are left out, and so is a
/// ref that is not there.
pub fn stands_on(
    repo: &Path,
    tip: &str,
    was: &str,
    refs: &[String],
) -> Result<Vec<String>, String> {
    let mut on: Vec<String> = Vec::new();
    if !was.is_empty() && is_ancestor(repo, was, tip).unwrap_or(false) {
        on.push(rev_parse(repo, was)?);
    }
    for name in refs {
        if let Ok(there) = rev_parse(repo, name) {
            on.extend(parted_at(repo, tip, &there));
        }
    }
    if on.is_empty() {
        return Err("its work shares no commit with the project's branch".into());
    }
    newest_of(repo, &on)
}

/// Those of `commits` that no other of them has in its history, each once.
fn newest_of(repo: &Path, commits: &[String]) -> Result<Vec<String>, String> {
    let mut args = vec!["merge-base", "--independent"];
    args.extend(commits.iter().map(String::as_str));
    Ok(git(repo, &args)?.lines().map(str::to_string).collect())
}

fn tree_of(repo: &Path, commit: &str) -> Result<String, String> {
    one_line(
        repo,
        &["rev-parse", "--verify", &format!("{commit}^{{tree}}")],
    )
}

/// Keep that `commit` was sent as `branch` to `place`, a word that stands for one address.
pub fn keep_sent(repo: &Path, place: &str, branch: &str, commit: &str) -> Result<(), String> {
    let name = format!("{SENT}/{place}/{branch}");
    git(repo, &["update-ref", &name, commit]).map(|_| ())
}

/// What this program sent last as `branch` to `place`. Only its own word counts ([`keep_sent`]). The branch as git last
/// saw it at a remote says neither who sent it nor to which address: made on top of somebody else's commit, the next one
/// would undo theirs, and on top of what went to another address, it would take that along.
pub fn last_sent(repo: &Path, place: &str, branch: &str) -> Option<String> {
    rev_parse(repo, &format!("{SENT}/{place}/{branch}")).ok()
}

/// Forget what was sent as `branch`, to `place` or (None) to any: it is not there any more, or the name is another
/// branch's now.
pub fn forget_sent(repo: &Path, place: Option<&str>, branch: &str) -> Result<(), String> {
    let kept = git(repo, &["for-each-ref", "--format=%(refname)", SENT])?;
    for name in kept.lines() {
        let of = name
            .strip_prefix(SENT)
            .and_then(|n| n.strip_prefix('/')?.split_once('/'));
        if of.is_some_and(|(at, b)| b == branch && place.is_none_or(|p| p == at)) {
            git(repo, &["update-ref", "-d", name])?;
        }
    }
    Ok(())
}

/// Who made the commits of `tip` that none of `on` has, as lines for a message: each agent as `Assisted-by:`, anybody
/// else but the person and this program as `Co-Authored-By:`.
fn made_by(
    repo: &Path,
    tip: &str,
    on: &[String],
    person: &str,
    message: Message,
) -> Result<Vec<String>, String> {
    let mut args = vec!["log", "--reverse", "--format=%an%x00%ae", tip, "--not"];
    args.extend(on.iter().map(String::as_str));
    let mut lines: Vec<String> = Vec::new();
    for who in git(repo, &args)?.lines() {
        let Some((name, mail)) = who.split_once('\0') else {
            continue;
        };
        let name = name.trim();
        let line = match mail {
            AGENT_EMAIL => format!("Assisted-by: {} (Workroom)", message.agent(name)),
            _ if name.is_empty() => continue,
            EMAIL => continue,
            mail if mail.eq_ignore_ascii_case(person) => continue,
            mail => format!("Co-Authored-By: {name} <{mail}>"),
        };
        if !lines.contains(&line) {
            lines.push(line);
        }
    }
    Ok(lines)
}

/// The commit to send for the work at `tip`: its files, as one commit by `person` (name, mail) that follows `on`, and
/// `last`, the one sent before. `last` itself where it has all of that already; `tip` where nothing in it is new.
/// `tip` has to have each of `on`: what one of them has besides would be undone.
pub fn one_commit_by<'a>(
    repo: &Path,
    tip: &str,
    on: &[String],
    last: Option<&str>,
    message: impl Into<Message<'a>>,
    person: (&str, &str),
) -> Result<String, String> {
    let message = message.into();
    for commit in on {
        if !is_ancestor(repo, commit, tip)? {
            return Err(format!("the work does not have {commit} in it"));
        }
    }
    let mut own = vec!["rev-list", "--count", tip, "--not"];
    own.extend(on.iter().map(String::as_str));
    if one_line(repo, &own)? == "0" {
        return Ok(tip.to_string());
    }
    let tree = tree_of(repo, tip)?;
    let mut parents = on.to_vec();
    if let Some(last) = last {
        parents.insert(0, last.to_string());
        parents = newest_of(repo, &parents)?;
        if parents == [last] && tree_of(repo, last)? == tree {
            return Ok(last.to_string());
        }
        // The one sent before comes first: what is new since then is what the commit shows.
        parents.sort_by_key(|p| p != last);
    }
    let lines = made_by(repo, tip, on, person.1, message)?;
    let text = message.text.trim_end();
    let message = match lines.is_empty() {
        true => format!("{text}\n"),
        false => format!("{text}\n\n{}\n", lines.join("\n")),
    };
    let date = one_line(repo, &["log", "-1", "--format=@%ct %ci", tip])?;
    // The seconds, and the zone they were written in.
    let date = match (date.split(' ').next(), date.rsplit(' ').next()) {
        (Some(at), Some(zone)) => format!("{at} {zone}"),
        _ => date,
    };
    let mut args = vec!["commit-tree", tree.as_str()];
    for p in &parents {
        args.extend(["-p", p.as_str()]);
    }
    args.extend(["-F", "-"]);
    let mut c = command(repo, &args);
    for who in ["AUTHOR", "COMMITTER"] {
        c.env(format!("GIT_{who}_NAME"), person.0)
            .env(format!("GIT_{who}_EMAIL"), person.1)
            .env(format!("GIT_{who}_DATE"), &date);
    }
    Ok(git_fed(c, &args, message)?.trim().to_string())
}

/// [`one_commit_by`] the person, as their git settings name them (this program where they name nobody).
pub fn one_commit<'a>(
    repo: &Path,
    tip: &str,
    on: &[String],
    last: Option<&str>,
    message: impl Into<Message<'a>>,
) -> Result<String, String> {
    let (name, mail) = person_identity(repo);
    one_commit_by(repo, tip, on, last, message, (&name, &mail))
}

/// The first lines of the commits that go along with one that follows `on`, newest first: those no branch of `remote` has
/// as it was last seen, and that were not sent before. None where nothing of `remote` was ever seen.
pub fn goes_along(
    repo: &Path,
    remote: &str,
    on: &[String],
    last: Option<&str>,
) -> Option<Vec<String>> {
    let seen = format!("refs/remotes/{remote}/");
    if git(repo, &["for-each-ref", "--count=1", &seen])
        .ok()?
        .is_empty()
    {
        return None;
    }
    let theirs = format!("--remotes={remote}");
    let mut args = vec!["log", "--first-parent", "--format=%s"];
    args.extend(on.iter().map(String::as_str));
    args.extend(["--not", &theirs]);
    args.extend(last);
    Some(git(repo, &args).ok()?.lines().map(str::to_string).collect())
}

/// The person's own name and mail for git, as their settings give them. None where they give no address: this program
/// is named then.
pub fn person_name(repo: &Path) -> Option<(String, String)> {
    Some(person_identity(repo)).filter(|(_, mail)| mail != EMAIL)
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
