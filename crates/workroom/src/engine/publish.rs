//! Push a task's branch, or open a draft pull request for it: for a project whose remote takes changes by pull request,
//! where Finish (a merge on this machine) is not how work lands.
//!
//! These are the person's own commands, run on this machine outside the sandbox, so they are held to the rules for
//! anything that runs outside it:
//!
//! - **Shown before it runs.** `GET /api/tasks/N/publish` gives the exact command lines; the page shows them in its
//!   confirm, and `POST` must send back the lines it showed. Lines that are not what would run now (the remote or the
//!   title changed meanwhile) are refused, so what runs is always what was read.
//! - **Started by the person's click only.** Nothing else starts them: no workflow action, no tool of an agent's. An
//!   agent cannot reach the page's API at all (its network is the proxy, which refuses this page's port).
//! - **Written to the record**, with the command, how it ended and the end of what it printed (`task.push`,
//!   `task.draft_pr`).
//!
//! - **One commit, in the person's name** (`worktree::one_commit`). What goes out is the task's work as it stands: the
//!   commits of its turns stay here, since a file with a secret that one turn wrote and a later one took out would go
//!   online with them, unseen by the person. The person is its author and committer, and the agent is named in an
//!   `Assisted-by:` line, by its program and never by the account's id, so their pre-push check judges their own address. A later push goes on top of the last one
//!   that went to the same address, where that is still there; anything else on the branch online is left alone.
//!   The task's branch here is not changed, and the commit is the same each time. The page says so, and which commits of
//!   the base go along because they are not online yet.
//!
//! They run in the project folder, as the person would type them there: git and gh with the person's own sign-in
//! (their settings, SSH agent, credential helper, gh's login) and the person's own git hooks, since a hook that checks
//! a push before it goes (a pre-push check) is the person's protection and is not gone around. Never in the task's
//! worktree: a hooks folder named by a path inside the repository would then be read from the agent's files. Nothing
//! asks a question (a sign-in that needs one fails instead), and a run is ended after [`RUN_TIME`].

use super::*;

/// How long a push (with the person's pre-push hooks) or `gh pr create` may run before it is ended.
const RUN_TIME: Duration = Duration::from_secs(600);
/// How long git or ssh may take to say what a remote's address stands for. Neither reaches the network for it.
const LOOK_TIME: Duration = Duration::from_secs(5);
/// The longest first line of the commit that is sent.
const SUBJECT_LONG: usize = 72;
/// How many of the base's commits that go along the page names.
const ALONG_NAMED: usize = 3;

/// The tasks whose push or pull request is under way: one at a time for a task.
fn busy() -> &'static Mutex<HashSet<i64>> {
    static BUSY: std::sync::OnceLock<Mutex<HashSet<i64>>> = std::sync::OnceLock::new();
    BUSY.get_or_init(|| Mutex::new(HashSet::new()))
}

/// What a push or a draft pull request of one task would run: the folder, and each command's words.
struct Plan {
    dir: PathBuf,
    remote: String,
    url: String,
    branch: String,
    base: String,
    push: Vec<String>,
    pr: Option<Vec<String>>,
    /// The commit that is sent.
    sent: String,
    /// What was sent before, which it follows.
    last: Option<String>,
    /// The addresses it goes to, and the word for them ([`place`]).
    to: Vec<String>,
    place: Option<String>,
    /// The person as the commit names them; None where their git settings name nobody.
    as_person: Option<String>,
    /// The commits of the base that go along, by their first lines; None where nothing of the remote was ever seen here.
    along: Option<Vec<String>>,
}

/// A command as the page shows it and the person reads it: each word quoted for a shell where it needs to be.
fn line(words: &[String]) -> String {
    words
        .iter()
        .map(|w| worktree::shell_word(w))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A branch or base name that git or gh could take for something else.
pub(super) fn plain(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('-') && !name.chars().any(char::is_control)
}

/// The message of the commit that is sent: the task's title, whole below where the first line cuts it.
fn commit_words(task_id: i64, title: &str) -> String {
    let title = title.lines().next().unwrap_or("").trim();
    let first = subject_line(title, SUBJECT_LONG);
    let whole = if first == title {
        String::new()
    } else {
        format!("{title}\n\n")
    };
    format!("{first}\n\n{whole}Workroom item T{task_id}.")
}

/// The repository a remote's address names, as gh takes it (`--repo HOST/OWNER/NAME`). None where the address does not
/// name one with certainty (a folder on this machine, a host gh can't be given): gh finds it out by itself then.
/// `named` says what a host of the person's ssh settings stands for.
fn repo_for_gh(url: &str, named: impl Fn(&str) -> Option<String>) -> Option<String> {
    let (host, owner, repo) = check_ci::hosted_repo(url)?;
    let http = url.starts_with("https://") || url.starts_with("http://");
    let host = if http {
        host
    } else {
        if url.contains("://") && !url.starts_with("ssh://") {
            return None;
        }
        let host = host.split(':').next()?.to_string();
        let plain = |c: char| c.is_ascii_alphanumeric() || "._-".contains(c);
        if host.starts_with('-') || !host.chars().all(plain) {
            return None;
        }
        named(&host).unwrap_or(host)
    };
    let host = host.to_ascii_lowercase();
    // GitHub's ssh on the port of https, for networks that let nothing else out.
    let host = match host.as_str() {
        "ssh.github.com" => "github.com",
        host => host,
    };
    let known = host.contains('.') && !host.contains(':');
    known.then(|| format!("{host}/{owner}/{repo}"))
}

/// What git or ssh answers with the person's own settings, which may give an address another name.
fn says(dir: &Path, program: &str, args: &[&str]) -> Option<String> {
    let program = entry::find_program(program)?;
    let out = crate::ask::ask(&program, args, LOOK_TIME, &[], Some(dir)).ok()?;
    out.status.success().then_some(out.stdout)
}

/// [`repo_for_gh`], a host's name read from the person's ssh settings.
fn repo_named(dir: &Path, url: &str) -> Option<String> {
    repo_for_gh(url, |host| {
        let said = says(dir, "ssh", &["-G", host])?;
        let name = said.lines().find_map(|l| l.strip_prefix("hostname "))?;
        Some(name.trim().to_string())
    })
}

/// The repository `remote` leads to.
fn opens_in(dir: &Path, remote: &str) -> Option<String> {
    let url = says(dir, "git", &["ls-remote", "--get-url", remote])?;
    repo_named(dir, url.trim())
}

/// The addresses a push to `remote` goes to: nearly always one.
fn pushed_to(dir: &Path, remote: &str) -> Vec<String> {
    let urls = says(
        dir,
        "git",
        &["remote", "get-url", "--push", "--all", remote],
    );
    let urls = urls.unwrap_or_default();
    urls.lines().map(str::to_string).collect()
}

/// A word for where a push goes, to keep what was sent there: another address under the same remote's name gives
/// another word, the same repository by https or ssh the same one. None where git does not say.
fn place(dir: &Path, urls: &[String]) -> Option<String> {
    let each = urls
        .iter()
        .map(|url| repo_named(dir, url).unwrap_or_else(|| worktree::shown_url(url)));
    let each: Vec<String> = each.collect();
    (!each.is_empty()).then(|| ledger::hex::sha256_hex(each.join("\n"))[..16].to_string())
}

/// The environment of a command that reaches a remote: nothing asks a question.
fn quiet() -> [(&'static str, String); 4] {
    [
        ("GIT_TERMINAL_PROMPT", "0".to_string()),
        ("GCM_INTERACTIVE", "never".to_string()),
        ("GH_PROMPT_DISABLED", "1".to_string()),
        ("GH_NO_UPDATE_NOTIFIER", "1".to_string()),
    ]
}

/// What the conversation says when the branch online has something else than what was sent from here last.
fn others_words(again: &str) -> String {
    format!("the branch online has something this task did not send there last, and it would be lost. Nothing was sent. If nobody needs it, delete the branch online, then {again}.")
}

/// Whether git refused a push because the branch online has something the one that was sent does not.
fn has_others(said: &str) -> bool {
    said.lines().any(|l| {
        l.trim_start().starts_with("! [rejected]")
            && (l.contains("(fetch first)") || l.contains("(non-fast-forward)"))
    })
}

/// The words of a draft pull request's body: where it came from.
fn pr_body(task_id: i64) -> String {
    format!("Opened from Workroom task T{task_id}, as a draft. Read the change, then mark it ready for review.")
}

impl Engine {
    fn publish_plan(&self, task_id: i64) -> R<Plan> {
        self.not_for_a_chat(task_id, "push")?;
        self.not_an_attempt(task_id, "pushed")?;
        self.not_with_parts(task_id, "pushed")?;
        let task = self.task(task_id)?;
        let project = self.project(task.project_id)?;
        // A plain folder Workroom keeps the history of has nowhere to send work to: Keep is how its work lands.
        if project.is_kept() {
            return Err(no(
                409,
                "this folder's work goes in with Keep the work: there is nowhere else to send it",
            ));
        }
        let dir = PathBuf::from(project.folder());
        let base = project.base_branch().to_string();
        let branch = task.branch.clone();
        if branch.is_empty() || !worktree::branch_exists(&dir, &branch) {
            return Err(no(
                409,
                "this task has no branch in the project to push: start it first, or it was finished and its branch removed",
            ));
        }
        if !plain(&branch) || !plain(&base) {
            return Err(no(409, "the branch's name cannot be pushed safely"));
        }
        let Some((remote, url)) = worktree::push_remote(&dir, &base) else {
            return Err(no(
                409,
                format!("this project has no remote to push to: its {base} follows none, and it has no origin"),
            ));
        };
        // Never the commits of its turns (see the module's words). The branch here is not changed; the same work makes the
        // same commit every time, so what is shown is what is pushed.
        let tip = worktree::rev_parse(&dir, &format!("refs/heads/{branch}"))
            .map_err(|e| no(409, format!("this task's branch could not be read: {e}")))?;
        let mut from = vec![
            format!("refs/heads/{base}"),
            format!("refs/remotes/{remote}/{base}"),
        ];
        if let Some(up) = worktree::upstream_of(&dir, &base) {
            from.push(up.tracking);
        }
        let title = task.title.trim();
        let title = if title.is_empty() {
            format!("Workroom task T{task_id}")
        } else {
            title.to_string()
        };
        let not_made = |e: String| {
            no(
                409,
                format!("the task's work could not be made one commit for the push: {e}"),
            )
        };
        let was = self.counted_in_project(task_id, &task.base_sha);
        let on = worktree::stands_on(&dir, &tip, &was, &from).map_err(not_made)?;
        let to = pushed_to(&dir, &remote);
        let place = place(&dir, &to);
        let last = place.as_deref();
        let last = last.and_then(|place| worktree::last_sent(&dir, place, &branch));
        let sent = worktree::one_commit(
            &dir,
            &tip,
            &on,
            last.as_deref(),
            worktree::Message {
                text: &commit_words(task_id, &title),
                programs: &self.programs(),
            },
        )
        .map_err(not_made)?;
        let along = worktree::goes_along(&dir, &remote, &on, last.as_deref());
        let refspec = if sent == tip {
            branch.clone()
        } else {
            format!("{sent}:refs/heads/{branch}")
        };
        let push: Vec<String> = ["git", "push", &remote, &refspec]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let as_person = worktree::person_name(&dir).map(|(name, mail)| format!("{name} <{mail}>"));
        // Into the repository the branch is pushed to: with several remotes gh takes another one by itself (one named
        // "upstream" before "origin"), where the branch is not.
        let pr = entry::find_program("gh").map(|_| {
            let mut words = vec!["gh", "pr", "create", "--draft"];
            let into = opens_in(&dir, &remote);
            if let Some(into) = &into {
                words.extend(["--repo", into]);
            }
            let body = pr_body(task_id);
            words.extend(["--base", &base, "--head", &branch]);
            words.extend(["--title", &title, "--body", &body]);
            words.iter().map(|s| s.to_string()).collect()
        });
        Ok(Plan {
            dir,
            remote,
            url,
            branch,
            base,
            push,
            pr,
            sent,
            last,
            to,
            place,
            as_person,
            along,
        })
    }

    /// What Push branch and Open draft PR would run for a task, for the page to show before the person decides.
    /// A task that cannot be pushed (no remote, no branch yet) is answered `offered: false` with why, not refused: the
    /// page asks for every task it shows, and a refusal would be an error in the browser's console.
    pub fn publish_view(&self, task_id: i64) -> R<Value> {
        let p = match self.publish_plan(task_id) {
            Ok(p) => p,
            Err(e) if e.status == 409 => return Ok(json!({"offered": false, "why": e.text})),
            Err(e) => return Err(e),
        };
        Ok(json!({
            "offered": true,
            "dir": p.dir.to_string_lossy(),
            "remote": p.remote,
            "url": p.url,
            "branch": p.branch,
            "base": p.base,
            "push": [line(&p.push)],
            "as_person": p.as_person,
            "along": p.along.as_ref().map(|along| {
                let named: Vec<String> = along.iter().take(ALONG_NAMED).map(|s| base_remote::work_name(s)).collect();
                json!({"count": along.len(), "named": named})
            }),
            "draft_pr": p.pr.as_ref().map(|pr| vec![line(&p.push), line(pr)]),
            "no_gh": p.pr.is_none().then_some("gh, GitHub's command-line program, is not on this machine's PATH: install it and sign in with gh auth login to open pull requests from here."),
        }))
    }

    /// Run what the person read and pressed: `action` is `push` or `draft_pr`, `shown` the command lines the page
    /// showed. Runs on a thread of its own; the task's conversation says when it is under way and how it ended.
    pub fn publish(&self, task_id: i64, body: &Value) -> R<Value> {
        let action = body["action"].as_str().unwrap_or("");
        let p = self.publish_plan(task_id)?;
        let commands: Vec<Vec<String>> = match action {
            "push" => vec![p.push.clone()],
            "draft_pr" => match &p.pr {
                Some(pr) => vec![p.push.clone(), pr.clone()],
                None => return Err(no(
                    409,
                    "gh is not on this machine's PATH, so no pull request can be opened from here",
                )),
            },
            _ => return Err(no(400, "`action` must be push or draft_pr")),
        };
        let lines: Vec<String> = commands.iter().map(|c| line(c)).collect();
        let shown: Vec<String> = body["shown"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        if shown != lines {
            return Err(no(
                409,
                "Not run: the commands are not the ones you were shown any more. Look at them again, then run them.",
            ));
        }
        if self.running_session(task_id)?.is_some() {
            return Err(no(
                409,
                "a turn is running in this task; wait for it or stop it first",
            ));
        }
        if !lock(busy()).insert(task_id) {
            return Err(no(409, "a push of this task is already under way"));
        }
        let Some(me) = self.me.get().and_then(std::sync::Weak::upgrade) else {
            lock(busy()).remove(&task_id);
            return Err(no(500, "Workroom is stopping"));
        };
        let what = if action == "push" {
            format!("Pushing {} to {}…", p.branch, p.remote)
        } else {
            format!(
                "Pushing {} to {} and opening a draft pull request into {}…",
                p.branch, p.remote, p.base
            )
        };
        self.tell(task_id, 0, &what);
        let action = action.to_string();
        std::thread::spawn(people::carried(move || {
            me.publish_now(task_id, &action, &p, &commands);
            lock(busy()).remove(&task_id);
        }));
        Ok(json!({"started": true, "commands": lines}))
    }

    /// Whether the branch online is still what was sent before; an error where it is not, with what git printed. Somebody
    /// who deleted it online or set it back may have done so for something in it that was not to be there: a commit that
    /// follows the one sent last would bring it back, and git would take that push. What is there now is kept as what
    /// was sent then, so the next push follows that.
    fn still_as_sent(&self, p: &Plan, again: &str) -> Result<(), (String, String)> {
        let (Some(last), Some(place)) = (&p.last, &p.place) else {
            return Ok(());
        };
        let only = |why: String| (why, String::new());
        let not_asked = "the remote could not be asked for the branch";
        let git = entry::find_program("git")
            .ok_or_else(|| only(format!("{not_asked}: git is not here.")))?;
        for url in &p.to {
            let name = format!("refs/heads/{}", p.branch);
            let args = ["ls-remote", "--", url, &name];
            let out = crate::ask::ask(&git, &args, RUN_TIME, &quiet(), Some(&p.dir))
                .map_err(|e| only(format!("{not_asked}: {e}")))?;
            if !out.status.success() {
                return Err((not_asked.to_string(), out.stderr));
            }
            // `COMMIT<tab>NAME`; another name that ends the same is not it.
            let there = out.stdout.lines().find_map(|l| {
                let (commit, of) = l.split_once('\t')?;
                (of == name).then_some(commit)
            });
            let (kept, what) = match there {
                // Its own commit is there already where a push went through and could not be noted.
                Some(there) if there == last || *there == p.sent => continue,
                Some(there) if worktree::is_ancestor(&p.dir, there, last).unwrap_or(false) => (
                    worktree::keep_sent(&p.dir, place, &p.branch, there),
                    "set back to an earlier commit online",
                ),
                Some(_) => return Err(only(others_words(again))),
                None => (
                    worktree::forget_sent(&p.dir, Some(place), &p.branch),
                    "deleted online",
                ),
            };
            kept.map_err(only)?;
            return Err(only(format!(
                "the branch was {what} since the last push. Nothing was sent. To send the work without what was taken away there, {again}."
            )));
        }
        Ok(())
    }

    fn publish_now(&self, task_id: i64, action: &str, p: &Plan, commands: &[Vec<String>]) {
        let mut said = String::new();
        let mut ended: Option<i32> = Some(0);
        let mut why = String::new();
        let mut ran = Vec::new();
        let again = if action == "push" {
            "press Push branch again"
        } else {
            "press Open draft PR again"
        };
        let as_sent = self.still_as_sent(p, again);
        if let Err((e, printed)) = &as_sent {
            (ended, why) = (None, e.clone());
            said.push_str(printed);
        }
        for c in commands.iter().filter(|_| as_sent.is_ok()) {
            ran.push(line(c));
            let args: Vec<&str> = c[1..].iter().map(String::as_str).collect();
            match crate::ask::ask(Path::new(&c[0]), &args, RUN_TIME, &quiet(), Some(&p.dir)) {
                Ok(out) => {
                    let text = format!("{}{}", out.stdout, out.stderr);
                    said.push_str(text.trim());
                    said.push('\n');
                    ended = out.status.code();
                    if !out.status.success() {
                        why = format!(
                            "{} ended with {}",
                            c[0],
                            ended.map_or("a signal".to_string(), |n| n.to_string())
                        );
                        break;
                    }
                    if c[0] == "git" {
                        if let Some(place) = &p.place {
                            if let Err(e) = worktree::keep_sent(&p.dir, place, &p.branch, &p.sent) {
                                eprintln!("what was sent of task {task_id} could not be kept: {e}");
                            }
                        }
                    }
                }
                Err(e) => {
                    ended = None;
                    why = format!("{} could not run: {e}", c[0]);
                    break;
                }
            }
        }
        let said = clip_ends(&redact(said.trim()), 4000);
        let ok = why.is_empty();
        // gh prints the new pull request's address last.
        let pr_url = said
            .lines()
            .rev()
            .map(str::trim)
            .find(|l| l.starts_with("https://") && !l.contains(char::is_whitespace))
            .unwrap_or("")
            .to_string();
        let detail = json!({"branch": p.branch, "remote": p.remote, "url": p.url, "into": p.base, "commands": ran, "dir": p.dir.to_string_lossy(),
                "result": if ok { "done" } else { "failed" }, "exit_code": ended, "why": why, "output": said, "pr": pr_url});
        if action == "push" {
            self.note(task_id, "person", "task.push", detail);
        } else {
            self.note(task_id, "person", "task.draft_pr", detail);
        }
        let text = match (ok, action) {
            (true, "push") => format!("Pushed {} to {} ({}).", p.branch, p.remote, p.url),
            (true, _) if !pr_url.is_empty() => format!(
                "Pushed {} and opened a draft pull request into {}: {pr_url}",
                p.branch, p.base
            ),
            (true, _) => format!(
                "Pushed {} and opened a draft pull request into {}.",
                p.branch, p.base
            ),
            (false, _) => {
                // One plain line; what the commands printed is the note's output, under Details.
                let told = push_refused::explain(&said, again)
                    .or_else(|| has_others(&said).then(|| others_words(again)));
                match told {
                    Some(h) => format!("Not done: {h}"),
                    None if ran.is_empty() && said.is_empty() => format!("Not done: {why}"),
                    None => match push_refused::hook_words(&said) {
                        Some(h) => format!("Not done: {h}."),
                        None => format!("Not done: {why}. What it printed is under Details."),
                    },
                }
            }
        };
        let output = if ok { String::new() } else { said };
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": text, "warn": !ok, "output": output}),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_shown_with_its_words_quoted_where_a_shell_needs_it() {
        let words: Vec<String> = [
            "gh",
            "pr",
            "create",
            "--title",
            "Fix the 'odd' case",
            "--body",
            "a; b",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(
            line(&words),
            r"gh pr create --title 'Fix the '\''odd'\'' case' --body 'a; b'"
        );
        assert!(!plain("-x") && !plain("") && !plain("a\nb") && plain("wr/t5"));
    }
}

#[cfg(test)]
#[path = "publish_tests.rs"]
mod sent;
