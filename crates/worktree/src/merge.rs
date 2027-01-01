//! The merge into the project, and the base brought into a task's branch.

use super::*;

/// The person's own name and e-mail for git, read with their normal settings (the one call here that reads them:
/// `git config --get` runs nothing). A merge the person asks for carries their name. Falls back to this
/// program's.
pub(super) fn person_identity(repo: &Path) -> (String, String) {
    let get = |key: &str| {
        let mut c = Command::new(GIT);
        c.arg("-C")
            .arg(repo)
            .args(["config", "--get", key])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        for name in ["HOME", "XDG_CONFIG_HOME"] {
            if let Some(v) = std::env::var_os(name) {
                c.env(name, v);
            }
        }
        c.output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty() && !s.contains(['\n', '<', '>']))
    };
    (
        get("user.name").unwrap_or_else(|| NAME.to_string()),
        get("user.email").unwrap_or_else(|| EMAIL.to_string()),
    )
}

/// How bringing the base branch into a task's branch ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Updated {
    UpToDate,
    /// Merged cleanly: the new commit.
    Merged(String),
    /// The merge is left in progress in the worktree: both sides changed these files. Where they are text both sides
    /// are marked in them; of the others, see [`unsettled`].
    Conflicts(Vec<String>),
}

/// Merge `what`, the base branch or a commit made from it, into the task's branch, in the task's worktree. A conflict
/// is left in place for the author to resolve; the next commit there concludes the merge.
pub(crate) fn merge_commit_in(
    worktree: &Path,
    what: &str,
    message: &str,
) -> Result<Updated, String> {
    if let Some(what) = in_progress(worktree) {
        return Err(format!("the task's worktree has {what} in progress"));
    }
    let before = head(worktree)?;
    if parted_at(worktree, &before, what).is_some() {
        keeps_the_copys(worktree, &format!("HEAD...{what}"))?;
    }
    let (code, out, err) = run(
        worktree,
        &[
            "-c",
            &format!("user.name={NAME}"),
            "-c",
            &format!("user.email={EMAIL}"),
            "merge",
            "--no-ff",
            "--no-edit",
            "-m",
            message,
            what,
        ],
    )?;
    if code == 0 {
        let after = head(worktree)?;
        return Ok(if after == before {
            Updated::UpToDate
        } else {
            Updated::Merged(after)
        });
    }
    let settled = settle_alone(worktree, false)?;
    let files = unmerged(worktree)?;
    if merge_head(worktree).is_some() && !files.is_empty() {
        return Ok(Updated::Conflicts(files));
    }
    if settled {
        let (name, mail) = (format!("user.name={NAME}"), format!("user.email={EMAIL}"));
        let id = ["-c", name.as_str(), "-c", mail.as_str()];
        git(
            worktree,
            &[&id[..], &["commit", "-q", "--no-verify", "--no-edit"]].concat(),
        )?;
        return head(worktree).map(Updated::Merged);
    }
    let said = if err.trim().is_empty() { out } else { err };
    let said = format!("git merge failed: {}", said.trim());
    if merge_head(worktree).is_some() {
        take_back(worktree).map_err(|e| format!("{said}, and could not be taken back: {e}"))?;
    }
    Err(said)
}

/// Merge `online`, the commit the remote branch of the base is at, into the task's branch, in the task's worktree: for
/// work finished here that the newest version online changed too, in its own way. A conflict is left for the author.
pub fn merge_online_in(worktree: &Path, online: &str, message: &str) -> Result<Updated, String> {
    merge_commit_in(worktree, online, message)
}

/// The commit of the base's remote branch that `work` has joined ([`merge_online_in`]) and `base` lacks, if there is
/// one. Not where the remote branch only grew since the two parted: `work` has to hold something of it.
pub fn online_in(repo: &Path, base: &str, work: &str) -> Option<String> {
    let up = upstream_of(repo, base)?;
    let joined = parted_at(repo, work, &up.tracking)?;
    let held = is_ancestor(repo, &joined, &format!("refs/heads/{base}")).unwrap_or(true);
    (!held).then_some(joined)
}

/// Have the next commit in `dir` say that it joins `online` too, as a merge of it would. Without that git would find
/// the same two versions apart again the next time the newest version is brought in, or the work is sent there.
pub(crate) fn joins_too(dir: &Path, online: &str) -> Result<(), String> {
    // As a file, where git keeps it: `git update-ref` refuses this name since git 2.47.
    let at = dir.join(one_line(dir, &["rev-parse", "--git-path", "MERGE_HEAD"])?);
    std::fs::write(&at, format!("{online}\n")).map_err(|e| format!("{}: {e}", at.display()))
}

/// Start a finished task's branch again from the tip of the base branch, for more work after its merge. A branch the
/// base already holds (the usual case: it was merged) moves forward to the base's tip with no commit of its own; one
/// the base does not hold (the base was rewritten, say) gets the base merged in, as [`merge_commit_in`] does.
pub fn restart_from_base(worktree: &Path, base: &str, message: &str) -> Result<Updated, String> {
    if let Some(what) = in_progress(worktree) {
        return Err(format!("the task's worktree has {what} in progress"));
    }
    let tip = format!("refs/heads/{base}");
    let held = run(worktree, &["merge-base", "--is-ancestor", "HEAD", &tip])?.0 == 0;
    // Finished as one commit on the base ([`merge`]): the base holds the work, and the task's own commits are kept
    // apart. The branch starts again at the base, rather than bring its old turns back in with a merge; a file
    // changed and not committed stays (`--keep`), or the restart is refused over it.
    let finished = !held
        && !git(
            worktree,
            &[
                "for-each-ref",
                "--format=%(refname)",
                "--contains",
                "HEAD",
                FINISHED,
            ],
        )?
        .trim()
        .is_empty();
    if finished || held {
        keeps_the_copys(worktree, &format!("HEAD..{tip}"))?;
    }
    if finished {
        let before = head(worktree)?;
        git(worktree, &["reset", "--keep", &tip])?;
        let after = head(worktree)?;
        return Ok(if after == before {
            Updated::UpToDate
        } else {
            Updated::Merged(after)
        });
    }
    if !held {
        return merge_commit_in(worktree, &tip, message);
    }
    let before = head(worktree)?;
    git(worktree, &["merge", "--ff-only", "--no-edit", &tip])?;
    let after = head(worktree)?;
    Ok(if after == before {
        Updated::UpToDate
    } else {
        Updated::Merged(after)
    })
}

/// Make a task's worktree again where it was removed (the task was discarded), on the branch it had, with the work
/// that branch holds. A branch that is gone is made again from the base branch. Returns the commit it is at.
pub fn worktree_readd(
    repo: &Path,
    worktree: &Path,
    branch: &str,
    base: &str,
) -> Result<String, String> {
    // A worktree whose folder was removed by hand is still listed until it is pruned, and blocks its branch. Only
    // those beside this one are forgotten (`prune_under`): the others of the repository are the person's.
    if let Some(beside) = worktree.parent() {
        prune_under(repo, beside);
    }
    if !branch_exists(repo, branch) {
        worktree_add(repo, worktree, branch, base)?;
        return head(worktree);
    }
    let wt = worktree.to_string_lossy();
    git(repo, &["worktree", "add", &wt, branch])?;
    head(worktree)
}

/// A path as it is typed after a command in a shell: as it is when it needs no quoting, else in single quotes. Put
/// it after `--` in a git command, or a path that starts with `-` is read as an option.
pub fn shell_word(path: &str) -> String {
    if !path.is_empty()
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-/+=:@,".contains(&b))
    {
        path.to_string()
    } else {
        format!("'{}'", path.replace('\'', r"'\''"))
    }
}

/// A list of paths in words, the first few of them, and how many more.
pub(crate) fn some_paths(paths: &[String]) -> String {
    const SHOWN: usize = 8;
    let mut words: Vec<String> = paths.iter().take(SHOWN).cloned().collect();
    if paths.len() > SHOWN {
        words.push(format!("{} more", paths.len() - SHOWN));
    }
    match words.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Why a merge into what `repo` has checked out would walk over work of the person's that is in no commit: the files
/// the merge would write (`range`, two commits as `git diff` takes them) that are changed there (or new there, not
/// ignored), and what the ignore rules leave out there and git would write over without a word ([`never_saved`]), in words
/// that say what to do. None when nothing is in the way.
pub(crate) fn in_the_way(repo: &Path, range: &str, again: &str) -> Result<Option<String>, String> {
    let writes = changed_since(repo, range)?;
    if writes.is_empty() {
        return Ok(None);
    }
    let changed = changed_since(repo, "HEAD")?;
    let new = untracked_files(repo)?;
    let changed: Vec<String> = changed.into_iter().filter(|f| writes.contains(f)).collect();
    let new: Vec<String> = new.into_iter().filter(|f| writes.contains(f)).collect();
    let unsaved = never_saved(repo, range)?;
    if changed.is_empty() && new.is_empty() {
        return Ok((!unsaved.is_empty()).then(|| {
            format!(
                "Not merged: {}. Nothing was changed",
                never_saved_words(repo, &unsaved, again)
            )
        }));
    }
    let mut words = vec![
        "Not merged: the project folder has changes that are in no commit, to files this merge would change"
            .to_string(),
    ];
    if !changed.is_empty() {
        let quoted: Vec<String> = changed.iter().map(|f| shell_word(f)).collect();
        words.push(format!(
            "Changed there: {}. Put them back as they were committed with `git restore --staged --worktree -- {}` in the project folder, or commit them",
            some_paths(&changed),
            quoted.join(" ")
        ));
    }
    if !new.is_empty() {
        words.push(format!(
            "New there, not committed: {}. Move them out of the project folder, or commit them",
            some_paths(&new)
        ));
    }
    if !unsaved.is_empty() {
        words.push(format!(
            "There, in no commit because an ignore rule leaves them out: {}. Move or rename them, or they would be written over for good",
            some_paths(&unsaved)
        ));
    }
    words.push(format!("Then {again}. Nothing was changed"));
    Ok(Some(words.join(". ")))
}

/// Put a task's work on the base branch, in the project's own folder, as ONE new commit on the base (a squash merge):
/// the person's name on it, and each other author of the task's commits named in a `Co-Authored-By` line, an agent by its
/// program ([`Message`]). The base
/// branch must be the one checked out there. `commit` is the full hash of what the person read: work that reached
/// the task's branch after it does not come along. A merge that does not go through is taken back.
///
/// One commit, not the task's own: the task's branch holds a commit for each turn of its agent, Workroom's own
/// steps, and what one turn wrote and a later one took away (a scratch folder, a file with a secret in it) would stay
/// in the project's history, and go with every push of it, though the change the person read no longer has it.
///
/// `was` is the commit the task's change is counted from: where the base let go of it, only the change since then goes
/// onto the base ([`own_change`]), not what the old base held besides.
///
/// Work that joined the newest version online ([`merge_online_in`]) brings it along: the commit follows both.
pub fn merge<'a>(
    repo: &Path,
    base: &str,
    was: &str,
    commit: &str,
    message: impl Into<Message<'a>>,
) -> Result<String, NotMerged> {
    let own = own_change(repo, was, base, commit)?;
    let message = finish_message(repo, base, was, commit, message.into())?;
    let (how, online) = match own {
        Some(_) => (How::Pick, None),
        None => (How::Squash, online_in(repo, base, commit)),
    };
    let what = own.as_deref().unwrap_or(commit);
    let online = online.as_deref();
    merge_with(repo, base, what, &message, "finish again", how, online)
}

/// The message of the commit [`merge`] makes: `message`, and a `Co-Authored-By` line for each author of the task's
/// commits but the person.
pub(crate) fn finish_message(
    repo: &Path,
    base: &str,
    was: &str,
    commit: &str,
    message: Message,
) -> Result<String, String> {
    let (_, email) = person_identity(repo);
    let tip = head_of(repo, base)?;
    let since = if base_let_go_of(repo, was, base, &tip, commit)? {
        was
    } else {
        &tip
    };
    // Whoever wrote what is online already has it under their own name there.
    let online = online_in(repo, base, commit);
    let others = authors_besides(repo, since, commit, online.as_deref(), &email, message)
        .unwrap_or_default();
    let text = message.text;
    if others.is_empty() {
        return Ok(text.to_string());
    }
    let lines: Vec<String> = others
        .iter()
        .map(|a| format!("Co-Authored-By: {a}"))
        .collect();
    Ok(format!("{text}\n\n{}", lines.join("\n")))
}

/// Why a merge into the project did not happen. Nothing changed there, or the words say that it could not be taken back.
#[derive(Debug, PartialEq, Eq)]
pub enum NotMerged {
    /// Both sides changed these files, and git could not join them.
    Clash(Vec<String>),
    /// In words to act on.
    Other(String),
}

impl NotMerged {
    /// In words, with a name for what was to come in.
    pub fn words(self, theirs: &str, base: &str) -> String {
        match self {
            NotMerged::Clash(files) => format!(
                "{theirs} conflicts with {base} in: {}. The merge was taken back; nothing changed in the project folder",
                files.join(", ")
            ),
            NotMerged::Other(why) => why,
        }
    }
}

impl From<String> for NotMerged {
    fn from(why: String) -> Self {
        NotMerged::Other(why)
    }
}

/// How a commit goes onto the base.
#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    /// A merge commit.
    Merge,
    /// What a merge would bring, as one new commit.
    Squash,
    /// The commit's own change, as one new commit.
    Pick,
}

/// The authors of the commits `since..commit`, as `Name <email>`, first seen first, leaving out `email` (the person)
/// and the commits of `online`. An agent has the name that `message` gives it.
fn authors_besides(
    repo: &Path,
    since: &str,
    commit: &str,
    online: Option<&str>,
    email: &str,
    message: Message,
) -> Result<Vec<String>, String> {
    let range = format!("{since}..{commit}");
    let not_online = online.map(|o| format!("^{o}"));
    let mut args = vec!["log", "--reverse", "--format=%an <%ae>", &range];
    args.extend(not_online.as_deref());
    let out = git(repo, &args)?;
    let mut seen: Vec<String> = Vec::new();
    for line in out.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (name, theirs) = line
            .rsplit_once('<')
            .map(|(name, e)| (name.trim(), e.trim_end_matches('>')))
            .unwrap_or_default();
        let line = match theirs {
            AGENT_EMAIL => format!("{} <{AGENT_EMAIL}>", message.agent(name)),
            _ => line.to_string(),
        };
        if !theirs.eq_ignore_ascii_case(email) && !seen.contains(&line) {
            seen.push(line);
        }
    }
    Ok(seen)
}

/// A merge commit of `commit` into the base branch, with the words for what to do once the way is clear (`again`,
/// "press Update again").
pub(crate) fn merge_in(
    repo: &Path,
    base: &str,
    commit: &str,
    message: &str,
    again: &str,
) -> Result<String, NotMerged> {
    merge_with(repo, base, commit, message, again, How::Merge, None)
}

/// Whether the project's own folder has `base` checked out, and nothing of the person's in progress. `again`: what they
/// are told to do once it is so.
pub fn is_free(repo: &Path, base: &str, again: &str) -> Result<(), String> {
    let current = one_line(repo, &["symbolic-ref", "--short", "-q", "HEAD"]).unwrap_or_default();
    if current != base {
        return Err(format!(
            "the project folder has {} checked out, not the base branch {base}; check out {base} there and {again}",
            if current.is_empty() { "no branch" } else { &current }
        ));
    }
    // The project folder is the person's. Whatever they have under way there is not this program's to end.
    if let Some(what) = in_progress(repo) {
        return Err(format!(
            "the project folder has {what} of its own in progress; finish or abort it there, then {again}. Nothing was changed"
        ));
    }
    Ok(())
}

/// The files with a change that is staged in `repo` and in no commit.
pub fn staged(repo: &Path) -> Result<Vec<String>, String> {
    names(
        repo,
        &["diff", "--cached", "--name-only", "--no-renames", "-z"],
    )
}

/// Whether the project's own folder can take `commit` onto `base` now: the base is checked out there, and nothing of
/// the person's is in progress or in the way. `again`: what they are told to do once it is clear.
pub fn takes_a_merge(repo: &Path, base: &str, commit: &str, again: &str) -> Result<(), NotMerged> {
    takes(repo, base, commit, How::Merge, None, again)
}

/// [`takes_a_merge`] for what [`merge`] would put there of `commit`, a task's work counted from `was`, and whether
/// nothing is staged there. It only looks: asked again and again, it leaves nothing in the repository.
pub fn takes_a_finish(
    repo: &Path,
    base: &str,
    was: &str,
    commit: &str,
    again: &str,
) -> Result<(), NotMerged> {
    let tip = head_of(repo, base)?;
    if base_let_go_of(repo, was, base, &tip, commit)? {
        // The same files as in the commit of [`own_change`], which is not made for a question.
        let own = format!("{was}..{commit}");
        return takes(repo, base, commit, How::Pick, Some(own), again);
    }
    takes(repo, base, commit, How::Squash, None, again)
}

/// Whether a plain folder whose history Workroom keeps can take `commit` now ([`keep_work`]). The person's edits are in
/// nobody's way there, as they are saved first; a file that is left out of what is saved is. Not one whose disk may be away.
pub fn takes_a_keep(folder: &Path, base: &str, commit: &str, again: &str) -> Result<(), String> {
    is_free(folder, base, again)?;
    is_in_place(folder).map_err(|e| format!("{e}, then {again}"))?;
    let unsaved = never_saved(folder, &format!("HEAD...{commit}"))?;
    if unsaved.is_empty() {
        return Ok(());
    }
    Err(never_saved_words(folder, &unsaved, again))
}

/// `range`: what is written, as two commits for `git diff`, where that is not what `commit` changed since it left the
/// base. For a pick it is: counted from where the two sides parted, it would leave out what the base let go of, and add
/// to it.
fn takes(
    repo: &Path,
    base: &str,
    commit: &str,
    how: How,
    range: Option<String>,
    again: &str,
) -> Result<(), NotMerged> {
    if !matches!(commit.len(), 40 | 64) || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("{commit:?} is not the full hash of a commit").into());
    }
    is_free(repo, base, again)?;
    // So are the edits there that are in no commit. Git would refuse the merge over them in words of its own; the
    // person is told which files, and how to go on, before anything is tried.
    let writes = range.unwrap_or_else(|| format!("HEAD...{commit}"));
    if let Some(why) = in_the_way(repo, &writes, again)? {
        return Err(NotMerged::Other(why));
    }
    if how == How::Merge {
        return Ok(());
    }
    // One new commit takes in all that is staged: git itself refuses a squash then, but not one of work that started
    // from the newest base, nor a pick.
    let staged = staged(repo)?;
    if staged.is_empty() {
        return Ok(());
    }
    Err(format!(
        "the project folder has changes that are staged and in no commit: {}. Commit them or unstage them there, then {again}. Nothing was changed",
        some_paths(&staged)
    )
    .into())
}

/// [`merge`] (one new commit on the base, which follows `online` too) or [`merge_in`] (a merge commit).
fn merge_with(
    repo: &Path,
    base: &str,
    commit: &str,
    message: &str,
    again: &str,
    how: How,
    online: Option<&str>,
) -> Result<String, NotMerged> {
    // A pick writes the one commit's own change.
    let range = (how == How::Pick).then(|| format!("{commit}^1..{commit}"));
    takes(repo, base, commit, how, range, again)?;
    let mine = edited(repo)?;
    let (name, email) = person_identity(repo);
    let (user, mail) = (format!("user.name={name}"), format!("user.email={email}"));
    let id = ["-c", user.as_str(), "-c", mail.as_str()];
    let result = if how == How::Merge {
        let merge = ["merge", "--no-ff", "--no-edit", "-m", message, commit];
        git(repo, &[&id[..], &merge].concat())
    } else {
        // The change is staged by git's own merge (so a conflict is found as git finds it), then committed once.
        // `--allow-empty`: work the base already holds still ends in a commit that says the task was finished.
        let staging: &[&str] = match how {
            How::Pick => &["cherry-pick", "--no-commit", commit],
            _ => &["merge", "--squash", "--no-commit", commit],
        };
        git(repo, &[&id[..], staging].concat()).and_then(|_| {
            if let Some(online) = online {
                joins_too(repo, online)?;
            }
            let conclude = ["commit", "--allow-empty", "--no-edit", "-m", message];
            git(repo, &[&id[..], &conclude].concat())
        })
    };
    match result {
        Ok(_) => Ok(one_line(repo, &["rev-parse", "HEAD"])?),
        Err(why) => Err(not_merged(repo, how, &mine, &why)),
    }
}

/// Take back a merge of [`merge_with`] that did not go through, for `why`, and say so, or that it could not be. `mine`: the
/// files the person had [`edited`] before.
fn not_merged(repo: &Path, how: How, mine: &[String], why: &str) -> NotMerged {
    // No merge was in progress before this call, so one that is in progress now is this call's own. A squash leaves no
    // MERGE_HEAD: what it staged is taken back the same way, keeping the person's edits.
    let files = unmerged(repo).unwrap_or_default();
    if how != How::Merge || merge_head(repo).is_some() {
        if let Err(e) = take_back_but(repo, mine) {
            return NotMerged::Other(format!(
                "the merge did not go through, and could not be taken back: {e}. Some of it is in the project folder \
                 still: `git status` there shows what, and `git reset --merge` there takes it back"
            ));
        }
    }
    if files.is_empty() {
        NotMerged::Other(format!(
            "the merge did not go through and was taken back: {why}"
        ))
    } else {
        NotMerged::Clash(files)
    }
}

/// Take back an update that is in progress in a task's worktree: its files are as they were before it.
pub fn leave_update(worktree: &Path) -> Result<(), String> {
    if merge_head(worktree).is_none() {
        return Err("no update is in progress there".into());
    }
    take_back(worktree)
}
