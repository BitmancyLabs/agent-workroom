//! What a person does with a project and a task: add, start, follow up, stop, update, merge, discard. A task is made
//! in `new_task.rs`.

use super::part_copies::has_worktree;
use super::*;
use crate::copy_size;
use std::time::Instant;

/// What a Stop stopped, as its answer names it. What each means for a person is in `task_cli/stop.rs`.
pub(crate) mod stopped {
    /// A turn that runs: it is asked to end, and its work is brought back after that.
    pub const TURN: &str = "turn";
    /// The same of an agent that only reads or tries things.
    pub const TURN_KEEPS_NOTHING: &str = "turn_keeps_nothing";
    pub const STARTING: &str = "starting";
    pub const COMMAND: &str = "command";
    pub const COMMAND_WAIT: &str = "command_wait";
    pub const MADE_FILES: &str = "made_files";
    pub const TURN_LINE: &str = "turn_line";
    pub const CHECK_WAIT: &str = "check_wait";
    pub const QUICK_CHECK_WAIT: &str = "quick_check_wait";
    pub const CUT_TURN: &str = "cut_turn";
    pub const FINISH_LINE: &str = "finish_line";
    /// Combined work left the line that its workflow's reader has not seen, or may not have.
    pub const FINISH_UNREAD: &str = "finish_unread";
    /// Finished work left the line that may be in the project already: that cannot be read there.
    pub const FINISH_NOT_KNOWN: &str = "finish_not_known";
}

/// The folder a person named for a project, by its real path: as a folder is named when a project is added any other
/// way (`adding::real_folder`), so a path typed from the home folder (`~/code/app`) is taken here as it is there.
fn project_folder(body: &Value) -> R<PathBuf> {
    adding::real_folder(body["path"].as_str().unwrap_or(""))
}

impl Engine {
    /// What a folder would be like as a project, before it is one: the first-project checks. Reads, changes nothing.
    pub fn check_project(&self, body: &Value) -> R<Value> {
        let real = project_folder(body)?;
        let track = self.may_track(&real);
        let keep = self.may_keep(&real);
        let mut checks = crate::first_project::checks(&real, &keep, self.copy_room().most());
        // The usual tools of its kinds that this machine has and agents are not shown yet: a check has no network.
        let kinds = crate::first_project::kind_names(&real);
        if let (false, Some(home), Ok(settings)) = (
            kinds.is_empty(),
            crate::paths::user_home(),
            crate::settings::Settings::load(),
        ) {
            let agent = self.agent_for(&real.to_string_lossy());
            checks.extend(crate::settings_checks::sandbox_tools_checks(
                &settings,
                &agent,
                &home,
                &self.home,
                Some(&kinds),
            ));
        }
        // The language versions it asks for that agents have only older, with the folder of this machine that has one.
        if let Some(home) = crate::paths::user_home() {
            let agent = self.agent_for(&real.to_string_lossy());
            let mut projects = self.project_folders()?;
            projects.push(real.clone());
            let var = |name: &str| std::env::var(name).ok();
            let gaps = crate::runtimes::gaps(
                &real,
                &projects,
                &agent.tools,
                std::path::Path::new(crate::runtimes::SYSTEM_BIN),
                &home,
                &var,
            );
            checks.extend(crate::runtimes::checks(
                &gaps,
                &agent.tools,
                &format!(
                    "workroom config project {} set",
                    worktree::shell_word(&real.to_string_lossy())
                ),
            ));
        }
        if let Err(why) = self.login_in(&real) {
            checks.insert(
                0,
                crate::checks::check("login", crate::checks::Status::Fail, why, vec![]),
            );
        }
        let shown = real.to_string_lossy().into_owned();
        let already = self.db(|c| project_folder::at(c, &shown))?;
        let mut out = crate::checks::list_json(&checks);
        out["path"] = json!(shown);
        out["name"] = json!(real
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "project".into()));
        out["already"] = json!(already.is_some());
        // A plain folder: adding it has Workroom keep its history itself (`keep`), or, asked for, starts tracking it
        // with git (`track`).
        let plain = worktree::inspect(&real).is_err();
        out["track"] = json!(plain && track.is_ok());
        out["keep"] = json!(plain && keep.is_ok());
        Ok(out)
    }

    /// Add a folder as a project. A folder git does not track yet is refused, unless the request says `keep_history`:
    /// then Workroom keeps its history itself, in its data folder, and writes nothing into the folder
    /// (`engine/kept.rs`); or `start_tracking`: then it is made a repository first (`git init` and a first commit of
    /// its files). Either is written to the record before the project is. `org` puts it in that organization, asked
    /// before anything is made; without it the project is where the settings file has its folder, or in the built-in one.
    /// `workspace` puts it in that workspace of its organization, asked before too.
    pub fn add_project(self: &Arc<Self>, body: &Value) -> R<Value> {
        let real = project_folder(body)?;
        let dir = real.to_string_lossy();
        let org = body["org"]
            .as_str()
            .map(str::trim)
            .filter(|o| !o.is_empty() && self.agents().org_of(&dir) != *o);
        // Said, with none in it or with one, it is where the project stands; left out, the settings file's word stays.
        let workspace = body["workspace"].as_str().map(str::trim);
        let into = workspace.filter(|w| !w.is_empty());
        if org.is_some() || into.is_some() {
            let there = org.map_or_else(|| self.agents().org_of(&dir).to_string(), str::to_string);
            self.may_be_in(&dir, &there, into)?;
        }
        // Before git is started in it: a first commit would take an account's sign-in with the rest.
        self.login_in(&real)
            .map_err(|why| no(400, format!("this folder is not added as a project: {why}")))?;
        let mut history = String::new();
        let repo = match worktree::inspect(&real) {
            Ok(r) => r,
            Err(_) if body["keep_history"].as_bool() == Some(true) => {
                let (r, git_dir) = self.start_keeping(&real)?;
                history = git_dir.to_string_lossy().into_owned();
                self.happened(
                    "person",
                    "project.keep",
                    "page",
                    json!({"path": real.to_string_lossy(), "history": history, "head": r.head}),
                );
                r
            }
            Err(e) if body["start_tracking"].as_bool() != Some(true) => {
                return Err(no(400, e));
            }
            Err(e) => {
                self.may_track(&real).map_err(|not| {
                    no(
                        400,
                        format!("{e}, and Workroom does not start tracking it: {not}"),
                    )
                })?;
                let r = worktree::start_tracking(&real, "Start tracking with Workroom")
                    .map_err(|e| no(500, e))?;
                self.happened(
                    "person",
                    "project.track",
                    "page",
                    json!({"path": real.to_string_lossy(), "branch": r.branch, "head": r.head}),
                );
                r
            }
        };
        let name = match body["name"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(n) => n.to_string(),
            None => real
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "project".into()),
        };
        let shown = real.to_string_lossy().into_owned();
        let exists = self.db(|c| project_folder::at(c, &shown))?;
        if exists.is_some() {
            return Err(no(409, "that folder is already a project here"));
        }
        let id = self.db(|c| {
            let new = project_folder::New {
                name: &name,
                folder: &shown,
                base_branch: &repo.branch,
                history: &history,
                kind: "",
            };
            project_folder::add(c, &new)
        })?;
        self.happened(
            "person",
            "project.add",
            &format!("project/{id}"),
            json!({"name": name, "path": shown, "base_branch": repo.branch, "head": repo.head,
                "kept": !history.is_empty()}),
        );
        self.emit(0, 0, "state", json!({"project": id}));
        if let Some(org) = org {
            // With its workspace in the same save, which has nothing more to change after that.
            self.put_in_org(id, (org, into), None).map_err(|r| Refusal {
                text: format!(
                    "{name} is added as a project, in the organization {}. It could not be put in {org}: {}",
                    self.agents().org_of(&dir),
                    r.text
                ),
                ..r
            })?;
        }
        if let Some(workspace) = workspace {
            self.set_project_workspace(id, workspace)
                .map_err(|r| Refusal {
                    text: format!(
                    "{name} is added as a project. Which workspace it is in could not be saved: {}",
                    r.text
                ),
                    ..r
                })?;
        }
        self.row("projects", id)
    }

    /// Make the task's worktree and branch, and start the agent on it. A start that failed part-way (the sandbox
    /// could not be made, say) left the worktree and the session behind: pressing Start again uses them.
    pub fn start_task(self: &Arc<Self>, task_id: i64) -> R<Value> {
        self.start_task_as(task_id, "person")
    }

    /// The person runs the agent on the task's text where the task is, whatever its workflow would begin.
    pub fn start_task_here(self: &Arc<Self>, task_id: i64) -> R<Value> {
        self.start_before(task_id, "person", true)
            .unwrap_or_else(|| self.begin_task_as(task_id, "person"))
    }

    /// A task that was just made is started, unless its workflow's first step does something by itself as an item comes
    /// in: it is on its way then.
    pub(super) fn start_made(self: &Arc<Self>, task_id: i64, by: &str) -> R<Value> {
        let task = self.row("tasks", task_id)?;
        let text = |key: &str| task[key].as_str().unwrap_or("");
        let begins = text("workflow") != crate::workflows::BUILTIN
            && self
                .version(text("workflow_sha"))
                .ok()
                .and_then(|p| task_facts::step_of(&p, text("step")).cloned())
                .is_some_and(|s| s["on"]["enter"].as_array().is_some_and(|a| !a.is_empty()));
        if begins {
            return self.task_view(task_id);
        }
        self.start_task_as(task_id, by)
    }

    /// [`Engine::start_task`], by whoever starts it: the person, or a project's coordinator (`leads.rs`), whose
    /// agent the record then names. One that waits (for other tasks, for room in its workflow) is started from there.
    pub(super) fn start_task_as(self: &Arc<Self>, task_id: i64, by: &str) -> R<Value> {
        self.start_before(task_id, by, false)
            .unwrap_or_else(|| self.begin_task_as(task_id, by))
    }

    /// The start itself, once nothing of the task's own waits and its workflow has no step to begin in: a turn on the
    /// task's text, where the task is.
    pub(super) fn begin_task_as(self: &Arc<Self>, task_id: i64, by: &str) -> R<Value> {
        self.require_consent()?;
        self.has_a_program(task_id)?;
        let task = self.row("tasks", task_id)?;
        if task["state"] != TaskState::New {
            return Err(no(
                409,
                "this task was started already; send a follow-up instead",
            ));
        }
        // Started, and waiting in line for room: it starts by itself.
        if self.in_line(task_id) {
            return self.task_view(task_id);
        }
        self.not_while_flowing(task_id)?;
        // An item that came from outside runs nothing until the person has read it and let it in: a start would
        // give its text to an agent all the same.
        if actions::Flow::of(&task).waiting_for_person() == "held" {
            return Err(no(
                409,
                "this item came from outside and waits for you to let it in: read it, then press Let it in",
            ));
        }
        let tried = task["worktree"].as_str().is_some_and(|w| !w.is_empty());
        let sid = self.worktree_and_session(task_id, by)?;
        if tried {
            self.newest_for_start(task_id)?;
        }
        let prompt = task["prompt"].as_str().unwrap_or("");
        if let Err(e) = self.begin_turn_with(sid, prompt, by, self.task_attached(task_id)) {
            self.start_failed(task_id, sid, &e);
            return Err(e);
        }
        self.task_view(task_id)
    }

    /// A start that is pressed again after one that failed: the task's copy, which holds no work yet, is brought up to
    /// the project as it is now. What the person did about the failure (moved big files out, say) then counts.
    fn newest_for_start(&self, task_id: i64) -> R<()> {
        // An attempt keeps the commit that all attempts at its work start from (`starts_from`), and a task begun from an
        // earlier message of another the one that task stood at.
        if self.attempt_of(task_id)?.is_some() || self.begun_from(task_id)?.is_some() {
            return Ok(());
        }
        let _one_at_a_time = self.starting.of(task_id);
        let task = self.row("tasks", task_id)?;
        let mut newer = Vec::new();
        for row in std::iter::once(task).chain(self.parts_of(task_id)?) {
            newer.extend(self.start_over(&row)?);
        }
        if newer.is_empty() {
            return Ok(());
        }
        self.drop_task_lives(task_id);
        for text in newer {
            self.emit(task_id, 0, "note", json!({ "text": text }));
        }
        Ok(())
    }

    /// Bring the worktree of a task that holds no work yet, or of its part in another project, up to that project as it
    /// is now. Gives what to say, or nothing where it was so already.
    fn start_over(&self, task: &Value) -> R<Option<String>> {
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        let of = |row: &Value, key: &str| row[key].as_str().unwrap_or("").to_string();
        let (wt, base) = (of(task, "worktree"), project.base_branch().to_string());
        let task_id = task["id"].as_i64().unwrap_or(0);
        self.save_kept(&project, &format!("task {task_id} started"))?;
        let Some(tip) = worktree::start_over_at_base(Path::new(&wt), &of(task, "base_sha"), &base)
            .map_err(|e| no(409, e))?
        else {
            return Ok(None);
        };
        self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET base_sha = ?1, head_sha = ?1 WHERE id = ?2",
                params![tip, task_id],
            )
        })?;
        if task["part_of"] != 0 {
            let name = project["name"].as_str().unwrap_or("");
            return Ok(Some(format!(
                "The task's copy of {name} has that project's files as they are now."
            )));
        }
        Ok(Some(if kept::is_kept(&project) {
            "The task's copy has your folder's files as they are now.".to_string()
        } else {
            format!("The task starts from {base} as it is now.")
        }))
    }

    /// A task's first start failed: the person can press Start again.
    pub(super) fn start_failed(&self, task_id: i64, sid: i64, e: &Refusal) {
        self.note(
            task_id,
            "workroom",
            "task.start_failed",
            json!({"session": sid, "why": clip(&e.text, 1000)}),
        );
        self.set_task(
            task_id,
            TaskState::New,
            &format!(
                "the start failed: {}. Press Start again, or discard the task.",
                clip(&e.text, 300)
            ),
        );
        self.notice_not_started(task_id, &e.text);
    }

    /// The files and images attached to the task's own prompt when it was made: they go with that prompt, at the
    /// start and whenever an agent is told the task's text in a new conversation.
    pub(super) fn task_attached(&self, task_id: i64) -> composer::Extra {
        self.db(|c| {
            db::one(
                c,
                "SELECT a.extra, t.source FROM task_attachments a JOIN tasks t ON t.id = a.task_id WHERE a.task_id = ?1",
                params![task_id],
            )
        })
        .ok()
        .flatten()
        .map(|row| {
            let mut extra = composer::Extra::stored_in(&row);
            extra.docs.iter_mut().for_each(|d| d.of_item = true);
            extra.by_lead = row["source"]
                .as_str()
                .is_some_and(|s| s.starts_with("lead:"));
            extra
        })
        .unwrap_or_default()
    }

    /// The task's worktree, branch and author session: made on the first start, by whoever started it (`actor`: the
    /// person, or the task's workflow), and found again afterwards. Returns the session. A copy that was made once and is
    /// gone is not made anew here: the task would go on from the newest files, without its earlier work, and say nothing.
    pub(super) fn worktree_and_session(&self, task_id: i64, actor: &str) -> R<i64> {
        let task = self.row("tasks", task_id)?;
        if !self.is_chat(task_id) {
            self.needs_its_copies(&task, actor)?;
        }
        self.parts_worktrees(task_id, actor)?;
        if has_worktree(&task) {
            return Ok(self.author_session(task_id)?["id"].as_i64().unwrap_or(0));
        }
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        let NewWorktree {
            branch,
            shown,
            base_sha,
            head,
            first,
        } = self.make_worktree(&task, &project)?;
        let base = project.base_branch();
        let agent_id = self.agent_id(task_id);
        let sid = self.db(|c| {
            db::exec(
                c,
                WORKTREE_MADE,
                params![branch, shown, base_sha, head, task_id],
            )?;
            db::insert(
                c,
                "INSERT INTO sessions (task_id, role, agent, state, created_ts) VALUES (?1, 'author', ?2, 'idle', ?3)",
                params![task_id, agent_id, now()],
            )
        })?;
        self.happened(
            actor,
            "task.start",
            &subject(task_id),
            json!({"branch": branch, "worktree": shown, "base": base, "base_sha": base_sha, "head": head, "session": sid}),
        );
        let begun = self.begun_from(task_id)?.is_some();
        let made = if project["kind"] == chats::CHATS {
            "The chat has a scratch folder of its own, empty, in the sandbox.".to_string()
        } else if begun && kept::is_kept(&project) {
            "The task works on a copy of your folder, with the files as they were at that point. Your folder does not change until you keep the work.".to_string()
        } else if begun {
            format!(
                "Worktree made on branch {branch}, from the files as they were at that point ({}).",
                &head[..head.len().min(10)]
            )
        } else if kept::is_kept(&project) {
            "The task works on a copy of your folder, with your files as they are now. Your folder does not change until you keep the work.".to_string()
        } else {
            format!(
                "Worktree made on branch {branch}, from {base} at {}.",
                &base_sha[..base_sha.len().min(10)]
            )
        };
        self.emit(task_id, sid, "note", json!({ "text": made }));
        if project["kind"] != chats::CHATS {
            self.say_short_of_room(task_id, sid);
        }
        match first {
            Some(Value::Null) => {}
            Some(note) => {
                self.emit(task_id, sid, "note", note);
            }
            // Off the turn's path: a note follows when the base is behind the remote branch it follows.
            None => self.look_at_base_remote(task_id, sid, base_remote::Look::Start),
        }
        Ok(sid)
    }

    /// Make the worktree of a task, or of its part in another project, on a branch of its own from that project's newest
    /// files. The caller writes it down ([`WORKTREE_MADE`]).
    pub(super) fn make_worktree(&self, task: &Value, project: &Value) -> R<NewWorktree> {
        let task_id = task["id"].as_i64().unwrap_or(0);
        let repo = Path::new(project.folder());
        let stem = branch_name(task_id, task["title"].as_str().unwrap_or(""));
        // Another Workroom (another home folder) may have used the name in this repository already.
        let branch = (1..=50)
            .map(|n| {
                if n == 1 {
                    stem.clone()
                } else {
                    format!("{stem}-{n}")
                }
            })
            .find(|b| !worktree::branch_exists(repo, b))
            .ok_or_else(|| no(409, format!("no free branch name like {stem}")))?;
        let worktree = self.home.join("worktrees").join(format!("t{task_id}"));
        let base = project.base_branch();
        let newest = || {
            // With base.check_remote = "update", the base is brought up to date with its remote branch first.
            let first = self.base_up_first(task_id, project, base_remote::Look::Start);
            // A plain folder: the task starts from the person's newest files.
            self.save_kept(project, &format!("task {task_id} started"))?;
            Ok((
                first,
                worktree::base_tip(repo, base).map_err(|e| no(409, e))?,
            ))
        };
        let (first, base_sha, head) = match self.begins_at(task_id, repo, base)? {
            Some(at) => (Some(Value::Null), at.counted_from, at.commit),
            None => {
                let (first, tip) = self.starts_from(task_id, repo, newest)?;
                (first, tip.clone(), tip)
            }
        };
        self.room_for_a_copy(copy_size::Own::of(repo, &head))?;
        worktree::worktree_add_at(repo, &worktree, &branch, &head).map_err(|e| no(409, e))?;
        let shown = worktree.to_string_lossy().into_owned();
        Ok(NewWorktree {
            branch,
            shown,
            base_sha,
            head,
            first,
        })
    }

    /// The person's Stop. Finished work that waits to go into the project leaves its line, whether anything runs or not.
    /// The answer names what was stopped (`stopped`, keys of [`stopped`]).
    pub fn stop(&self, task_id: i64) -> R<Value> {
        let line = self.finish_stopped(task_id);
        let ran = self.stop_running(task_id);
        // The project's coordinator does not start what they stopped (`actions/by_lead.rs`), until a turn has begun since.
        if ran.is_ok() || matches!(line, Ok(Some(_))) {
            let turn = self.last_turn(task_id).0;
            self.flow_keep(task_id, task_facts::STOPPED, &json!({"turn": turn}));
        }
        match (ran, line) {
            (Ok(ran), Ok(Some(left))) => Ok(json!({"ok": true, "stopped": [ran, left]})),
            (Ok(ran), _) => Ok(json!({"ok": true, "stopped": [ran]})),
            (Err(e), Ok(Some(left))) if e.status == 409 => {
                Ok(json!({"ok": true, "stopped": [left]}))
            }
            (Err(e), Err(why)) if e.status == 409 => Err(why),
            (Err(e), _) => Err(e),
        }
    }

    /// Stop what runs in the task now. Returns what that was (a key of [`stopped`]).
    pub(super) fn stop_running(&self, task_id: i64) -> R<&'static str> {
        let mut running = self.running_session(task_id)?;
        if running.is_none() {
            // A turn whose files are still being copied is stopped too, and so is a command of the task's workflow.
            if self.stop_starting(task_id)? {
                return Ok(stopped::STARTING);
            }
            if let Some(what) = self.stop_command(task_id)? {
                return Ok(what);
            }
            // A turn that waits in line for room does not start.
            if self.out_of_line(task_id)? {
                return Ok(stopped::TURN_LINE);
            }
            // An item that waits in its step for the project's check waits no more.
            if let Some(what) = self.stop_check_wait(task_id)? {
                return Ok(what);
            }
            // It may have been written between the two looks.
            running = self.running_session(task_id)?;
        }
        let Some(s) = running else {
            return Err(no(409, "nothing is running for this task"));
        };
        let sid = s["id"].as_i64().unwrap_or(0);
        let live = lock(&self.live).get(&sid).cloned();
        let Some(live) = live else {
            // Cut by the last stop, and its work still on the way back: it does not go on by itself then.
            if self.stop_bringing_back(task_id)? {
                return Ok(stopped::CUT_TURN);
            }
            return Err(no(409, "the session is not running in this Workroom"));
        };
        // Asked before it is ended: afterwards no turn may run that says it.
        let what = if self.access_now(task_id).keeps_nothing() {
            stopped::TURN_KEEPS_NOTHING
        } else {
            stopped::TURN
        };
        self.end_turn(
            (task_id, sid, &live),
            None,
            (
                "Stop asked by a person. The agent's processes were ended.",
                "Stop asked by a person before the agent's program had started. It is not started.",
            ),
        );
        // A pause of its agent was ending the turn, and it was kept to go on just before the stop came.
        if self.turn_kept(sid) {
            self.out_of_line(task_id)?;
        }
        Ok(what)
    }

    /// End the turn that runs in a session: for the person, or with the outcome `early` as its step has no need of it any
    /// more (`ended_early.rs`). The item is told the first of `said`, or the second where the agent's program had not
    /// started yet.
    pub(super) fn end_turn(
        &self,
        (task_id, sid, live): (i64, i64, &Live),
        early: Option<String>,
        said: (&str, &str),
    ) {
        let by_person = early.is_none();
        {
            // Both at once: where the person stops it too, whoever comes first or last, the stop is theirs.
            let mut outcome = lock(&live.ended_early);
            if !by_person && live.stop_asked.load(Ordering::SeqCst) {
                return;
            }
            *outcome = early;
            // The flag first: a turn whose program does not exist yet reads it before and after starting the program.
            live.stop_asked.store(true, Ordering::SeqCst);
            // The same after a restart, where Workroom had just ended the turn itself.
            if by_person {
                self.save_once("that a person stopped the turn", |c| {
                    db::exec(
                        c,
                        "UPDATE turns SET ended_why = ?1, ended_kind = '' WHERE session_id = ?2 AND state = 'running' AND ended_why != ''",
                        params![turn::STOPPED_BY_PERSON, sid],
                    )
                    .map(|_| ())
                });
            }
        }
        *lock(&live.steerable) = None;
        self.stop_turns_runs(task_id);
        // The program is ended through its own handle. Its input is not touched here: a write to a program that
        // does not read may be holding the input's lock, and ending the program is what frees that write.
        let handle = lock(&live.turn)
            .as_ref()
            .map(|h| (h.child.clone(), h.unit.clone()));
        let had_program = handle.is_some();
        let mut units = Vec::new();
        // Where the program does not exist yet, nothing is stopped here: the turn's thread ends it as soon as it
        // has started it. Stopping a scope that is only now being made is what must not be waited on.
        if let Some((child, unit)) = handle {
            live.end_program(&child);
            if let Some(unit) = &unit {
                kill_unit(unit);
            }
            units = lock(&live.fence).stop();
        }
        self.happened(
            if by_person { "person" } else { "workroom" },
            "session.stop",
            &subject(task_id),
            json!({"session": sid, "units_stopped": units, "program_was_running": had_program}),
        );
        let text = if had_program { said.0 } else { said.1 };
        let mut note = json!({"text": text});
        if !by_person {
            // A line of its own in the conversation: nobody asked for this one.
            note["ended_early"] = json!(true);
        }
        self.emit(task_id, sid, "note", note);
    }

    // ------------------------------------------------------------------ merge

    /// Merge the task into its base branch. `seen` is the commit the page showed the person: it must be said, and a
    /// merge of anything else is refused, so what is merged is always what was looked at. Nothing else stands between
    /// the person and the merge: whether a change is read by a second agent first is a step of the person's own
    /// workflow, not a rule of this program.
    ///
    /// `choices` is only for a plain folder Workroom keeps: for each file the person and the agent both changed, which
    /// version they keep (`mine`, `agent` or `both`); a keep that meets such a file without a choice is refused with
    /// the files listed in the answer's `api.both_changed`, and nothing changes.
    ///
    /// With other finished work ahead of it, or its check still running, the task takes its place in the project's line
    /// (`finish_line.rs`) and the answer says so (`in_line`).
    ///
    /// `says`: what its pull request is to say, where the work goes online (`pull_text.rs`).
    pub fn merge(
        &self,
        task_id: i64,
        seen: Option<&str>,
        choices: Option<&Value>,
        says: &str,
    ) -> R<Value> {
        self.not_for_a_chat(task_id, "finish")?;
        let Some(seen) = seen.filter(|s| !s.trim().is_empty()) else {
            return Err(no(
                400,
                "Not merged: the request must name `head`, the commit you looked at (GET /api/tasks/N/diff gives it).",
            ));
        };
        self.finish_or_wait(task_id, seen, choices, says)
    }

    /// The task at rest, with the commit the person looked at as its work: what a finish needs. Its row, and its
    /// project's.
    pub(super) fn ready_to_finish(&self, task_id: i64, seen: &str) -> R<(Value, Value)> {
        self.not_an_attempt(task_id, "finished")?;
        let task = self.counted(self.row("tasks", task_id)?);
        let state = task["state"].as_str().unwrap_or("");
        if state != TaskState::Idle {
            return Err(no(
                409,
                format!("only finished work can be merged; this task is {state}"),
            ));
        }
        if self.running_session(task_id)?.is_some() {
            return Err(no(
                409,
                "a turn is running in this task; wait for it or stop it first",
            ));
        }
        self.not_while_flowing(task_id)?;
        self.needs_its_copies(&task, "person")?;
        let wt = Path::new(task["worktree"].as_str().unwrap_or(""));
        if worktree::merge_head(wt).is_some() {
            let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
            if let Some(choose) = self.choice_before_finish(&task, &project) {
                return Err(choose);
            }
            let files = worktree::unmerged(wt).unwrap_or_default();
            return Err(combine_first(
                project.base_branch(),
                &files,
                true,
                &self.who_changed_words(&task, &project, &files),
            ));
        }
        if let Some((name, files)) = self.parts_in_two(task_id) {
            return Err(combine_first(
                &format!("the project {name}"),
                &files,
                true,
                "",
            ));
        }
        let head = worktree::head(wt).map_err(|e| no(500, e))?;
        // It names the work in the other projects, which has moved on where it does not.
        if seen != head || self.name_parts(task_id, wt)?.is_some() {
            return Err(no(
                409,
                "Not merged: the change is not the one you were looking at any more. Look at it again, then merge.",
            ));
        }
        let project_id = task["project_id"].as_i64().unwrap_or(0);
        self.parts_still_allowed(task_id, project_id)?;
        let project = self.row("projects", project_id)?;
        Ok((task, project))
    }

    /// [`Engine::merge`] of the commit `seen`. `ran` is set when the command that writes the project's made files ran.
    pub(super) fn merge_seen(
        &self,
        task_id: i64,
        seen: &str,
        choices: Option<&Value>,
        ran: &std::cell::Cell<bool>,
    ) -> R<Value> {
        // The same lock a turn starts under: no turn of this task starts while it is being merged.
        let one_at_a_time = self.starting.of(task_id);
        let (task, project) = self.ready_to_finish(task_id, seen)?;
        // Of the project as it is used here, its command after Finish too: a setting saved since the line looked counts.
        if !self.may_go_unseen(task_id, &project) {
            return Err(no(409, "Not finished: look at the combined work first."));
        }
        let head = seen.to_string();
        let base = project.base_branch();
        let message = finish_message(&task);
        // A plain folder: what the person changed since the last save is saved first, so the merge keeps it.
        self.save_kept(&project, &format!("task {task_id}'s work was kept"))?;
        let folder = Path::new(project.folder());
        let plain = kept::is_kept(&project);
        if !plain && choices.is_some_and(|c| !c.is_null()) {
            return Err(no(
                400,
                "`choices` is only for a plain folder whose history Workroom keeps",
            ));
        }
        let choices = if plain {
            self.choices_at_finish(&task, &project, &head, choices)?
        } else {
            BTreeMap::new()
        };
        self.finish_from(task_id, folder, base)?;
        self.finish_cut_here("before");
        // Files a command of the person's writes, which both sides changed: written again from the two together.
        let (_one_at_a_time, made) = self.made_at_finish(
            one_at_a_time,
            &task,
            &project,
            &head,
            &message,
            &choices,
            ran,
        )?;
        let with_why = |mut refused: Refusal| {
            if let Some(why) = &made.failed {
                refused.text = format!("{} {why}", refused.text);
            }
            if let Some(ask) = refused.api.as_mut().and_then(|a| a.get_mut("combine")) {
                if let Some(why) = &made.failed {
                    ask["why"] = json!(why);
                }
                // Which agent that is, where the task goes through several.
                ask["by"] = json!(self.who_combines(&task, None).map(|c| c.name));
            }
            refused
        };
        let sha = if let (true, Some(sha)) = (plain, &made.merged) {
            sha.clone()
        } else if plain {
            worktree::keep_work(folder, base, &head, &message, &choices)
                .map_err(|why| self.keep_refused(why, &task, &project, &head))
                .map_err(with_why)?
        } else {
            match made.merged {
                Some(sha) => sha,
                None => self
                    .merge_repo(&task, &project, &head, &message)
                    .map_err(with_why)?,
            }
        };
        self.finish_cut_here("committed");
        self.went_in(&task, &project, &head, &sha, &choices, None)
    }

    /// What follows once the project holds a task's work, as the commit `sha`: the task is finished, and the project's
    /// command after Finish starts. `again`: a stop of Workroom or a fault cut this, for a task finished at that time, so
    /// what was done of it already is not done twice.
    ///
    /// An error never means that the work is not in. The line brings what is left to its end (`finish_landed`); the
    /// command after Finish starts when all before it is done. A record that cannot be written holds nothing up: the
    /// entry waits beside it (`recorder.rs`), and there is one, however often this runs.
    pub(super) fn went_in(
        &self,
        task: &Value,
        project: &Value,
        head: &str,
        sha: &str,
        choices: &BTreeMap<String, worktree::Choice>,
        again: Option<i64>,
    ) -> R<Value> {
        let task_id = task["id"].as_i64().unwrap_or(0);
        let (branch, base) = (task["branch"].as_str().unwrap_or(""), project.base_branch());
        let folder = Path::new(project.folder());
        let plain = kept::is_kept(project);
        // Its pull request, where it was merged online.
        let online = self.pull_row(task_id).unwrap_or(Value::Null);
        // Of a task's part in another project the task's conversation tells.
        let told_in = self.told_in(task_id);
        let part = told_in != task_id;
        let name = project["name"].as_str().unwrap_or("");
        // The person kept their own version of all of it, or the project had the same already.
        let nothing_new = worktree::changed_nothing(folder, sha);
        // Its work in other projects, which went in before this.
        let elsewhere = !part_lines::named_at(folder, head).is_empty();
        if !plain {
            // The base holds the task as one commit; its turns stay readable in Workroom, never on a branch.
            let name = format!("T{task_id}-{}", &head[..head.len().min(12)]);
            match worktree::keep_finished(folder, &name, head) {
                Err(e) if again.is_none() => {
                    self.emit(told_in, 0, "note", json!({"text": format!(
                        "The task's own commits could not be kept apart from {base}, so its branch stays: {e}"
                    )}));
                }
                _ => {}
            }
        }
        // Before the first write that can fail: only this call knows the choices.
        self.say_kept_at_finish(task, project, head, sha, choices);
        self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET merge_sha = ?1, head_sha = ?2 WHERE id = ?3",
                params![sha, head, task_id],
            )
        })?;
        // Nobody waits for what a run of its agent's says any more, and it holds a place on the machine.
        self.stop_runs(task_id);
        self.drop_task_lives(task_id);
        // Its check copy's build output seeds the next tasks' first checks, where the whole commit went in. After a cut
        // the person's choices, which only a plain folder has, are not known any more.
        let whole = choices.is_empty() && (again.is_none() || !plain);
        self.keep_as_seed(task_id, whole.then_some(head));
        let mut tidied = self.tidy_merged(task, folder, base);
        if again.is_some() {
            // Removed by the time before, it is removed.
            let worktree = task["worktree"].as_str().unwrap_or("");
            tidied.worktree_removed |=
                !tidied.set_aside && !worktree.is_empty() && !Path::new(worktree).exists();
            tidied.branch_removed |=
                !branch.is_empty() && worktree::head_of(folder, branch).is_err();
        }
        self.finish_cut_here("tidied");
        // Its check did not pass on what went in: the record and the conversation say so.
        let check = self.not_passed(task_id, head);
        if again.is_none() || !self.merge_is_recorded(task_id, sha)? {
            let mut detail = json!({"branch": branch, "into": base, "merge_commit": sha, "head": head,
                "worktree_removed": tidied.worktree_removed, "branch_removed": tidied.branch_removed});
            if !online.is_null() {
                detail["pull_request"] = online["number"].clone();
            }
            if part {
                detail["part_of"] = json!(told_in);
            }
            if !check.is_null() {
                detail["check"] = json!({"id": check["id"], "state": check["state"], "current": check["current"]});
            }
            self.happened("person", "task.merge", &subject(task_id), detail);
        }
        self.finish_cut_here("recorded");
        // Workroom's own source with no command for after Finish: the person is told how to run the new version.
        let own_source = if self::after_finish::commands(project).is_empty() {
            std::env::current_exe()
                .ok()
                .and_then(|exe| own_source_words(&exe, folder))
                .unwrap_or_default()
        } else {
            String::new()
        };
        if task["state"] != TaskState::Merged {
            // Written for certain first: a task that is not marked would look as if its work were still to go in.
            self.db(|c| task_state(c, task_id, TaskState::Merged, "merged"))?;
            // The page shows a note with `went_in_check` or `warn` in sight, not in a folded group.
            let although = match check["words"].as_str() {
                Some(words) => format!(" It was finished although its check {words}."),
                None => String::new(),
            };
            // Of a part's work too the task's own finish says it, once.
            let left = match part {
                true => String::new(),
                false => self.and_not_brought_back(task_id),
            };
            self.emit(
                told_in,
                0,
                "note",
                json!({"went_in_check": check["id"], "warn": !left.is_empty(), "text": if part && plain {
                    format!("The task's work in {name} is in its folder now.")
                } else if part {
                    format!("Merged {branch} into {base} of {name}: {}.{}", &sha[..sha.len().min(10)], tidied.words(branch, base))
                } else if plain && nothing_new && elsewhere {
                    "The task is finished. Its work is in its other projects; nothing in your folder changed.".to_string()
                } else if plain && nothing_new {
                    "The task is finished. Nothing in your folder changed: none of this task's changes were left to add.".to_string()
                } else if plain {
                    "The task's work is in your folder now.".to_string()
                } else if let Some(merged) = finish_pull::merged_words(&online) {
                    format!("{merged} The project here has it: {}.{}{own_source}", &sha[..sha.len().min(10)], tidied.words(branch, base))
                } else {
                    format!("Merged {branch} into {base} in the project folder: {}.{}{own_source}", &sha[..sha.len().min(10)], tidied.words(branch, base))
                } + if plain { &tidied.stays } else { "" } + &although + &left}),
            );
            self.set_task(task_id, TaskState::Merged, "merged");
        }
        self.disk_room_soon(&tidied);
        // Done a second time, after a stop, each finds nothing left to do.
        self.quiet_parts_end(task_id);
        self.own_words_went_in(task_id, sha);
        self.beginning_went_in(task_id, sha);
        self.finish_cut_here("merged");
        if !again.is_some_and(|since| self.after_finish_began(task_id, since)) {
            self.after_finish_start(task, project, sha);
        }
        Ok(json!({"ok": true, "merge_commit": sha, "changed": !nothing_new || elsewhere}))
    }

    /// Whether the entry for the finish that made the commit `sha` is written, or waits beside the record to be. An
    /// error: it cannot be told now, so no second one is written.
    fn merge_is_recorded(&self, task_id: i64, sha: &str) -> R<bool> {
        // First what waits: a step leaves there only once it is in the record, so one that is on its way is seen.
        if self.recorder.waits("task.merge", "merge_commit", sha) {
            return Ok(true);
        }
        self.is_recorded(task_id, "task.merge", "merge_commit", sha)
    }

    /// Merge a task's commit into the base branch of a repository of the person's own.
    pub(super) fn merge_repo(
        &self,
        task: &Value,
        project: &Value,
        head: &str,
        message: &str,
    ) -> R<String> {
        let repo = Path::new(project.folder());
        let base = project.base_branch();
        let was = task["base_sha"].as_str().unwrap_or("");
        let message = worktree::Message {
            text: message,
            programs: &self.programs(),
        };
        worktree::merge(repo, base, was, head, message).map_err(|e| match e {
            worktree::NotMerged::Clash(files) => combine_first(
                base,
                &files,
                false,
                &self.who_changed_at_finish(task, project, head, &files),
            ),
            worktree::NotMerged::Other(why) => no(409, why),
        })
    }

    /// Bring the base branch into the task's branch, in the task's worktree. Where both changed the same lines
    /// the author is asked to resolve it, and the commit at the end of that turn concludes the merge. Asked for again
    /// while such a merge is not concluded (the turn failed, or left a file with both sides marked), the author is
    /// asked again.
    /// `look`: the person wants its agent to look where the text of a removed file belongs that Workroom found nowhere.
    pub fn update(self: &Arc<Self>, task_id: i64, look: bool) -> R<Value> {
        let updated = self.update_and_look(task_id, "person", look)?;
        // What it was sent back out of the line of finished work for is seen to now.
        self.finish_updated(task_id);
        self.update_is_through(task_id);
        Ok(updated)
    }

    /// An update was made, or its last file was settled, as the person asked: the workflow looks at the item again where
    /// it waits for that (`actions/after_update.rs`).
    pub(super) fn update_is_through(&self, task_id: i64) {
        if self
            .row("tasks", task_id)
            .is_ok_and(|t| update_waits::holds_an_outcome(&t))
        {
            self.after_making(task_id);
        }
    }

    /// [`Engine::update`], asked for by `by`: the person, or the task's agent (`bring_in_newest`).
    pub(super) fn update_by(self: &Arc<Self>, task_id: i64, by: &str) -> R<Value> {
        self.update_and_look(task_id, by, false)
    }

    fn update_and_look(self: &Arc<Self>, task_id: i64, by: &str, look: bool) -> R<Value> {
        let ran = std::cell::Cell::new(false);
        let done = self.update_now(task_id, by, look, &ran);
        if ran.get() {
            self.after_making(task_id);
        }
        // It may have asked the person with no turn, whose end would tell the bell.
        self.notice_choice_at_rest(task_id);
        done
    }

    /// What came of the update that an outcome waits for: written first, and only then is the update owed no more. One
    /// that was made as far as two versions of files, or files still to be written, is waited for still by those.
    pub(super) fn update_settled(&self, task_id: i64, made: &R<Value>) {
        let under_way = self.combining(task_id) || self.made_waits(task_id);
        let why = match made {
            // A turn began first, and the update waits for its end.
            Ok(_) if !under_way && !matches!(self.running_session(task_id), Ok(None)) => return,
            Err(e) if !under_way => json!({"why": e.text}),
            _ => Value::Null,
        };
        self.flow_keep(task_id, update_waits::NOT_MADE, &why);
        self.update_waits_no_more(task_id);
    }

    /// [`Engine::update_by`]. `ran` is set when the command that writes the project's made files ran.
    fn update_now(
        self: &Arc<Self>,
        task_id: i64,
        by: &str,
        look: bool,
        ran: &std::cell::Cell<bool>,
    ) -> R<Value> {
        self.not_for_a_chat(task_id, "update from")?;
        self.not_an_attempt(task_id, "updated")?;
        // Before the merge: an update with conflicts starts the author, and a refusal after the merge would leave
        // the worktree in a merge nobody concludes.
        self.require_consent()?;
        // For the line of finished work: the person may take the task out of it, or stop it, at any time before its
        // agent begins.
        let called_off = || by == finish_combine::FOR_THE_LINE && !self.finish_combining(task_id);
        // Whether its agent can do something about a file that has no marks: else the person is asked at once.
        let for_the_agent =
            |t: &versions::TwoVersions| t.for_the_agent() || (look && t.can_be_looked_for());
        let mut ask_instead = None;
        // Files with two versions and no marks in them.
        let mut open: Vec<versions::TwoVersions> = Vec::new();
        // Who changed the files too, or what is left of them, as the conversation says it.
        let mut who = String::new();
        // The other projects the task changes too (`parts_update.rs`).
        let parts;
        // The files, and what the agent is asked to do about them (`combining.rs`).
        let (files, text) = 'merged: {
            let one_at_a_time = self.starting.of(task_id);
            if called_off() {
                return self.task_view(task_id);
            }
            let task = self.counted(self.row("tasks", task_id)?);
            let state = task["state"].as_str().unwrap_or("");
            // While a turn runs, the update waits for it to end and happens then, before a waiting message goes:
            // the agent is not stopped, and the person need not come back to ask again (`update_waiting`).
            if state == TaskState::Working
                || (state == TaskState::Idle && self.running_session(task_id)?.is_some())
            {
                return self.update_when_turn_ends(task_id, &task, by);
            }
            if state != TaskState::Idle {
                return Err(no(
                    409,
                    format!("a task is updated when its work is at rest; this task is {state}"),
                ));
            }
            // Nothing of it changes while files a command writes are written again.
            if self.is_making(task_id) {
                self.not_while_flowing(task_id)?;
            }
            // Asked for now, it no longer waits.
            self.update_is_asked_now(task_id);
            self.needs_its_copies(&task, by)?;
            crate::test_hooks::wait(test_hook!("WORKROOM_TEST_UPDATE_HOLD"));
            let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
            let (branch, base) = (task["branch"].as_str().unwrap_or(""), project.base_branch());
            let wt = Path::new(task["worktree"].as_str().unwrap_or(""));
            parts = self.update_parts(task_id, by)?;
            if worktree::merge_head(wt).is_some() {
                // The last update waits for its author: it is asked again, on what is left.
                open = self
                    .open_versions(&task, &project)
                    .map_err(|e| no(500, e))?;
                let all = worktree::unmerged(wt).map_err(|e| no(500, e))?;
                if all.is_empty() {
                    // Settled whole, and Workroom stopped before it was committed.
                    self.end_update(task_id, wt)?;
                    if !parts.clashes.is_empty() {
                        break 'merged (Vec::new(), parts.told());
                    }
                    self.name_parts(task_id, wt)?;
                    self.check_after_turn(task_id);
                    return self.task_view(task_id);
                }
                let mut left = without(all, &open);
                if left.is_empty() && !open.iter().any(for_the_agent) {
                    self.ask_which_version(task_id, 0, &open);
                    // No turn and no new state of the task tells the lists that a choice waits now.
                    self.at_rest_now(task_id);
                    return self.task_view(task_id);
                }
                left.extend(open.iter().map(|t| t.file.clone()));
                who = if self.joins_online(&project, wt) {
                    self.who_changed_words(&task, &project, &left)
                } else {
                    format!("Not combined yet: {}", left.join(", "))
                };
                let how = (true, look);
                let text = self.words_to_combine(&task, &project, &left, &open, how, &parts)?;
                (left, text)
            } else {
                // Anything Workroom brought back and could not commit goes onto the branch first.
                self.save_rest(task_id, wt, "work not yet committed, before an update")
                    .map_err(|e| no(409, e))?;
                // What others added to its pull request comes first: the person looks at both together.
                let added = self.pull_added_in(&task, &project)?;
                // With base.check_remote = "update", the base is brought up to date with its remote branch first.
                let first = self.base_up_at_update(task_id, task_id, &project)?;
                // A plain folder: the person's newest files are what the task is brought up to.
                self.save_kept(&project, &format!("task {task_id} was brought up to date"))?;
                let base_tip =
                    worktree::head_of(Path::new(project.folder()), base).map_err(|e| no(409, e))?;
                let message = format!("Merge {base} into {branch} (Workroom)");
                // Files a command of the person's writes, which both sides changed: written again from the two
                // together, with no turn of the agent's where nothing else clashes (`made.rs`).
                let (_one_at_a_time, made) = self.made_at_update(
                    one_at_a_time,
                    &task,
                    &project,
                    &base_tip,
                    by,
                    &message,
                    ran,
                )?;
                if matches!(made, made::AtUpdate::TurnRuns) {
                    return self.update_when_turn_ends(task_id, &task, by);
                }
                // The base may have moved while the command ran.
                let mut base_tip =
                    worktree::head_of(Path::new(project.folder()), base).map_err(|e| no(409, e))?;
                // The look online and the command may have taken long.
                if called_off() && !matches!(made, made::AtUpdate::Wrote(..)) {
                    return self.task_view(task_id);
                }
                let mut wrote = None;
                let outcome = match &made {
                    made::AtUpdate::Wrote(sha, tip, note) => {
                        base_tip = tip.clone();
                        wrote = Some(note.clone());
                        worktree::Updated::Merged(sha.clone())
                    }
                    _ => worktree::merge_base_in(
                        wt,
                        task["base_sha"].as_str().unwrap_or(""),
                        base,
                        &message,
                    )
                    .map_err(|e| no(409, e))?,
                };
                // Files an earlier update left to be written, which the command does not write: the agent sees to it.
                let due = made::Due::of(&self.row("tasks", task_id)?);
                let unmade = match &made {
                    made::AtUpdate::Failed(why) if !due.files.is_empty() => {
                        Some(self.unmade_told(&due.files, &project, why))
                    }
                    _ => None,
                };
                match first {
                    Some(Value::Null) => {}
                    Some(note) => {
                        self.emit(task_id, 0, "note", note);
                    }
                    // Off the update's path, whatever it brought: a note follows when the base is behind its remote.
                    None => self.look_at_base_remote(
                        task_id,
                        0,
                        if matches!(outcome, worktree::Updated::UpToDate) {
                            base_remote::Look::UpdateUpToDate
                        } else {
                            base_remote::Look::Update
                        },
                    ),
                }
                match outcome {
                    worktree::Updated::UpToDate if unmade.is_some() => {
                        ask_instead = unmade;
                        (due.files, String::new())
                    }
                    worktree::Updated::UpToDate if added => {
                        // What others built on may have been newer than what the task started from.
                        self.db(|c| {
                            db::exec(
                                c,
                                "UPDATE tasks SET base_sha = ?1 WHERE id = ?2",
                                params![base_tip, task_id],
                            )
                        })?;
                        if !parts.clashes.is_empty() {
                            break 'merged (Vec::new(), parts.told());
                        }
                        self.name_parts(task_id, wt)?;
                        self.check_after_turn(task_id);
                        return self.task_view(task_id);
                    }
                    worktree::Updated::UpToDate => {
                        self.emit(task_id, 0, "note", json!({"text": if kept::is_kept(&project) {
                            "This task already has your folder's newest files.".to_string()
                        } else {
                            format!("The task's branch already has everything from this project's {base}.")
                        }}));
                        if !parts.clashes.is_empty() {
                            break 'merged (Vec::new(), parts.told());
                        }
                        if parts.moved {
                            self.name_parts(task_id, wt)?;
                            self.set_task(task_id, TaskState::Idle, "updated");
                            self.check_after_turn(task_id);
                        }
                        return self.task_view(task_id);
                    }
                    worktree::Updated::Merged(sha) => {
                        self.db(|c| {
                            db::exec(
                                c,
                                "UPDATE tasks SET base_sha = ?1, head_sha = ?2 WHERE id = ?3",
                                params![base_tip, sha, task_id],
                            )
                        })?;
                        // The work copies in the sandboxes are of the files before the update.
                        self.drop_task_lives(task_id);
                        self.happened(
                            by,
                            "task.update",
                            &subject(task_id),
                            json!({"base": base, "base_sha": base_tip, "merge_commit": sha, "conflicts": []}),
                        );
                        self.emit(task_id, 0, "note", wrote.unwrap_or_else(|| json!({"text": if kept::is_kept(&project) {
                            "Your folder's newest files are in this task's copy now, with the task's own changes. The agent's next turn starts from them.".to_string()
                        } else {
                            format!("Merged {base} into the task's branch: {}. The agent's next turn starts from the updated files.", &sha[..sha.len().min(10)])
                        }})));
                        self.set_task(task_id, TaskState::Idle, &format!("updated from {base}"));
                        if unmade.is_some() {
                            ask_instead = unmade;
                            break 'merged (due.files, String::new());
                        }
                        if !parts.clashes.is_empty() {
                            break 'merged (Vec::new(), parts.told());
                        }
                        self.name_parts(task_id, wt)?;
                        // What the merge made is new: the last check was of the work before it.
                        self.check_after_turn(task_id);
                        return self.task_view(task_id);
                    }
                    worktree::Updated::Conflicts(files) => {
                        self.drop_task_lives(task_id);
                        // The agent is asked only about the files that need a mind, unless the command does not work.
                        let files = if matches!(made, made::AtUpdate::Others) {
                            self.made_after_the_rest(&task, &project, files)
                        } else {
                            self.keep_due(task_id, &made::Due::default());
                            files
                        };
                        // Workroom's own quick check reads this folder. One that a step waits for stays.
                        let of_a_step = self.quick_for_a_step(task_id).is_some();
                        if let (false, Some((_, why))) = (of_a_step, self.two_open(&task, true)) {
                            self.drop_quick_because(task_id, &format!("it {why}"));
                        }
                        self.happened(
                            by,
                            "task.update",
                            &subject(task_id),
                            json!({"base": base, "base_sha": base_tip, "conflicts": files}),
                        );
                        open = self
                            .open_versions(&task, &project)
                            .map_err(|e| no(500, e))?;
                        who = self.who_changed_words(&task, &project, &files);
                        let texts = without(files.clone(), &open);
                        // One side removed each of them, and its text is nowhere else: there is nothing to combine, so
                        // the person is asked at once.
                        if texts.is_empty() && !open.iter().any(for_the_agent) {
                            self.ask_which_version(task_id, 0, &open);
                            self.set_task(
                                task_id,
                                TaskState::Idle,
                                "two versions wait for your choice",
                            );
                            return self.task_view(task_id);
                        }
                        let how = (false, look);
                        let text =
                            self.words_to_combine(&task, &project, &files, &open, how, &parts)?;
                        (files, text)
                    }
                }
            }
        };
        if called_off() {
            self.tell(
                task_id,
                0,
                &format!("{who}. Its agent was not asked to combine the two: press Update when you want that."),
            );
            return self.task_view(task_id);
        }
        // The two versions are combined already, and only the command that writes the made files did not work.
        let only_unmade = ask_instead.is_some();
        let text = ask_instead.map_or(text, |ask| combining::with_more(ask, &parts.told()));
        // Who that is, where the task goes through several agents (`writer.rs`).
        let agent = self
            .who_combines(&self.row("tasks", task_id)?, None)
            .map_or_else(|| "The agent".to_string(), |c| c.name);
        // An Update they pressed, or work of theirs that goes in with Finish: not what an agent or a workflow asked for.
        let for_person = by == "person" || by == finish_combine::FOR_THE_LINE;
        let started = self.ask_writer(task_id, &text, writer::Ask::Combine, for_person);
        let whose: Vec<String> = parts.clashes.iter().map(|c| c.who.clone()).collect();
        let who = match (files.is_empty(), whose.is_empty()) {
            (_, true) => who,
            (true, _) => whose.join(". "),
            _ => format!("{who}. {}", whose.join(". ")),
        };
        let mut files = files;
        files.extend(parts.files());
        // Said once it is known whether the agent has begun.
        let doing = versions::doing(&files, &open);
        let (why, does, to_do) = if only_unmade {
            let it = files.join(", ");
            (
                String::new(),
                format!("sees to {it}"),
                format!("see to {it}"),
            )
        } else {
            (
                format!("{who}. {}", doing.found),
                doing.does.to_string(),
                doing.to_do.to_string(),
            )
        };
        let then = match &started {
            Ok(turn_line::IN_LINE) => Some(format!(
                "{agent} waits in line, and {does} when its turn comes."
            )),
            Ok(restart::HELD) => Some(format!("{agent} {does} once Workroom has restarted.")),
            // The note on the command said already that the agent is asked.
            Ok(_) if only_unmade => None,
            Ok(_) => Some(format!("{agent} is {}.", doing.now)),
            Err(e) => Some(format!("{agent} could not start to {to_do}: {}.", e.text)),
        };
        if let Some(then) = then {
            self.emit(
                task_id,
                0,
                "note",
                // `begun`: the agent has the versions now, so a question about them that stood before is over.
                json!({"text": format!("{why}{then}"), "combine": files, "begun": matches!(started, Ok(turn) if turn > 0)}),
            );
        }
        started?;
        self.task_view(task_id)
    }

    /// Take a finished or discarded task up again, for a message the person sends it. A finished task's branch starts
    /// again from the tip of the base branch, which holds its earlier work, so what comes now is a new change on top
    /// of it; a discarded task gets its worktree back, on its branch, with the work it had. The agent's conversation
    /// goes on where it ended. An item of a workflow of the person's own that stands in a final step goes back to the
    /// step where its work is done (`reopen_in_workflow`), so the steps after that one run on the new change.
    /// `message` is what the person wrote: a merged task's later commits are named after it, as the new work it is.
    /// Gives what the agent is told about it, or nothing when the task was not closed.
    pub(super) fn reopen(self: &Arc<Self>, task_id: i64, message: &str) -> R<Option<String>> {
        let _one_at_a_time = self.starting.of(task_id);
        let task = self.row("tasks", task_id)?;
        let state = task["state"].as_str().unwrap_or("").to_string();
        if !TaskState::parse(&state).is_some_and(TaskState::closed) {
            return Ok(None);
        }
        let branch = task["branch"].as_str().unwrap_or("").to_string();
        let turns = self.db(|c| {
            db::one(
                c,
                "SELECT COUNT(*) AS n FROM turns WHERE session_id IN (SELECT id FROM sessions WHERE task_id = ?1 AND role = 'author')",
                params![task_id],
            )
        })?;
        if branch.is_empty() || turns.is_none_or(|t| t["n"].as_i64().unwrap_or(0) == 0) {
            return Err(no(
                409,
                "this task was discarded before it started; make a new task for the work",
            ));
        }
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        let repo = PathBuf::from(project.folder());
        let base = project.base_branch().to_string();
        // A plain folder: a reopened task starts again from the person's newest files.
        self.save_kept(&project, &format!("task {task_id} was reopened"))?;
        let wt = PathBuf::from(task["worktree"].as_str().unwrap_or(""));
        if wt.as_os_str().is_empty() {
            return Err(no(409, "this task has no worktree to go back to"));
        }
        // A folder that is there but no working worktree (its `.git` is gone or points nowhere) makes way for a new one.
        self.make_way(&task)?;
        // Sandboxes made before this hold the files as they were.
        self.drop_task_lives(task_id);
        self.parts_back(task_id)?;
        let brought_back = !wt.is_dir();
        if brought_back {
            worktree::worktree_readd(&repo, &wt, &branch, &base).map_err(|e| {
                no(
                    409,
                    format!("the task's worktree could not be made again: {e}"),
                )
            })?;
        }
        let short = |s: &str| s[..s.len().min(10)].to_string();
        // One ended with nothing to bring in starts again from the newest base too: it had no work of its own.
        let was_merged = state == TaskState::Merged;
        let (note, preface, base_sha, conflicts) = if was_merged || state == TaskState::Done {
            let base_tip = worktree::head_of(&repo, &base).map_err(|e| no(409, e))?;
            let outcome = worktree::restart_from_base(
                &wt,
                &base,
                &format!("Merge {base} into {branch} (Workroom)"),
            )
            .map_err(|e| no(409, format!("the task could not be reopened: {e}")))?;
            let conflicts = match outcome {
                worktree::Updated::Conflicts(files) => files,
                _ => Vec::new(),
            };
            let mut preface = if was_merged {
                format!(
                    "Your earlier work in this task was merged into {base}. The task's branch now starts again from {base} \
                     at {}, which holds that work and anything else merged since: what you change now is a new change on top \
                     of it.",
                    short(&base_tip)
                )
            } else {
                format!(
                    "This task was closed, for it had changed no file, and is now taken up again. Its branch starts from \
                     {base} at {}, which holds what was merged since: files you read before may have changed.",
                    short(&base_tip)
                )
            };
            let open = self
                .open_versions(&task, &project)
                .map_err(|e| no(500, e))?;
            let texts = without(conflicts.clone(), &open);
            if !texts.is_empty() {
                preface.push_str(&format!(
                    " Bringing {base} in left conflicts in: {}. Resolve them first (keep what both sides meant, remove every \
                     marker line; do not commit, Workroom does).",
                    texts.join(", ")
                ));
            }
            if !open.is_empty() {
                self.put_versions(&task, &open, false)
                    .map_err(|e| no(500, e))?;
                preface.push_str("\n\n");
                preface.push_str(&Self::told_of_versions(&wt, &open, false));
            }
            (
                format!(
                    "Reopened. The branch starts again from {base} at {}{}; what the agent does now is a new change.",
                    short(&base_tip),
                    if was_merged { ", which has the earlier work" } else { "" }
                ),
                preface,
                base_tip,
                conflicts,
            )
        } else {
            let base_sha = task["base_sha"].as_str().unwrap_or("").to_string();
            let (person, agent) = self.lies_beside(task_id)?.unwrap_or_else(|| {
                let with = ", with the work it had";
                match self.lies_aside(task_id, None) {
                    // Not all of it was saved on the branch.
                    Some(at) => (
                        format!("{with} saved there. Its folder from before is at {at}."),
                        format!("{with} saved there; files that were not saved are not in it."),
                    ),
                    None => (
                        format!("{with} when the task was discarded."),
                        format!("{with} then."),
                    ),
                }
            });
            (
                format!("Reopened. The worktree is back on {branch}{person}"),
                format!("This task was discarded and is now taken up again: its working folder is back on its branch{agent}"),
                base_sha,
                Vec::new(),
            )
        };
        let head = worktree::head(&wt).map_err(|e| no(500, e))?;
        self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET base_sha = ?1, head_sha = ?2 WHERE id = ?3",
                params![base_sha, head, task_id],
            )
        })?;
        let mut detail = json!({"was": state, "branch": branch, "base": base, "base_sha": base_sha, "head": head,
            "worktree_made_again": brought_back, "conflicts": conflicts});
        // An item that stays in its step has no move to say that a round begins with this message: the reopening does.
        if self.reopens_in_place(&task) {
            detail["fresh_round"] = json!(true);
        }
        self.happened("person", "task.reopen", &subject(task_id), detail);
        self.emit(task_id, 0, "note", json!({"text": note, "reopened": true}));
        if was_merged {
            let turn = self.db(|c| {
                db::one(
                    c,
                    "SELECT COALESCE(MAX(t.id), 0) AS id FROM turns t JOIN sessions s ON s.id = t.session_id WHERE s.task_id = ?1",
                    params![task_id],
                )
            });
            let turn = turn.ok().flatten().map_or(Value::Null, |t| t["id"].clone());
            // What comes now is new work on top of what was merged: its commits say what it is, not the old title.
            self.flow_keep(
                task_id,
                "reopened",
                &json!({"message": subject_line(
                    message.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or(""),
                    200,
                ), "ts": now(), "turn": turn, "base": base_sha}),
            );
        }
        let mut preface = preface;
        // The worktree is made again and the reopen is in the record by now: a move in the workflow that cannot be
        // made does not undo that, nor leave the item closed with its worktree back, to be reopened again and again.
        // It stays in its step and says why.
        match self.reopen_in_workflow(task_id) {
            Ok(Some(step)) => preface.push_str(&format!(
                " The item is back in the step \"{step}\" of its workflow, and goes on from there as the workflow says."
            )),
            Ok(None) => {}
            Err(e) => {
                self.emit(
                    task_id,
                    0,
                    "note",
                    json!({"text": format!("It stays in its step: its workflow could not move it back ({}).", e.text)}),
                );
            }
        }
        self.set_task(task_id, TaskState::Idle, "reopened");
        Ok(Some(preface))
    }

    /// Give a task up: its sandboxes and its worktree go, its branch stays in the project. For a task that
    /// cannot be started, or whose work is not wanted. The person pressed it: again after a refusal, it sets aside what
    /// can't be saved (`discard_keeps.rs`).
    pub fn discard(&self, task_id: i64) -> R<Value> {
        self.discard_pressed(task_id, Some(Instant::now()))
    }

    /// The same by Workroom itself: nobody reads the refusal, so work that can't be saved holds it back each time.
    pub(super) fn discard_unasked(&self, task_id: i64) -> R<Value> {
        self.discard_pressed(task_id, None)
    }

    /// `pressed`: when the person asked for it.
    pub(super) fn discard_pressed(&self, task_id: i64, pressed: Option<Instant>) -> R<Value> {
        let done = self.discard_alone(task_id, pressed)?;
        self.drop_sides(task_id);
        self.drop_parts(task_id);
        Ok(done)
    }

    /// Commit what is in a task's copy and is not committed yet, an edit made there by hand say, as a turn's end would.
    pub(super) fn save_rest(
        &self,
        task_id: i64,
        wt: &Path,
        what: &str,
    ) -> Result<Option<String>, String> {
        self.commit_rest(task_id, 0, wt, what)
    }

    /// Remove a task's worktree from its project, once what was not committed yet is saved ([`Engine::save_copies`]).
    /// Whether there was one.
    pub(super) fn take_worktree(&self, task: &Value) -> R<bool> {
        let wt = Path::new(task["worktree"].as_str().unwrap_or(""));
        if wt.as_os_str().is_empty() || !wt.exists() {
            return Ok(false);
        }
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        self.remove_worktree(Path::new(project.folder()), wt)
            .map_err(|e| no(409, format!("the worktree could not be removed: {e}")))?;
        Ok(true)
    }

    fn discard_alone(&self, task_id: i64, pressed: Option<Instant>) -> R<Value> {
        let _one_at_a_time = self.starting.of(task_id);
        let task = self.row("tasks", task_id)?;
        // The worktree in a side question's row is its task's: it never goes with the question (`aside_gone.rs`).
        // Nor does a part of a task go without it.
        if self.is_side(task_id) || self.is_part(task_id) {
            return Err(not_found("task", task_id));
        }
        match TaskState::of(&task) {
            Some(TaskState::Merged) => {
                return Err(no(
                    409,
                    "this task is merged; it stays as the account of that merge",
                ))
            }
            Some(TaskState::Done) => return Err(no(
                409,
                "this task is closed already: it changed nothing, so there is nothing to discard",
            )),
            Some(TaskState::Discarded) => return Err(no(409, "this task is discarded already")),
            _ => {}
        }
        if self.running_session(task_id)?.is_some() {
            return Err(no(409, "a turn is running in this task; stop it first"));
        }
        self.not_while_flowing(task_id)?;
        self.finish_not_owed(task_id)?;
        for part in self.parts_of(task_id)? {
            self.finish_not_owed(part["id"].as_i64().unwrap_or(0))?;
        }
        // What no second press gets past is said before what one does.
        self.pull_may_go(task_id)?;
        // Before all that lets go of something: where it can't be, nothing is.
        let beside = self.save_copies(&task, pressed)?;
        self.pull_let_go(task_id)?;
        // One set aside by a Discard that did not get further (Workroom was stopped) is not said to be removed.
        let there = Path::new(task["worktree"].as_str().unwrap_or("")).is_dir();
        let before = self.lies_aside(task_id, None).filter(|_| !there);
        let mut aside = before.map(PathBuf::from);
        for (copy, not_saved) in &beside.aside {
            let at = self.set_copy_aside(copy, not_saved.as_deref());
            let at = at.map_err(|e| no(409, format!("The task was not discarded. {e}")))?;
            aside = aside.or(at.filter(|_| copy["id"] == task_id));
        }
        self.stop_runs(task_id);
        self.drop_task_lives(task_id);
        let (branch, worktree) = (
            task["branch"].as_str().unwrap_or(""),
            task["worktree"].as_str().unwrap_or(""),
        );
        let removed = self.take_worktree(&task)?;
        self.drop_task_copies(task_id);
        self.clear_versions(task_id);
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        let folder = project.folder();
        let known = removed || copy_unread::can_read(Path::new(folder));
        // Null where nobody can say.
        let branch_kept = known.then_some(!branch.is_empty());
        let mut detail = json!({"branch": branch, "worktree": worktree, "worktree_removed": removed, "branch_kept": branch_kept});
        if !beside.saved.is_empty() {
            detail["saved_beside"] = json!(beside.saved);
        }
        self.happened("person", "task.discard", &subject(task_id), detail);
        let text = if branch.is_empty() {
            "Task discarded.".to_string()
        } else if !known {
            let at = aside.map_or(String::new(), |at| {
                format!(" The task's folder was set aside, at {}.", at.display())
            });
            format!("Task discarded.{at} The project's folder {folder} could not be read, so nothing was done there.")
        } else if aside.is_some() {
            format!("Task discarded. What was saved of its work before stays in the project, on the branch {branch} (git branch -D {branch} removes it).")
        } else {
            format!("Task discarded. Its worktree is removed; the branch {branch} stays in the project (git branch -D {branch} removes it).")
        };
        let left = self.and_not_brought_back(task_id);
        let mut note = beside.note(text + &left);
        if !left.is_empty() {
            note["warn"] = json!(true);
        }
        self.emit(task_id, 0, "note", note);
        self.set_task(task_id, TaskState::Discarded, "discarded");
        lock(&self.not_saved).remove(&task_id);
        Ok(json!({"ok": true}))
    }

    /// End a session's sandbox in this process. With `empty` its work copy is removed too (it is of no more use,
    /// or stale); the agent's own conversation files are in another folder and stay.
    pub(super) fn drop_live(&self, sid: i64, empty: bool) {
        let live = lock(&self.live).remove(&sid);
        if let Some(live) = live {
            // A program kept ready for its next turn ends with its sandbox.
            warm::end_kept(&live);
            lock(&live.fence).stop();
        }
        if empty {
            let dir = self.home.join("sessions").join(format!("s{sid}"));
            if let Ok(top) = fence::sys::open_dir_readable(&dir) {
                let _ = fence::remove::empty_dir(&top);
            }
        }
        // The session's read-only view of the repository is made again before its next turn (`git_view_to`), so with
        // its sandbox gone it is of no use, and kept it was one folder more for every session there ever was.
        for view in [format!("s{sid}"), git_view::of_parts(sid)] {
            let _ = std::fs::remove_dir_all(self.home.join("git-views").join(view));
        }
    }

    /// End the sandboxes of every session of a task. A work copy whose last way out failed is kept.
    pub(super) fn drop_task_lives(&self, task_id: i64) {
        let sessions = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT id, work_pending FROM sessions WHERE task_id = ?1",
                    params![task_id],
                )
            })
            .unwrap_or_default();
        for s in sessions {
            self.drop_live(s["id"].as_i64().unwrap_or(0), s["work_pending"] == "");
        }
    }
}

/// A worktree just made, not yet written down.
pub(super) struct NewWorktree {
    pub branch: String,
    /// Where it is.
    pub shown: String,
    /// The commit its change is counted from.
    pub base_sha: String,
    /// The commit it starts at: the same, but for a task begun from an earlier message of another (`begun_from.rs`).
    pub head: String,
    /// What bringing the base up to date first came to (`base_up_first`).
    pub first: Option<Value>,
}

/// Writes down a task's new worktree: its branch, its place, the commit its change is counted from, the one it starts at,
/// and the task.
pub(super) const WORKTREE_MADE: &str =
    "UPDATE tasks SET branch = ?1, worktree = ?2, base_sha = ?3, head_sha = ?4 WHERE id = ?5";

/// The message of the commit that a finished task is in its project. `versions::finished_task` reads the task's number back
/// from its first line, so a title of several is one here.
pub(super) fn finish_message(task: &Value) -> String {
    let title = task["title"].as_str().unwrap_or("").split_whitespace();
    format!(
        "Merge task T{}: {} (Workroom)",
        task["id"],
        title.collect::<Vec<_>>().join(" ")
    )
}

/// The files of a clash, to follow a sentence; nothing when they are not known.
fn in_files(files: &[String]) -> String {
    if files.is_empty() {
        String::new()
    } else {
        format!(": {}", files.join(", "))
    }
}

/// `files` but those of `open`.
pub(super) fn without(mut files: Vec<String>, open: &[versions::TwoVersions]) -> Vec<String> {
    files.retain(|f| !open.iter().any(|t| t.file == *f));
    files
}

/// Finish refused because the base has newer work on the same files: the two have to be combined in the task first,
/// which its agent does at an Update. The answer's `api.combine` says so to the page, which asks the person there and
/// then, with one button, instead of naming another button to look for. `who`: who changed them, for `api.who`.
pub(super) fn combine_first(base: &str, files: &[String], under_way: bool, who: &str) -> Refusal {
    Refusal {
        status: 409,
        text: if under_way {
            format!(
                "Not finished, and nothing changed: this task and newer work in {base} are not fully combined yet{}. \
                 Update from {base} asks the agent to go on with it; then finish again.",
                in_files(files)
            )
        } else {
            format!(
                "Not finished, and nothing changed: {base} has newer work on the same {}{}. Update from {base} lets \
                 the agent combine the two; then finish again.",
                if files.len() == 1 { "file" } else { "files" },
                in_files(files)
            )
        },
        api: Some(
            json!({"combine": {"base": base, "files": files, "under_way": under_way}, "who": who}),
        ),
    }
}

/// For a merge into the project Workroom itself was built from (the program running now lies in its folder, as
/// `target/release/workroom` does): the merge changes the source, not the program that runs, and the page is part of
/// that program. Workroom does not build it for the person: a build runs the merged code on this machine, and how
/// it is built (release or debug, which features, installed where) is theirs. None for any other project.
pub(super) fn own_source_words(exe: &Path, project: &Path) -> Option<String> {
    let (exe, project) = (exe.canonicalize().ok()?, project.canonicalize().ok()?);
    if project.as_os_str().is_empty() || !exe.starts_with(&project) {
        return None;
    }
    Some(format!(
        " This project is Workroom's own source, and the Workroom running now was built from it ({}): the merge does \
         not change it. Build it again in the project folder the way you built it (cargo build --release, say), then \
         press Restart Workroom in Settings to run the new one; until then the page and the program are the old ones.",
        exe.strip_prefix(&project).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_merge_into_workroom_s_own_source_says_the_running_program_is_not_changed() {
        let dir = std::env::temp_dir().join(format!("workroom-own-source-{}", std::process::id()));
        let exe = dir.join("target/release/workroom");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, "").unwrap();
        let other = dir.join("elsewhere");
        std::fs::create_dir_all(&other).unwrap();
        let said = own_source_words(&exe, &dir).expect("the program lies in the project");
        assert!(
            said.contains("Workroom's own source")
                && said.contains("(target/release/workroom)")
                && said.contains("Restart Workroom"),
            "{said}"
        );
        assert_eq!(own_source_words(&exe, &other), None);
        assert_eq!(own_source_words(&exe, &dir.join("gone")), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
