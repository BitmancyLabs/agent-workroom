//! Finished work that goes in through a pull request online, where a project says so (`folders.finish_by`, off unless the
//! person turns it on): Finish sends the work, somebody merges it there, and only then is it in the project here.
//!
//! - **Only a person sends.** It is their Finish, by the page or `workroom task finish`, and the request names the
//!   repository they were shown ([`Engine::finish_shown`]). No tool of an agent's and no step of a workflow comes here,
//!   and work that an agent combined is always shown first (`finish_combine.rs`).
//! - **What was read, as one commit** in the person's name on the newest version online (`worktree::for_online`). The
//!   commits of the task's turns stay here: a file that one turn wrote and a later one took out is in nothing sent. Work
//!   of the project's own that is not online yet does not go along unseen: the Finish is refused and names it.
//! - **Nothing online is written over.** Each pull request has a branch of its own, and more work for it follows what is
//!   there. What others added there has to be in the task first ([`Engine::pull_added_in`]).
//! - **The project here does not change** until the pull request is merged. Then it moves forward to the version online,
//!   which has the work, and the task is finished as after any Finish (`pull_follow.rs`).
//! - **Nobody waits in line behind it.** Sent, the task leaves the line of finished work (`finish_line.rs`) and has a row
//!   in `pull_requests` instead: which pull request, the commit read (`seen`), the commit sent (`sent`), the same two of each
//!   earlier Finish that went into it (`earlier`: it may be merged without the last), and how it stands.
//!   An earlier Workroom, which knows no such row, sees a task that is ready.
//!
//! A row is `sending` before anything is sent, with the commit and the branch in it, and so until the pull request is
//! known. A stop in between leaves the task in the line, whose next look goes on from what the row says: what was pushed
//! is pushed again, which changes nothing, and a pull request of that branch is looked for before one is opened.
//! Then it is `open`, and at last `merged` or `closed`.
//!
//! Area: Finish.

use super::check_ci::github_repo;
use super::maker::Sender;
use super::pull_files::{self, Merges};
use super::pull_host::{Is, Pull, Repo};
use super::pull_key::Key;
use super::pull_stands::{over, rows_sql, stands, unknown, Stands, ELSEWHERE};
use super::pull_text::Words;
use super::*;
use std::time::Instant;

/// What `folders.finish_by` says where finished work goes in through a pull request; empty where it goes in here.
pub(super) const ONLINE: &str = "pull_request";
/// How long the fetch before a Finish may take. A person waits for it.
pub(super) const FETCH: Duration = Duration::from_secs(60);
/// How many of the project's own commits a refusal names.
const NAMED: usize = 3;
/// How many names are tried for a branch that is not there yet.
const NAMES: usize = 50;
/// What gh and git say, in small letters, where GitHub could not be reached.
pub(super) const NO_ANSWER: [&str; 9] = [
    "error connecting to",
    "could not resolve host",
    "no such host",
    "no route to host",
    "network is unreachable",
    "connection reset",
    "connection refused",
    "timed out",
    "timeout",
];

/// What this Workroom keeps in memory of the pull requests it follows.
#[derive(Default)]
pub(super) struct Pulls {
    /// When a project's are looked at next, and which are looked at now.
    pub(super) next: Mutex<HashMap<i64, Instant>>,
    pub(super) looking: Mutex<HashSet<i64>>,
    /// Held while GitHub is told whether to merge a task's by itself: what it was told last is what holds.
    telling: Mutex<HashMap<i64, Arc<Mutex<()>>>>,
    /// Commits seen in a pull request that have nothing but what the person sent, each with what that was.
    pub(super) read: Mutex<HashSet<(String, String)>>,
    /// The tasks whose pull request GitHub was found not to merge by itself any more, at one look so far, each with
    /// when GitHub was told last.
    pub(super) out: Mutex<HashMap<i64, i64>>,
    /// The program that stands in for `gh` in a test.
    #[cfg(test)]
    pub(super) stands_in: Mutex<Option<String>>,
}

impl Pulls {
    pub(super) fn telling(&self, task_id: i64) -> Arc<Mutex<()>> {
        lock(&self.telling).entry(task_id).or_default().clone()
    }

    pub(super) fn gh(&self) -> String {
        #[cfg(test)]
        if let Some(program) = lock(&self.stands_in).clone() {
            return program;
        }
        "gh".into()
    }
}

fn int(row: &Value, key: &str) -> i64 {
    row[key].as_i64().unwrap_or(0)
}

fn text<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key].as_str().unwrap_or("")
}

/// Does the project's finished work go in through a pull request?
pub(super) fn goes_online(project: &Value) -> bool {
    project["finish_by"] == ONLINE
}

/// Does GitHub merge that by itself once its rules are met (`pull_rules.rs`)?
pub(super) fn by_itself(project: &Value) -> bool {
    goes_online(project) && project["finish_merge"] == pull_rules::RULES
}

/// Where a project's finished work goes online.
pub(super) struct There {
    pub dir: PathBuf,
    /// The branch online that the project's own follows.
    pub up: worktree::Upstream,
    pub repo: Repo,
}

impl There {
    /// The branch online that the work is to be merged into.
    pub fn base(&self) -> &str {
        self.up.branch.trim_start_matches("refs/heads/")
    }
}

/// Why a project's finished work cannot go online.
enum NotThere {
    /// It has no copy online: there is nothing to say of it.
    NoCopy,
    /// It has one on a host that is not known here.
    Elsewhere,
}

fn there_of(project: &Value) -> Result<There, NotThere> {
    let (dir, base) = (Path::new(project.folder()), project.base_branch());
    if project["kind"] == chats::CHATS || kept::is_kept(project) || base.is_empty() {
        return Err(NotThere::NoCopy);
    }
    let up = worktree::upstream_of(dir, base).ok_or(NotThere::NoCopy)?;
    let (remote, url) = worktree::push_remote(dir, base).ok_or(NotThere::NoCopy)?;
    let (owner, name) = github_repo(&url).ok_or(NotThere::Elsewhere)?;
    // What is pushed has to be where the pull request is looked for.
    let elsewhere = worktree::pushes_to(dir, &remote)
        .iter()
        .any(|to| github_repo(to).as_ref() != Some(&(owner.clone(), name.clone())));
    if elsewhere
        || remote != up.remote
        || !publish::plain(up.branch.trim_start_matches("refs/heads/"))
    {
        return Err(NotThere::Elsewhere);
    }
    Ok(There {
        dir: dir.to_path_buf(),
        up,
        repo: Repo {
            owner,
            name,
            key: Key::of(project),
        },
    })
}

/// The repository a row's pull request is in, asked as its project says.
pub(super) fn repo_of(row: &Value, project: &Value) -> Option<Repo> {
    let (owner, name) = text(row, "repo").split_once('/')?;
    Some(Repo {
        owner: owner.into(),
        name: name.into(),
        key: Key::of(project),
    })
}

/// What a pull request is called.
fn named(row: &Value) -> String {
    format!("pull request #{}", int(row, "number"))
}

/// What is said of the one in the repository before, when the task's work goes to another one now.
fn stays_there(row: &Value) -> String {
    format!(
        " Its earlier {} in {} is not followed any more: close it there if nobody is to merge it.",
        named(row),
        text(row, "repo")
    )
}

/// The refusal to let go one that was merged there.
fn on_its_way(row: &Value) -> Refusal {
    let why = "was merged online, so its work is on its way into the project here";
    conflict(format!("{} {why}", named(row)))
}

/// The same at the beginning of a sentence.
fn upper(mut words: String) -> String {
    words[..1].make_ascii_uppercase();
    words
}

/// Who merges it there: GitHub, a person for the files `held`, or somebody.
pub(super) fn who_merges_it(rules: bool, held: &str) -> String {
    match (rules, held) {
        (true, _) => "GitHub merges it by itself once its rules are met".into(),
        (_, "") => "Somebody merges it there".into(),
        (_, held) => format!("A person merges it online, because it changes {held}"),
    }
}

/// How a task's pull request reads: in few words, and why.
pub(super) fn words(row: &Value) -> (String, String) {
    let (it, by) = (named(row), text(row, "ended_by"));
    let who = |did: &str| {
        if by.is_empty() {
            did.to_string()
        } else {
            format!("{did} by {by}")
        }
    };
    match text(row, "state") {
        "closed" => (
            format!("{} online, not merged", who("Closed")),
            "Nothing of it is in the project. Finish it again to open a new pull request, write to its agent, or discard it".into(),
        ),
        "merged" if over(row) => (
            format!("Merged online, but not into {}", text(row, "base")),
            format!(
                "{} online does not have it: it went into another branch, or was taken out again. When {0} has it, this task \
                 is finished by itself. Or finish it again, or stop waiting for it",
                text(row, "base")
            ),
        ),
        "merged" if text(row, "way") == "folder" => (
            "Merged online, not here yet".into(),
            format!("What was merged could not be brought in: {}. Workroom tries it again by itself", text(row, "why")),
        ),
        "merged" if text(row, "way") == "line" => {
            ("Merged online, and waits here".into(), text(row, "why").to_string())
        }
        "merged" => (
            "Merged online".into(),
            "It comes into the project here in a moment".into(),
        ),
        _ if stands(row) == Stands::MovedOn => (
            format!("An earlier part of it is online in {it}"),
            "Finish adds what came since to the same one".into(),
        ),
        _ => {
            if unknown(row) {
                return (
                    format!("Not known how {it} stands"),
                    format!("GitHub could not be asked for more than a day: {}. Workroom asks again by itself", text(row, "why")),
                );
            }
            let own = pull_failed::again_words(row).or_else(|| pull_rules::words(row));
            if let Some(own) = own.or_else(|| pull_failed::words(row)) {
                return own;
            }
            let held = text(row, "person_merges");
            let person = who_merges_it(false, held);
            let waits = match text(row, "way") {
                pull_rules::PERSON => {
                    return (
                        format!("Waits for a person to merge it online, because it changes {held}"),
                        "Its checks there passed, or none has shown so far. If GitHub asks for a review, that comes first. Merge it in its pull request".into(),
                    )
                }
                pull_rules::BY_GITHUB => who_merges_it(true, held),
                pull_rules::UNSEEN => format!(
                    "{person}. Workroom can't see whether its checks there have ended: look at its pull request"
                ),
                "" if !held.is_empty() => {
                    format!("{person}. Nothing is to be done while its checks run there")
                }
                _ => String::new(),
            };
            if !waits.is_empty() {
                let here = "The project here stays as it is until it is merged";
                return ("Waits online".into(), format!("{waits}. {here}"));
            }
            let (short, why) = match text(row, "way") {
                "clash" => (
                    "Clashes with newer work online",
                    "Bring it up to date: its agent combines the two, you look at the result, and Finish adds it to the same pull request",
                ),
                "check" => (
                    "A check failed online",
                    "Look there at what failed. Write to its agent, then finish it again: that adds to the same pull request",
                ),
                "review" => (
                    "Changes were asked for online",
                    "Read there what somebody asked for. Write to its agent, then finish it again: that adds to the same pull request",
                ),
                "behind" => (
                    "Newer work went in online before it",
                    "GitHub wants it up to date first. Bring it up to date, then finish it again: that adds to the same pull request",
                ),
                "queued" => (
                    "Waits online",
                    "It is in GitHub's own line to be merged. The project here stays as it is until then",
                ),
                _ => (
                    "Waits online",
                    "Somebody merges it there. The project here stays as it is until then",
                ),
            };
            (short.into(), why.into())
        }
    }
}

/// What is said of a task whose pull request was merged, by its row; None for another.
pub(super) fn merged_words(row: &Value) -> Option<String> {
    if text(row, "state") != "merged" {
        return None;
    }
    let by = text(row, "ended_by");
    let by = if by.is_empty() {
        String::new()
    } else {
        format!(" by {by}")
    };
    Some(format!("{} was merged online{by}.", upper(named(row))))
}

/// The refusal of a Finish that would go another way than the person was shown: `goes`, the repository, or empty for the
/// project here.
pub(super) fn another_way(goes: &str) -> Refusal {
    let words = if goes.is_empty() {
        "Not finished: finished work of this project goes straight into it now, not online. Look again, then finish."
            .to_string()
    } else {
        let (repo, rules) = pull_rules::goes_where(goes);
        let who = if rules {
            "GitHub merges once its rules are met"
        } else {
            "somebody merges there"
        };
        format!("Not finished: finished work of this project goes online now, as a pull request on {repo} that {who}. Look at what would be sent, then finish.")
    };
    no(409, words)
}

/// The two commits of each Finish that a row's pull request got before the last: what was read, and what was sent.
pub(super) fn earlier(row: &Value) -> Vec<(String, String)> {
    serde_json::from_str(text(row, "earlier")).unwrap_or_default()
}

/// A refusal of the setting.
pub(super) fn not_set(why: impl std::fmt::Display) -> Refusal {
    no(409, format!("Not turned on: {why}"))
}

/// A refusal of a Finish that would have gone online.
fn not_sent(why: impl std::fmt::Display) -> Refusal {
    no(409, format!("Not sent, and nothing changed: {why}"))
}

/// The push of a Finish failed: the refusal keeps what git and the person's push check printed (`printed`), for the
/// task's conversation and the command (`Engine::finish_leaves_with`).
fn not_pushed(said: &str) -> Refusal {
    Refusal {
        api: Some(json!({ "printed": said })),
        ..not_sent(said_no(said))
    }
}

/// What git or GitHub said, in one line a person can act on.
pub(super) fn said_no(said: &str) -> String {
    if let Some(plain) = push_refused::explain(said, "finish it again") {
        return plain;
    }
    if let Some(plain) = push_refused::hook_words(said) {
        return plain;
    }
    let last = said.lines().map(str::trim).rfind(|l| !l.is_empty());
    let last = last.unwrap_or("it gave no reason");
    // Which program Workroom asked, and how that ended, says nothing to the person (`Engine::ci_run`).
    let last = match last.split_once("` ended with ") {
        Some((program, rest)) if program.starts_with('`') => {
            rest.split_once(": ").map_or(last, |(_, why)| why)
        }
        _ => last,
    };
    let small = last.to_lowercase();
    if NO_ANSWER.iter().any(|w| small.contains(w)) {
        return "GitHub did not answer".into();
    }
    clip(last, 300).trim_end_matches('.').to_string()
}

fn some(titles: &[String]) -> String {
    let named: Vec<String> = titles
        .iter()
        .take(NAMED)
        .map(|t| format!("\u{201c}{}\u{201d}", base_remote::work_name(t)))
        .collect();
    match titles.len().saturating_sub(NAMED) {
        0 => named.join(", "),
        more => format!("{} and {more} more", named.join(", ")),
    }
}

impl Engine {
    // ------------------------------------------------------------------ the rows

    pub(super) fn pull_row(&self, task_id: i64) -> Option<Value> {
        self.db(|c| db::one(c, &rows_sql("p.task_id = ?1"), params![task_id]))
            .ok()
            .flatten()
    }

    /// Whether the task's work is online and waits there for somebody else.
    pub(super) fn pull_waits(&self, task_id: i64) -> bool {
        self.pull_row(task_id)
            .is_some_and(|r| stands(&r) == Stands::Waits)
    }

    pub(super) fn pull_forget(&self, task_id: i64) -> R<()> {
        self.db(|c| {
            db::exec(
                c,
                "DELETE FROM pull_requests WHERE task_id = ?1",
                params![task_id],
            )
        })?;
        Ok(())
    }

    /// Put into `view` how each task's pull request stands, as its place after Finish. One that is in the line of finished
    /// work too has its place there.
    pub(super) fn pull_view(&self, view: &mut HashMap<i64, Value>) {
        let rows = self.db(|c| db::rows(c, &rows_sql("p.state != 'sending'"), []));
        for mut r in rows.unwrap_or_default() {
            let its = stands(&r);
            if text(&r, "way") == pull_stands::GOES_BACK {
                r["held"] = json!(self.task_held(int(&r, "task_id")).is_some());
            }
            let (words, mut why) = words(&r);
            // Merged, it goes in as those in the line do: not before a command after Finish has ended, or while paused.
            let (merged, project_id) = (text(&r, "state") == "merged", int(&r, "project_id"));
            let out = match merged {
                true => self.finish_command(project_id).ok().flatten(),
                false => None,
            };
            if merged && its == Stands::Waits {
                why = self.finish_stands(project_id).unwrap_or(why);
            }
            view.entry(int(&r, "task_id")).or_insert_with(|| {
                json!({"state": "online", "ahead": 0, "words": words, "why": why, "since": r["since"], "order": 0,
                    "still": its == Stands::Yours, "cut": false,
                    "waits_for": out.as_ref().map(|o| if o.ended.is_some() { "ended" } else { "runs" }),
                    "waits_run": out.as_ref().map(finish_command::Out::name),
                    "kind": match text(&r, "state") {
                        "open" => text(&r, "way"),
                        "merged" if over(&r) => ELSEWHERE,
                        other => other,
                    },
                    // It has newer work than what is online: finished again, that goes there too.
                    "newer": its == Stands::MovedOn, "url": r["url"], "number": r["number"]})
            });
        }
    }

    // ------------------------------------------------------------------ the setting

    /// `GET /api/projects/ID/finish-by`: whether finished work can go in through a pull request here, and where. `can` is
    /// `github`, `elsewhere` (a host that is not known here) or empty (the project has no copy online).
    pub fn finish_by(&self, project_id: i64) -> R<Value> {
        let project = self.row("projects", project_id)?;
        let (can, repo, base) = match there_of(&project) {
            Ok(t) => ("github", t.repo.words(), t.base().to_string()),
            Err(NotThere::Elsewhere) => ("elsewhere", String::new(), String::new()),
            Err(NotThere::NoCopy) => ("", String::new(), String::new()),
        };
        Ok(
            json!({"online": goes_online(&project), "rules": by_itself(&project), "hold": text(&project, "finish_hold"), "can": can, "repo": repo, "base": base}),
        )
    }

    /// `GET /api/projects/ID/finish-rules`: whether GitHub can merge by itself there, and what it waits for. Asked of
    /// GitHub, so only when the person looks at that choice.
    pub fn finish_rules(&self, project_id: i64) -> R<Value> {
        self.persons_project(project_id, "finish work in")?;
        let there = there_of(&self.row("projects", project_id)?)
            .map_err(|_| no(409, "This project's copy online is not on github.com."))?;
        self.pull_rules_there(&there)
    }

    /// `POST /api/projects/ID/finish-by` with `{"online": true}` or false, and `"rules": true` where GitHub is to merge by
    /// itself once its rules are met; `hold`: the files that a person merges even then (`pull_files.rs`). It counts from the next Finish on; what is
    /// online already is followed to its end. Turned on only where it can work: the project follows a branch on GitHub,
    /// the person is signed in and may send work there, and all that is finished here is online.
    pub fn set_finish_by(&self, project_id: i64, body: &Value) -> R<Value> {
        self.persons_project(project_id, "finish work in")?;
        let wanted = body["online"]
            .as_bool()
            .ok_or_else(|| no(400, "send {\"online\": true} or false"))?;
        let mut project = self.row("projects", project_id)?;
        let rules = wanted && body["rules"] == true;
        // Said only where GitHub merges by itself; else the lines stay as they are, for when it does again.
        let hold = match body["hold"].as_str() {
            Some(lines) => {
                pull_files::lines_of(lines).map_err(|e| no(400, format!("Not saved: {e}.")))?
            }
            None => text(&project, "finish_hold").to_string(),
        };
        if (wanted, rules, hold.as_str())
            == (
                goes_online(&project),
                by_itself(&project),
                text(&project, "finish_hold"),
            )
        {
            return Ok(project);
        }
        // Which sign-in may do it is looked at where more is wanted than before. Turned off, it stays: what is online is
        // followed with it to its end.
        if wanted && !goes_online(&project) {
            let key = self.may_go_online(&project, rules)?;
            project["finish_key"] = json!(key.kept());
        }
        if rules {
            let there = |project: &Value| {
                there_of(project).map_err(|_| {
                    not_set("this project's copy online is not on github.com any more")
                })
            };
            if goes_online(&project) && !by_itself(&project) {
                let key = self.pull_key_for(&there(&project)?, true)?;
                project["finish_key"] = json!(key.kept());
            }
            let there = there(&project)?;
            let says = self.pull_rules_there(&there).map_err(|e| not_set(e.text))?;
            if says["can"] != true {
                return Err(not_set(text(&says, "why")));
            }
        }
        self.save_project_setting(
            project_id,
            &project_folder::set("finish_by = ?1, finish_merge = ?3, finish_hold = ?4, finish_key = ?5", 2),
            params![
                if wanted { ONLINE } else { "" },
                project_id,
                if rules { pull_rules::RULES } else { "" },
                hold,
                text(&project, "finish_key")
            ],
            "project.finish_by",
            json!({"project": project_id, "a_person_merges": hold.lines().collect::<Vec<_>>(), "how": match (wanted, rules) {
                (true, true) => "through a pull request online that GitHub merges by itself once its rules are met",
                (true, false) => "through a pull request online",
                (false, _) => "straight into the project",
            }, "signed_in": if wanted { Key::of(&project).words() } else { "" }}),
        )
    }

    /// Whether it can work there, and with which sign-in.
    fn may_go_online(&self, project: &Value, rules: bool) -> R<Key> {
        let there = there_of(project).map_err(|e| {
            no(
                409,
                match e {
                    NotThere::NoCopy => {
                        "Not turned on: this project has no copy online that it follows."
                    }
                    NotThere::Elsewhere => {
                        "Not turned on: this project's copy online is not on github.com, and only that works so far."
                    }
                },
            )
        })?;
        if entry::find_program(&self.pulls.gh()).is_none() {
            return Err(no(
                409,
                "Not turned on: Workroom opens pull requests with gh, GitHub's own program, and it is not on this computer. \
                 Install it, sign in with `gh auth login`, then turn this on.",
            ));
        }
        let key = self.pull_key_for(&there, rules)?;
        worktree::fetch_upstream(&there.dir, &there.up, FETCH).map_err(|e| {
            no(
                409,
                format!(
                    "Not turned on: the newest version online could not be fetched ({}).",
                    said_no(&e)
                ),
            )
        })?;
        let base = project.base_branch();
        let own = worktree::unsent(&there.dir, base, &there.up).map_err(|e| no(409, e))?;
        if !own.is_empty() {
            return Err(no(
                409,
                format!(
                    "Not turned on: {base} on this computer has work that is not online yet: {}. Send it there first, or \
                     press \u{201c}Get the newest version\u{201d} and take the version online, which sets this work aside.",
                    some(&own)
                ),
            ));
        }
        Ok(key)
    }

    // ------------------------------------------------------------------ Finish

    /// Whether a Finish of the task goes online: where the project says so, and where an earlier part of it is in an open
    /// pull request, also after the project's setting was turned off. The rest goes there too, or it would be in the
    /// project beside a pull request that nobody closes.
    pub(super) fn pull_goes(&self, task_id: i64, project: &Value) -> bool {
        goes_online(project)
            || self
                .pull_row(task_id)
                .is_some_and(|r| match text(&r, "state") {
                    "open" => true,
                    // On its way, or cut there. One that never got as far as a pull request, and is finished anew, goes where
                    // its project's work goes now.
                    "sending" => {
                        int(&r, "number") > 0
                            || (self.in_finish_line(task_id)
                                && self
                                    .finish_row(task_id)
                                    .is_some_and(|l| !text(&l, "goes").is_empty()))
                    }
                    _ => false,
                })
    }

    /// The repository a Finish of the task goes to now, and who merges it there (`pull_rules::goes`); empty for the project
    /// here.
    pub(super) fn finish_goes_to(&self, task_id: i64, project: &Value) -> String {
        if !self.pull_goes(task_id, project) {
            return String::new();
        }
        there_of(project).map_or_else(
            |_| "another host".into(),
            |t| pull_rules::goes(&t.repo.words(), self.github_merges(task_id, project)),
        )
    }

    /// What a Finish of the task does online, for its confirm: null where it goes into the project here. By what is known
    /// here: GitHub is not asked, as this is read with every look at the task.
    pub(super) fn finish_online_ask(&self, task: &Value, project: &Value) -> Value {
        // One that cannot be read is refused by the Finish itself.
        if let Ok(Some(why)) = self.parts_not_online(int(task, "id"), project) {
            return json!({"repo": "", "why": why});
        }
        if !self.pull_goes(int(task, "id"), project) {
            return Value::Null;
        }
        let Ok(there) = there_of(project) else {
            return json!({"repo": "", "why": "this project's copy online is not on github.com any more"});
        };
        let open = self
            .pull_row(int(task, "id"))
            .filter(|r| text(r, "state") == "open" && text(r, "repo") == there.repo.words());
        let (rules, held) = match self.who_merges(int(task, "id"), project) {
            Merges::GitHub => (true, None),
            Merges::Somebody(files) if files.is_empty() => (false, None),
            Merges::Somebody(files) => (false, Some(pull_files::some(&files))),
        };
        // One that is open keeps its words.
        let says = match &open {
            Some(_) => Value::Null,
            None => self.pull_words_ask(task),
        };
        json!({"repo": there.repo.words(), "base": there.base(), "title": pull_text::plain(task, Sender::Unknown).title, "says": says,
            "goes": pull_rules::goes(&there.repo.words(), rules), "rules": rules, "held": held,
            "number": open.as_ref().map(|r| r["number"].clone()), "url": open.as_ref().map(|r| r["url"].clone())})
    }

    /// Hold a Finish to where the person was told it goes: `online` in the request is what they were shown (`goes`: the
    /// repository, and who merges there), and is not there where the work goes into the project here. And to what they were
    /// told of its check, wherever it goes.
    pub fn finish_shown(&self, task_id: i64, body: &Value) -> R<()> {
        // An attempt still to be chosen from goes nowhere, and is not told where its work would.
        self.not_an_attempt(task_id, "finished")?;
        let task = self.row("tasks", task_id)?;
        let project = self.row("projects", int(&task, "project_id"))?;
        let renamed = self.pull_renamed(task_id, &project)?;
        let ask = self.finish_online_ask(&task, &project);
        let (goes, shown) = (text(&ask, "goes"), body["online"].as_str().unwrap_or(""));
        if !ask.is_null() && goes.is_empty() {
            return Err(not_sent(text(&ask, "why")));
        }
        // They were told that it opens one.
        let another = match renamed {
            Some(row) => conflict(format!(
                "Not finished: {} is open in {}, the new name of its repository, and this work goes into it. Look again, \
                 then finish.",
                named(&row),
                text(&row, "repo")
            )),
            None if goes == shown => return self.finish_still_known(task_id, &project, body),
            None => another_way(goes),
        };
        Err(Refusal {
            api: Some(json!({"finish_online": ask})),
            ..another
        })
    }

    /// The task's open pull request, where its repository has another name now and that was not known yet: GitHub is asked,
    /// and the name is kept.
    fn pull_renamed(&self, task_id: i64, project: &Value) -> R<Option<Value>> {
        let row = self
            .pull_row(task_id)
            .filter(|r| text(r, "state") == "open");
        let (Some(row), Ok(there)) = (row, there_of(project)) else {
            return Ok(None);
        };
        if text(&row, "repo") == there.repo.words() {
            return Ok(None);
        }
        self.pull_there(&there, row).map_err(|e| {
            not_sent(format!(
                "GitHub could not be asked about its pull request ({}). Try it again later",
                said_no(&e)
            ))
        })
    }

    /// The same for all of these, before they are looked at: what the person is told of a Finish says it from then on.
    pub(super) fn pulls_renamed(&self, rows: &mut [Value], project: &Value) {
        for r in rows.iter_mut() {
            // GitHub away: the look that follows says so, and the next one asks again.
            if let Ok(Some(row)) = self.pull_renamed(int(r, "task_id"), project) {
                *r = row;
            }
        }
    }

    /// The commit was sent already, and nothing came since.
    pub(super) fn finish_is_online(&self, task_id: i64, seen: &str) -> R<()> {
        match self.pull_row(task_id) {
            Some(r) if text(&r, "state") == "open" && text(&r, "seen") == seen => Err(no(
                409,
                format!(
                    "This work is online already, in {}. {}.",
                    named(&r),
                    words(&r).1
                ),
            )),
            Some(r) if text(&r, "state") == "merged" && !over(&r) => Err(no(
                409,
                "This work was merged online, and is on its way into the project here.",
            )),
            _ => Ok(()),
        }
    }

    /// Send the task's finished work online: its turn in the line has come. What `finish_goes` answers then.
    pub(super) fn finish_sends(&self, row: &Value, project: &Value) -> R<Value> {
        let (task_id, seen) = (int(row, "task_id"), text(row, "seen"));
        let task = {
            let _one_at_a_time = self.starting.of(task_id);
            let (task, project) = self.ready_to_finish(task_id, seen)?;
            if !self.may_go_unseen(task_id, &project) {
                return Err(no(409, "Not finished: look at the combined work first."));
            }
            // What says that nothing came since: it is what the person read.
            self.db(|c| {
                db::exec(
                    c,
                    "UPDATE tasks SET head_sha = ?1 WHERE id = ?2",
                    params![seen, task_id],
                )
            })?;
            task
        };
        let there = there_of(project).map_err(|_| {
            not_sent("this project's copy online is not on github.com any more. Look at how finished work goes in, in the project's settings")
        })?;
        let before = self.pull_row(task_id);
        let (_, rules) = pull_rules::goes_where(text(row, "goes"));
        // Who sent a Finish without words is not known any more.
        let words = Words::of(text(row, "says"));
        let words = words.unwrap_or_else(|| pull_text::plain(&task, Sender::Unknown));
        let who = (rules, row["person_merges"].as_str());
        let sent = self.pull_send(&task, project, &there, seen, who, &words);
        if let Err(e) = &sent {
            self.pull_not_sent(task_id, before.as_ref())
                .map_err(|_| Refusal {
                    api: e.api.clone(),
                    ..no(e.status, e.text.clone())
                })?;
            // A look passes over one on its way, and its agent may have been written to since.
            self.pull_look_now(int(project, "id"));
        }
        sent
    }

    /// Nothing went online: the row is as it was. One whose branch is there keeps it, for the next Finish to use. One that
    /// was cut before its newest part went is what it was before that part.
    fn pull_not_sent(&self, task_id: i64, before: Option<&Value>) -> R<()> {
        let now = self.pull_row(task_id);
        let Some(now) = now.filter(|r| text(r, "state") == "sending") else {
            return Ok(());
        };
        let pushed = text(&now, "way") == "pushed";
        match before {
            // It is on its branch online already.
            _ if pushed && int(&now, "number") > 0 => {
                self.db(|c| {
                    db::exec(
                        c,
                        "UPDATE pull_requests SET state = 'open', way = '' WHERE task_id = ?1",
                        params![task_id],
                    )
                })?;
            }
            _ if pushed => {}
            Some(b) if int(b, "number") > 0 => {
                let mut b = b.clone();
                // They wrote to its agent while it was on its way: that holds what is there already too.
                let held = [pull_rules::HELD, pull_rules::STILL].contains(&text(&now, "rules"));
                if held && text(&b, "rules") == pull_rules::ON {
                    (b["rules"], b["rules_why"]) = (now["rules"].clone(), now["rules_why"].clone());
                }
                if text(&b, "state") == "sending" {
                    let mut parts = earlier(&b);
                    if let Some((seen, sent)) = parts.pop() {
                        (b["seen"], b["sent"]) = (json!(seen), json!(sent));
                    }
                    (b["state"], b["way"]) = (json!("open"), json!(""));
                    b["earlier"] = json!(json!(parts).to_string());
                }
                let all = [
                    "state",
                    "seen",
                    "sent",
                    "earlier",
                    "branch",
                    "base",
                    "way",
                    "why",
                    "ended_by",
                    "merged_as",
                    "url",
                    "rules",
                    "rules_why",
                    "repo",
                ]
                .map(|k| text(&b, k));
                self.db(|c| {
                    db::exec(
                        c,
                        "UPDATE pull_requests SET state = ?1, seen = ?2, sent = ?3, earlier = ?4, branch = ?5, base = ?6, way = ?7, \
                         why = ?8, ended_by = ?9, merged_as = ?10, url = ?11, number = ?12, rules = ?14, rules_why = ?15, \
                         person_merges = ?16, repo = ?17 WHERE task_id = ?13",
                        params![all[0], all[1], all[2], all[3], all[4], all[5], all[6], all[7], all[8], all[9], all[10],
                            int(&b, "number"), task_id, all[11], all[12], b["person_merges"].as_str(), all[13]],
                    )
                })?;
            }
            _ => self.pull_forget(task_id)?,
        }
        Ok(())
    }

    /// Keep that a task's branch was pushed, for a finish sent online.
    fn save_pull_pushed(&self, task_id: i64) {
        self.save_once(&format!("that task {task_id}'s branch was pushed"), |c| {
            db::exec(
                c,
                "UPDATE pull_requests SET way = 'pushed' WHERE task_id = ?1 AND state = 'sending'",
                params![task_id],
            )
            .map(|_| ())
        });
    }

    /// The task's pull request (its `row`) in the repository its work goes to now, or none. Under another name than it was
    /// opened in, that is the same repository, renamed or moved, or another one (a fork, a copy), whose number 7 is
    /// somebody else's: GitHub is asked for it by its branch and its number, and the new name is kept; or by its commit,
    /// where a stop came before its number was kept.
    fn pull_there(&self, there: &There, row: Value) -> Result<Option<Value>, String> {
        if text(&row, "repo") == there.repo.words() {
            return Ok(Some(row));
        }
        let all = self.pull_find(&there.dir, &there.repo, text(&row, "branch"))?;
        let its = all.into_iter().find(|p| match int(&row, "number") {
            0 => p.head == text(&row, "sent"),
            number => p.number == number,
        });
        Ok(its.map(|p| {
            let mut row = row;
            let (name, was) = (there.repo.words(), text(&row, "repo").to_string());
            let id = int(&row, "task_id");
            self.save_may_lose(
                &format!("the new name of the repository of task {id}'s pull request"),
                |c| {
                    let sql = "UPDATE pull_requests SET repo = ?1, url = ?2 WHERE task_id = ?3 AND number = ?4 AND repo = ?5 AND number > 0";
                    db::exec(c, sql, params![name, p.url, id, p.number, was]).map(|_| ())
                },
            );
            (row["repo"], row["url"]) = (json!(name), json!(p.url));
            row
        }))
    }

    fn pull_send(
        &self,
        task: &Value,
        project: &Value,
        there: &There,
        seen: &str,
        (rules, held): (bool, Option<&str>),
        words: &Words,
    ) -> R<Value> {
        let task_id = int(task, "id");
        let (dir, base) = (there.dir.as_path(), project.base_branch());
        let asked = |e: String| not_sent(format!("GitHub could not be asked ({})", said_no(&e)));
        worktree::fetch_upstream(dir, &there.up, FETCH).map_err(|e| {
            not_sent(format!(
                "the newest version online could not be fetched ({}). Finish it again later",
                said_no(&e)
            ))
        })?;
        let was = text(task, "base_sha");
        let own = worktree::stands_on_unsent(dir, base, was, seen, &there.up).map_err(not_sent)?;
        if !own.is_empty() {
            return Err(not_sent(format!(
                "{base} on this computer has work that is not online yet, and it would go along: {}. Send that first",
                some(&own)
            )));
        }
        // The one it is in already, as it stands now: it may have been merged or closed since the last look.
        let known = self.pull_row(task_id).filter(|r| !over(r));
        let mut row = known
            .clone()
            .map_or(Ok(None), |r| self.pull_there(there, r))
            .map_err(asked)?;
        // Where the work goes to another repository now, that one stays open, and this task is not what closes it.
        let stays = known.filter(|r| row.is_none() && int(r, "number") > 0);
        if let Some(r) = row.clone().filter(|r| int(r, "number") > 0) {
            let all = self
                .pull_find(dir, &there.repo, text(&r, "branch"))
                .map_err(asked)?;
            match all.into_iter().find(|p| p.number == int(&r, "number")) {
                Some(p) if p.is == Is::Merged => {
                    // Cut on its way, it is `open` again before that is kept.
                    self.pull_not_sent(task_id, Some(&r))?;
                    self.pull_known(&self.pull_row(task_id).unwrap_or(r.clone()), &p);
                    self.pull_look_now(int(project, "id"));
                    return Err(not_sent(format!(
                        "{} was merged online just now. What this task did since stays with it",
                        named(&r)
                    )));
                }
                Some(p) if p.is == Is::Open => {}
                _ => row = None,
            }
        }
        // More for one that is there: its branch keeps its name, and nothing on it is lost.
        let more = row.as_ref().is_some_and(|r| int(r, "number") > 0);
        // The commit its branch is at: Workroom's last one, unless somebody added to it.
        let at = row.as_ref().and_then(|r| {
            let beside = worktree::beside_upstream(&there.up, text(r, "branch"));
            worktree::fetch_upstream(dir, &beside, FETCH).ok()?;
            worktree::online_tip(dir, &beside).ok()
        });
        if more && at.is_none() {
            return Err(not_sent(
                "what is in its pull request now could not be fetched. Finish it again later",
            ));
        }
        if let (Some(r), Some(at)) = (&row, &at) {
            // Set back online to what was there before (to take something out, perhaps), it goes on from that.
            let ours = worktree::has_commit(dir, text(r, "sent"), at);
            if !ours && !worktree::has_commit(dir, seen, at) {
                return Err(not_sent(format!(
                    "somebody added to {} online, and this task does not have that yet. Press Update to bring it in, look \
                     at the result, then finish again",
                    named(r)
                )));
            }
        }
        // Cut before: what was made then is what goes, on its way or not.
        let again = row.as_ref().filter(|r| {
            // Set back online meanwhile, or changed, the branch does not get what was made for how it was.
            text(r, "state") == "sending"
                && text(r, "seen") == seen
                // Finished again with another title before it was pushed, it is made with that one.
                && (text(r, "way") == "pushed"
                    || worktree::subject_of(dir, text(r, "sent")).as_deref() == Some(&words.title))
                && at
                    .as_ref()
                    .is_none_or(|at| worktree::follows(dir, at, text(r, "sent")))
        });
        let sent = match again {
            Some(r) => text(r, "sent").to_string(),
            None => self.pull_commit(task, project, there, seen, at.as_deref(), &words.title)?,
        };
        let branch = match &row {
            Some(r) => text(r, "branch").to_string(),
            None => self.pull_branch(there, text(task, "branch"))?,
        };
        let number = row.as_ref().map_or(0, |r| int(r, "number"));
        // What the pull request got before this. Of one that was cut before it was pushed nobody online knows.
        let mut parts = row.as_ref().map_or_else(Vec::new, earlier);
        if let Some(r) = row.as_ref().filter(|r| {
            let went = text(r, "state") != "sending" || text(r, "way") == "pushed";
            went && text(r, "sent") != sent
        }) {
            parts.push((text(r, "seen").into(), text(r, "sent").into()));
        }
        // Somebody is to merge it from now on: GitHub does not do it by itself with what comes to it now.
        let telling = self.pulls.telling(task_id);
        let told = lock(&telling);
        if let Some(r) = self.pull_row(task_id).filter(|_| !rules && row.is_some()) {
            self.pull_disarmed(dir, &there.repo, &r).map_err(|e| {
                not_sent(format!(
                    "GitHub was to merge {} by itself, and could not be told not to ({}). Finish it again later",
                    named(&r),
                    said_no(&e)
                ))
            })?;
        }
        // What failed in GitHub's line before counts for nothing now, also where the same commit goes there again.
        self.db(|c| {
            db::exec(
                c,
                "INSERT INTO pull_requests (task_id, project_id, state, repo, base, branch, number, url, seen, sent, since, person_id, earlier, \
                   rules, rules_at, person_merges) \
                 VALUES (?1, ?2, 'sending', ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?10, ?14) \
                 ON CONFLICT (task_id) DO UPDATE SET state = 'sending', repo = excluded.repo, base = excluded.base, \
                   branch = excluded.branch, number = excluded.number, url = excluded.url, seen = excluded.seen, \
                   sent = excluded.sent, way = '', why = '', ended_by = '', unread = 0, landed = 0, \
                   merged_as = '', there = '', since = excluded.since, person_id = excluded.person_id, earlier = excluded.earlier, \
                   rules = excluded.rules, rules_why = '', again = 0, person_merges = excluded.person_merges, \
                   armed = CASE excluded.number WHEN 0 THEN '' ELSE armed END, rules_at = excluded.rules_at, \
                   failed = CASE WHEN json_valid(failed) AND json_extract(failed, '$.line') THEN '' ELSE failed END",
                params![task_id, int(project, "id"), there.repo.words(), there.base(), branch, number,
                    row.as_ref().map_or("", |r| text(r, "url")), seen, sent, now(), people::at_hand(), json!(parts).to_string(),
                    if rules { pull_rules::ON } else { "" }, held],
            )
        })?;
        drop(told);
        self.finish_cut_here("online-kept");
        if at.as_deref() != Some(sent.as_str()) {
            let to = format!("{sent}:refs/heads/{branch}");
            self.ci_run(
                dir,
                "git",
                &["push", &there.up.remote, &to],
                crate::ask::MAX_ANSWER,
            )
            .map_err(|e| not_pushed(&e))?;
        }
        self.save_pull_pushed(task_id);
        self.finish_cut_here("online-pushed");
        let (pull, was_there) = match number {
            0 => self.pull_of(there, &branch, &sent, words)?,
            number => {
                let url = row.as_ref().map_or("", |r| text(r, "url")).to_string();
                let pull = Pull {
                    number,
                    url,
                    ..Pull::default()
                };
                (pull, false)
            }
        };
        self.finish_cut_here("online-opened");
        self.db(|c| {
            db::exec(
                c,
                "UPDATE pull_requests SET state = 'open', way = '', number = ?1, url = ?2 WHERE task_id = ?3",
                params![pull.number, pull.url, task_id],
            )?;
            // It is online: the line is through with it, in the same step.
            finish_line::kept_out(c, task_id, "", "")?;
            db::exec(
                c,
                "DELETE FROM finish_line WHERE task_id = ?1",
                params![task_id],
            )
        })?;
        self.happened(
            "person",
            "task.pull_request",
            &subject(task_id),
            json!({"repo": there.repo.words(), "number": pull.number, "url": pull.url, "branch": branch, "into": there.base(),
                "head": seen, "sent": sent, "again": number != 0, "rules": rules}),
        );
        let who = who_merges_it(rules, held.unwrap_or(""));
        let text = if number == 0 {
            format!(
                "Sent online as pull request #{} on {}: {}. {}{who}. The project here stays as it is until it is merged there; then \
                 this task is finished by itself.{}",
                pull.number,
                there.repo.words(),
                pull.url,
                // Opened just before a stop, or by somebody there.
                if was_there { "It was open there already and keeps its title and text: change them there. " } else { "" },
                stays.as_ref().map_or_else(String::new, stays_there)
            )
        } else {
            format!(
                "Added to pull request #{}: {}. {who}.",
                pull.number, pull.url
            )
        };
        self.emit(task_id, 0, "note", json!({ "text": text }));
        self.read_settled_notices(task_id);
        self.pull_look_now(int(project, "id"));
        self.line_changed();
        Ok(json!({"ok": true, "online": {"number": pull.number, "url": pull.url}}))
    }

    /// The one commit to send of what the person read.
    fn pull_commit(
        &self,
        task: &Value,
        project: &Value,
        there: &There,
        seen: &str,
        at: Option<&str>,
        title: &str,
    ) -> R<String> {
        let (task_id, dir, base) = (int(task, "id"), there.dir.as_path(), project.base_branch());
        let tip = worktree::online_tip(dir, &there.up).map_err(not_sent)?;
        let made = made::MadeFiles::of(project).map_or_else(Vec::new, |m| m.files);
        let sides = worktree::Sides {
            repo: dir,
            was: text(task, "base_sha"),
            base,
            tip: &tip,
            work: seen,
            made: &made,
        };
        // Files a command writes, which both changed: an update has the command write them again.
        let both = sides.both_made().map_err(not_sent)?.unwrap_or_default();
        let files = if both.is_empty() {
            let beside = self.home.join("made").join(format!("online-t{task_id}"));
            worktree::drop_join(dir, &beside);
            let message = worktree::Message {
                text: &format!("{title}\n\nWorkroom item T{task_id}."),
                programs: &self.programs(),
            };
            match worktree::for_online(&sides, at, &beside, message).map_err(not_sent)? {
                worktree::ForOnline::Commit(sent) => {
                    if worktree::same_files(dir, &sent, &tip) {
                        return Err(not_sent(format!(
                            "all of it is in {} online already. Write to its agent, or discard it",
                            there.base()
                        )));
                    }
                    return Ok(sent);
                }
                worktree::ForOnline::Clash(files) => files,
            }
        } else {
            both
        };
        // Its agent combines the two from the project here, which needs the newest version for that.
        worktree::forward_or_landed(dir, base, &there.up).map_err(|e| {
            not_sent(format!(
                "newer work online changed the same {}, and {base} on this computer could not take the newest version, which \
                 combining the two needs: {e}",
                if files.len() == 1 { "file" } else { "files" }
            ))
        })?;
        let who = self.who_changed_at_finish(task, project, seen, &files);
        Err(tasks::combine_first(base, &files, false, &who))
    }

    /// A name for the pull request's branch that is not there yet: the task's own, or that with a number.
    fn pull_branch(&self, there: &There, own: &str) -> R<String> {
        if !publish::plain(own) {
            return Err(not_sent("the branch's name cannot be sent safely"));
        }
        let like = format!("refs/heads/{own}*");
        let said = self
            .ci_run(
                &there.dir,
                "git",
                &["ls-remote", "--heads", &there.up.remote, &like],
                crate::ask::MAX_ANSWER,
            )
            .map_err(|e| not_sent(said_no(&e)))?;
        let taken: HashSet<&str> = said
            .lines()
            .filter_map(|l| l.split_once('\t')?.1.strip_prefix("refs/heads/"))
            .collect();
        (1..=NAMES)
            .map(|n| match n {
                1 => own.to_string(),
                n => format!("{own}-{n}"),
            })
            .find(|name| !taken.contains(name.as_str()))
            .ok_or_else(|| not_sent("every name for its branch is taken online"))
    }

    /// The pull request of this branch: the one that is there (true), or a new one.
    fn pull_of(&self, there: &There, branch: &str, sent: &str, words: &Words) -> R<(Pull, bool)> {
        let asked = |e: String| {
            not_sent(format!(
                "the work was sent, but no pull request could be opened ({}). Finish it again to go on from there",
                said_no(&e)
            ))
        };
        let there_already = self
            .pull_find(&there.dir, &there.repo, branch)
            .map_err(asked)?;
        if let Some(p) = there_already.into_iter().find(|p| p.head == sent) {
            return Ok((p, true));
        }
        self.pull_open(
            &there.dir,
            &there.repo,
            (branch, there.base()),
            (&words.title, &words.text),
        )
        .map(|p| (p, false))
        .map_err(asked)
    }

    // ------------------------------------------------------------------ what the person does

    /// Bring what others added to the task's pull request into the task, before it is brought up to date with the project.
    /// Whether something came. The caller holds the task.
    pub(super) fn pull_added_in(&self, task: &Value, project: &Value) -> R<bool> {
        let task_id = int(task, "id");
        let Some(row) = self
            .pull_row(task_id)
            .filter(|r| text(r, "state") == "open")
        else {
            return Ok(false);
        };
        let Ok(there) = there_of(project) else {
            return Ok(false);
        };
        let not_read = |row: &Value, e: &str| {
            no(
                409,
                format!(
                    "Not updated: what is in {} online could not be fetched ({}). Try it again later.",
                    named(row),
                    said_no(e)
                ),
            )
        };
        let it = self.pull_there(&there, row.clone());
        let Some(row) = it.map_err(|e| not_read(&row, &e))? else {
            return Ok(false);
        };
        let beside = worktree::beside_upstream(&there.up, text(&row, "branch"));
        let at = worktree::fetch_upstream(&there.dir, &beside, FETCH)
            .and_then(|()| worktree::online_tip(&there.dir, &beside))
            .map_err(|e| not_read(&row, &e))?;
        let wt = Path::new(text(task, "worktree"));
        let head = worktree::head(wt).map_err(|e| no(500, e))?;
        let ours = |of: &str| worktree::has_commit(wt, of, &at);
        if ours(text(&row, "sent")) || ours(&head) {
            return Ok(false);
        }
        let message = format!("Merge what others added to {} (Workroom)", named(&row));
        match worktree::bring_landed_in(wt, text(&row, "seen"), &at, &message).map_err(|e| no(409, e))? {
            Ok(sha) => {
                self.db(|c| {
                    db::exec(
                        c,
                        "UPDATE tasks SET head_sha = ?1 WHERE id = ?2",
                        params![sha, task_id],
                    )
                })?;
                self.drop_task_lives(task_id);
                self.happened(
                    "person",
                    "task.pull_request_added",
                    &subject(task_id),
                    json!({"number": row["number"], "commit": at, "merge_commit": sha}),
                );
                self.emit(
                    task_id,
                    0,
                    "note",
                    json!({"text": format!("What others added to {} online is in this task's copy now. Look at the result before you finish it.", named(&row))}),
                );
                Ok(true)
            }
            Err(files) => Err(no(
                409,
                format!(
                    "Not updated: what others added to {} online changed the same {} as this task since: {}. Settle that \
                     there, or take the pull request back and finish again.",
                    named(&row),
                    if files.len() == 1 { "file" } else { "files" },
                    files.join(", ")
                ),
            )),
        }
    }

    /// `POST /api/tasks/ID/finish-line/online-back`: the person takes their pull request back. It is closed online, and the
    /// task is as it was before Finish.
    pub fn pull_take_back(&self, task_id: i64) -> R<Value> {
        {
            let _one_at_a_time = self.starting.of(task_id);
            if self.pull_row(task_id).is_none() {
                return Err(conflict("this task has no pull request online"));
            }
            self.pull_let_go(task_id)?;
        }
        self.line_changed();
        self.task_view(task_id)
    }

    /// Whether the task's pull request may be let go, as far as is known without asking GitHub. Nothing is changed. Its
    /// row, where it has one.
    pub(super) fn pull_may_go(&self, task_id: i64) -> R<Option<Value>> {
        let project_id = self.task(task_id)?.project_id;
        let project = self.row("projects", project_id)?;
        let sent_now = |r: Value| text(&r, "state") == "going" && !text(&r, "goes").is_empty();
        if self.finish_row(task_id).is_some_and(sent_now) {
            return Err(conflict(
                "this task's work is being sent online now; try it again in a moment",
            ));
        }
        let Some(row) = self.pull_row(task_id) else {
            return Ok(None);
        };
        if text(&row, "state") == "merged" && !over(&row) {
            return Err(on_its_way(&row));
        }
        let dir = Path::new(project.folder());
        if repo_of(&row, &project).is_some() && !over(&row) && !dir.is_dir() {
            return Err(no(409, format!("Nothing was done: the project's folder {} is not there, and {} is closed from it. Try it again once the folder is back.", dir.display(), named(&row))));
        }
        Ok(Some(row))
    }

    /// Close the task's pull request, where it has one that is open, and forget it. It is looked at first: one that was
    /// merged a moment before counts as merged. Where GitHub cannot be asked nothing is done. The caller holds the task.
    pub(super) fn pull_let_go(&self, task_id: i64) -> R<()> {
        let Some(row) = self.pull_may_go(task_id)? else {
            return Ok(());
        };
        let project_id = self.task(task_id)?.project_id;
        let project = self.row("projects", project_id)?;
        let dir = Path::new(project.folder());
        let asked = |e: String| {
            no(
                409,
                format!(
                    "Nothing was done: GitHub could not be asked about {} ({}). Try it again later.",
                    named(&row),
                    said_no(&e)
                ),
            )
        };
        let repo = repo_of(&row, &project).filter(|_| !over(&row));
        let mut closed = false;
        if let Some(repo) = repo {
            let all = self
                .pull_find(dir, &repo, text(&row, "branch"))
                .map_err(asked)?;
            let its = all.into_iter().find(|p| {
                p.number == int(&row, "number")
                    || (int(&row, "number") == 0 && p.head == text(&row, "sent"))
            });
            match its {
                Some(p) if p.is == Is::Merged => {
                    self.pull_known(&row, &p);
                    self.pull_look_now(project_id);
                    return Err(on_its_way(&row));
                }
                Some(p) if p.is == Is::Open => {
                    self.pull_close(dir, &repo, p.number).map_err(asked)?;
                    closed = true;
                }
                _ => {}
            }
        }
        self.pull_forget(task_id)?;
        if closed {
            self.happened(
                "person",
                "task.pull_request_back",
                &subject(task_id),
                json!({"number": row["number"], "url": row["url"]}),
            );
            let (it, branch) = (named(&row), text(&row, "branch"));
            self.tell(
                task_id,
                0,
                &format!(
                    "Taken back: {it} is closed online, and nothing of it went in. What was sent can still be read there, in \
                     the branch {branch}: delete that there if nobody should."
                ),
            );
        } else if text(&row, "way") == ELSEWHERE {
            let it = named(&row);
            self.tell(
                task_id,
                0,
                &format!(
                    "{} is not waited for any more. Nothing changed online.",
                    upper(it)
                ),
            );
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "finish_pull_tests.rs"]
pub(super) mod tests;
