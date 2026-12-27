//! A plain folder that starts tracking with git.

use super::*;

/// Whether a folder that is not yet a project's repository can become one by [`start_tracking`]: a folder git does
/// not track, or the top folder of a repository with no commit yet. A folder inside another repository cannot: that
/// repository's top folder is the project, and the error names it.
pub fn can_start_tracking(dir: &Path) -> Result<(), String> {
    match one_line(dir, &["rev-parse", "--show-toplevel"]) {
        Err(_) => Ok(()),
        Ok(top) if std::fs::canonicalize(&top).ok() != std::fs::canonicalize(dir).ok() => Err(
            format!("it is inside the git repository {top}; add that folder instead"),
        ),
        Ok(_) => match one_line(dir, &["rev-parse", "--verify", "-q", "HEAD"]) {
            Err(_) => Ok(()),
            Ok(_) => Err("it is a git repository already".into()),
        },
    }
}

/// The ignore-file line that leaves a build-output folder at `path` (one whose name is in [`BUILD_OUTPUT`]) out:
/// wherever there is one of its name, but for `target`, which is left out only where it is.
pub fn ignore_line(path: &str) -> String {
    match path.rsplit('/').next() {
        Some("target") => format!("/{path}/"),
        name => format!("{}/", name.unwrap_or(path)),
    }
}

/// Make a folder a repository a project can use: `git init` on a branch `main` (unless it is the top of a repository
/// with no commit yet), and a first commit of every file the ignore rules let in, with the person's own name. The
/// folders that tools made ([`BUILD_OUTPUT`]) are left out through the repository's own exclude file, which stays on this
/// machine and is written this once: from then on the repository is the person's. Nothing is sent anywhere. An empty folder gets an empty first commit, since a task starts from a commit.
pub fn start_tracking(dir: &Path, message: &str) -> Result<Repo, String> {
    can_start_tracking(dir)?;
    if one_line(dir, &["rev-parse", "--show-toplevel"]).is_err() {
        git(dir, &["init", "-q", "-b", "main"])?;
    }
    leave_out_build_output(dir)?;
    add_everything(dir, &|args| git(dir, args))?;
    commit_as_person(dir, message, true)?;
    inspect(dir)
}

/// Commit what is staged, with the person's own name: the folder is theirs, and so are its changes.
pub(crate) fn commit_as_person(dir: &Path, message: &str, allow_empty: bool) -> Result<(), String> {
    let (name, email) = person_identity(dir);
    let (user, mail) = (format!("user.name={name}"), format!("user.email={email}"));
    let mut args = vec!["-c", &user, "-c", &mail, "commit", "-q", "--no-verify"];
    if allow_empty {
        args.push("--allow-empty");
    }
    args.extend(["-m", message]);
    git(dir, &args).map(|_| ())
}
