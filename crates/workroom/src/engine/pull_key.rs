//! Which sign-in GitHub is asked with about a project's pull requests (`folders.finish_key`): the one `gh` has, or, where
//! that one may not do it, the one git sends this project's work with. The two are often not the same: a key made for
//! chosen repositories may push and open pull requests in one place, while `gh` is signed in with another that only reads.
//!
//! - **Looked at when the person turns the setting on**, never in the middle of a Finish ([`Engine::pull_key_for`]). What
//!   GitHub says of a repository is what the account may do there, not what its key may. So it is asked for what it can only
//!   refuse, and by how it refuses it says which: a pull request of a branch into itself, and a branch at no commit. Nothing
//!   is made there.
//! - **`gh`'s own comes first.** Git's is used only where GitHub refused that one or it has none, and the settings and the
//!   record say so.
//! - **Git's is asked of git each time**, for the address the project's work is pushed to (`git credential fill`), without a
//!   question to anybody. It must be an https address of this very repository. It is kept nowhere: one `gh` command about
//!   this repository is given it, and no agent, no log and no message is (`Engine::ci_run_with`).
//!
//! Area: Finish.

use super::check_ci::github_repo;
use super::finish_pull::{not_set, said_no, There};
use super::pull_host::Repo;
use super::*;

/// What `folders.finish_key` says where it is git's.
const GITS: &str = "git";
/// How long git may take to say its sign-in: a program that keeps it may be asked first.
const ASK_GIT: Duration = Duration::from_secs(30);
/// No commit has this name.
const NO_COMMIT: &str = "0000000000000000000000000000000000000000";

/// The sign-in a repository on GitHub is asked with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Key {
    /// The one `gh` has.
    Own,
    /// The one git uses for this remote.
    Gits(String),
}

impl Key {
    /// As the project says. One whose remote is gone is still git's, and then there is none.
    pub fn of(project: &Value) -> Key {
        if project["finish_key"] != GITS {
            return Key::Own;
        }
        Key::gits(Path::new(project.folder()), project.base_branch())
    }

    fn gits(dir: &Path, base: &str) -> Key {
        Key::Gits(worktree::push_remote(dir, base).map_or_else(String::new, |(remote, _)| remote))
    }

    /// What the project keeps of it.
    pub fn kept(&self) -> &'static str {
        match self {
            Key::Own => "",
            Key::Gits(_) => GITS,
        }
    }

    /// For the record.
    pub fn words(&self) -> &'static str {
        match self {
            Key::Own => "the sign-in of gh",
            Key::Gits(_) => "the sign-in git uses for this repository",
        }
    }
}

/// What a sign-in may do of what is wanted: all of it, or what it may not, as a sentence says it before the repository.
type May = Result<(), &'static str>;

/// Whether GitHub let a request in that has nothing it could do. An error: it said neither.
fn let_in(said: Result<String, String>) -> Result<bool, String> {
    let why = match said {
        Ok(_) => return Err("GitHub took a request that it should have refused".into()),
        Err(why) => why,
    };
    let small = why.to_lowercase();
    match () {
        () if small.contains("(http 422)") => Ok(true),
        () if small.contains("rate limit") => Err(why),
        () if ["(http 403)", "(http 404)"]
            .iter()
            .any(|w| small.contains(w)) =>
        {
            Ok(false)
        }
        () => Err(why),
    }
}

/// Whether `gh` has no sign-in that GitHub takes, so that another may be tried: not where GitHub could not be asked.
fn has_none(why: &str) -> bool {
    let small = why.to_lowercase();
    ["gh auth login", "not signed in", "(http 401)"]
        .iter()
        .any(|w| small.contains(w))
}

/// The sign-in in git's answer, once it is all there.
fn in_answer(heard: &[u8]) -> Option<String> {
    let end = heard.iter().rposition(|b| *b == b'\n')?;
    let text = std::str::from_utf8(&heard[..end]).ok()?;
    let key = text.lines().find_map(|l| l.strip_prefix("password="))?;
    let fine = !key.is_empty() && key.bytes().all(|b| b.is_ascii_graphic());
    fine.then(|| key.to_string())
}

/// Whether git signs in at this address over https to this repository on github.com, and nowhere else.
fn is_address_of(url: &str, repo: &Repo) -> bool {
    let host = url
        .strip_prefix("https://")
        .and_then(|rest| rest.split('/').next())
        .and_then(|host| host.rsplit('@').next());
    host.is_some_and(|h| h.eq_ignore_ascii_case("github.com"))
        && !url.contains(|c: char| c.is_control() || c.is_whitespace())
        && github_repo(url).is_some_and(|(owner, name)| {
            owner.eq_ignore_ascii_case(&repo.owner) && name.eq_ignore_ascii_case(&repo.name)
        })
}

impl Engine {
    /// What `gh` is given in place of its own sign-in when it is asked about this repository; nothing where its own is used.
    pub(super) fn pull_sign_in(&self, dir: &Path, repo: &Repo) -> Result<Option<String>, String> {
        let Key::Gits(remote) = &repo.key else {
            return Ok(None);
        };
        let none = || {
            format!(
                "git has no sign-in for {} on this computer that can be used for pull requests",
                repo.words()
            )
        };
        let url = worktree::push_address(dir, remote).filter(|url| is_address_of(url, repo));
        let ask = format!("url={}\n\n", url.ok_or_else(none)?);
        // Nobody is there to answer: a window that asks for a name would wait, and so would a terminal.
        let env = [
            ("GIT_TERMINAL_PROMPT", "0".to_string()),
            ("GCM_INTERACTIVE", "never".to_string()),
            ("GIT_ASKPASS", String::new()),
        ];
        let git = Path::new("git");
        let args = ["credential", "fill"];
        crate::ask::ask_in_words(git, &args, ASK_GIT, &env, dir, &ask, in_answer)
            .map(Some)
            .map_err(|_| none())
    }

    /// What this sign-in may do in the repository. An error: GitHub could not be asked with it.
    fn pull_key_may(&self, there: &There, repo: &Repo, rules: bool) -> Result<May, String> {
        let (dir, at) = (there.dir.as_path(), format!("repos/{}", repo.words()));
        if !self.pull_may_send(dir, repo)? {
            return Ok(Err("send work to"));
        }
        let (head, base) = (
            format!("head={}", there.base()),
            format!("base={}", there.base()),
        );
        let title = "title=May this sign-in open pull requests?";
        let pulls = format!("{at}/pulls");
        let args = ["-X", "POST", &pulls, "-f", title, "-f", &head, "-f", &base];
        if !let_in(self.pull_ask(dir, repo, &args))? {
            return Ok(Err("open pull requests in"));
        }
        if rules {
            let (refs, sha) = (format!("{at}/git/refs"), format!("sha={NO_COMMIT}"));
            let name = "ref=refs/heads/workroom-may-this-sign-in-merge";
            let args = ["-X", "POST", &refs, "-f", name, "-f", &sha];
            if !let_in(self.pull_ask(dir, repo, &args))? {
                return Ok(Err("have GitHub merge work in"));
            }
        }
        Ok(Ok(()))
    }

    /// The sign-in that may do there what the person is turning on, or why none may. `rules`: GitHub is to merge by itself.
    pub(super) fn pull_key_for(&self, there: &There, rules: bool) -> R<Key> {
        let name = there.repo.words();
        let with = |key: &Key| {
            let repo = Repo {
                key: key.clone(),
                ..there.repo.clone()
            };
            self.pull_key_may(there, &repo, rules)
        };
        let own = with(&Key::Own);
        let could_not = |why: &str| {
            not_set(format!(
                "GitHub could not be asked about {name} ({}). Sign in with `gh auth login`, or try again later.",
                said_no(why)
            ))
        };
        match &own {
            Ok(Ok(())) => return Ok(Key::Own),
            Err(why) if !has_none(why) => return Err(could_not(why)),
            _ => {}
        }
        let gits = Key::Gits(there.up.remote.clone());
        let its = with(&gits);
        if let Ok(Ok(())) = its {
            return Ok(gits);
        }
        let not = match &own {
            Ok(Err(not)) => not,
            Err(why) => return Err(could_not(why)),
            Ok(Ok(())) => return Ok(Key::Own),
        };
        let nor = match its {
            Ok(_) => "Nor may the sign-in git uses for it.",
            Err(_) => "Git has no other sign-in for it that could be used.",
        };
        Err(not_set(format!(
            "the sign-in of gh may not {not} {name}. {nor} A key made for chosen \
             repositories needs \u{201c}Contents\u{201d} and \u{201c}Pull requests\u{201d} set to Read and write there.",
        )))
    }
}

#[cfg(test)]
#[path = "pull_key_tests.rs"]
mod tests;
