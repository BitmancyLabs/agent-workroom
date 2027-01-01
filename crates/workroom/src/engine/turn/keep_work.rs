//! The work of a turn that ended: brought out of the sandbox, checked for sign-in tokens and conflict markers, and
//! committed on the task's branch.

use super::keep_parts::KeptParts;
use super::*;
use crate::engine::big_copy::UNTIL_A_NEW_ONE;
use crate::engine::not_kept::{what_helps, LEFT_OUT};

/// What became of the work of a turn.
#[derive(Default)]
pub(super) struct KeptWork {
    /// The commit made of it, empty when there was nothing to commit or it could not be.
    pub commit: String,
    /// Whether what the turn changed is in the worktree, committed or not (two versions still to combine, say).
    pub wrote: bool,
    /// What went wrong with the work itself. It fails the turn: "finished" is never said over work that did not come
    /// back or was not committed.
    pub problem: Option<String>,
    /// What the agent is told in a turn of its own: the command that writes the project's made files did not work on
    /// what it combined (`made.rs`).
    pub follow_up: Option<String>,
}

/// Whether the worktree holds work that is not committed. One that can't be read is taken to.
pub(in crate::engine) fn holds_work(worktree: &Path) -> bool {
    worktree::uncommitted_work(worktree).map_or(true, |n| n > 0)
}

/// What came out of the sandbox at a turn's end.
#[derive(Default)]
struct Taken {
    /// The files written in the worktree.
    brought: Vec<String>,
    /// The files removed there because the agent removed them. Empty where Workroom had to clear old builds out of the
    /// copy first: what is gone from it is then not surely the agent's doing.
    removed: Vec<String>,
    /// How many files the take-back left out.
    left_out: usize,
    /// What to say where the work could not be brought out.
    problem: Option<String>,
    /// Why it could not.
    outside: Option<String>,
}

/// Whether the turn may conclude a combining that is under way, in the task's own copy or another project's; if not, why.
/// The one place that says it: its agent was told of the two versions (`combining.rs`), and it ended well. What its files
/// look like says nothing: an agent that was not told may write one whole, without the marks and without the other side.
/// What such a turn settles then is [`stays_open`]'s to say.
pub(super) fn may_conclude(ctx: &TurnCtx, ended_well: bool) -> Result<(), &'static str> {
    if ctx.extra.told_combine == Told::Nothing {
        Err("the agent was not asked to combine them")
    } else if !ended_well {
        Err("the turn did not end")
    } else {
        Ok(())
    }
}

/// That these files are still open, without its last full stop.
pub(super) fn not_combined(files: &[String]) -> String {
    format!(
        "the two versions of these files are not combined yet: {}. Press Finish or Update to go on with it",
        files.join(", ")
    )
}

/// What went wrong with the task's own work, and then what did in the other projects' (`keep_parts.rs`). The files put
/// back for a token are told as one list, which the agent's next turn reads (`tokens_note_of`).
fn with_parts(own: Option<String>, parts: KeptParts) -> Option<String> {
    let mut all: Vec<String> = own.into_iter().collect();
    if !parts.tokens.is_empty() {
        let files = parts.tokens.join(", ");
        match all.iter_mut().find(|p| p.starts_with(TOKENS_NOT_KEPT)) {
            Some(own) => own.push_str(&format!(", {files}")),
            None => all.push(format!("{TOKENS_NOT_KEPT}: {files}")),
        }
    }
    all.extend(parts.problems);
    (!all.is_empty()).then(|| all.join("; "))
}

impl Engine {
    /// Bring the turn's work out of the sandbox and commit it. `ended_well`: the agent said it was done. Only then does
    /// a file it wrote count as made of two versions (`versions.rs`).
    pub(super) fn keep_work(&self, live: &Arc<Live>, ctx: &TurnCtx, ended_well: bool) -> KeptWork {
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        // The program has ended and its work is still to be brought back: a test holds the turn here.
        crate::test_hooks::wait(test_hook!("WORKROOM_TEST_KEEP_HOLD"));
        if ended_well {
            self.files_told(ctx);
        }
        if ctx.access.keeps_nothing() {
            // A turn that only reads leaves nothing to bring back: its work copy was read-only where the agent
            // saw it. One that tries things leaves all it wrote in its copy, which was for that alone. Nothing is
            // copied out and nothing is committed, so nothing the program did, by whatever way, reaches the task's
            // worktree or its branch. The sandbox and its copy end with the turn.
            self.note(
                task_id,
                "workroom",
                if ctx.access.tries() {
                    "work.tried"
                } else {
                    "work.read_only"
                },
                json!({"session": sid, "turn": ctx.turn_id, "head": worktree::head(&ctx.worktree).unwrap_or_default()}),
            );
            if ctx.access.tries() {
                self.keep_tried_in(task_id, sid);
            }
            self.drop_live(sid, true);
            return KeptWork::default();
        }
        let Taken {
            brought,
            removed,
            left_out,
            mut problem,
            outside,
        } = self.take_back(live, ctx);
        let mut parts = self.keep_parts(live, ctx, ended_well);
        // All of it at once: what came out of one copy says nothing of the others.
        let mut outside: Vec<String> = outside.into_iter().chain(parts.pending.drain(..)).collect();
        self.work_is_outside(sid, &outside);
        let left_out = left_out + parts.left_out;
        let mut commit = String::new();
        // Whether a file was put back for holding a token (below).
        let mut tokens_put_back = !parts.tokens.is_empty();
        // A file that holds something shaped like a sign-in token is not kept and not committed.
        let mut unchecked = None;
        match self.drop_tokens(task_id, sid, &Tree::own(&ctx.worktree), &brought) {
            Ok(None) => {}
            Ok(Some(text)) => {
                problem = Some(text);
                tokens_put_back = true;
            }
            Err(e) => unchecked = Some(e),
        }
        // A merge of the base branch that is in progress here (an update with conflicts) is concluded by this
        // commit, unless a file still has a line of the marks in it, or has no marks and is not settled; or this turn
        // may not conclude it: then every file git still lists stays open.
        let merging = worktree::merge_head(&ctx.worktree);
        let concludes = may_conclude(ctx, ended_well && problem.is_none());
        let told = ctx.extra.told_combine;
        // A message may be about something else, and leave them as they are.
        let may_leave = told == Told::Message && concludes.is_ok();
        let mut files = worktree::still_marked(&ctx.worktree).unwrap_or_else(|e| {
            unchecked.get_or_insert(e);
            Vec::new()
        });
        // Those with no marks to show it, which a person can choose of once the agent is done with the others.
        let mut left = Vec::new();
        if merging.is_some() && unchecked.is_none() {
            let settled = self.agent_settled(task_id, sid, (concludes, told), &brought, &removed);
            let all = settled.and_then(|open| {
                left = open;
                let touched = [&brought[..], &removed[..]];
                let mut all = stays_open(&ctx.worktree, told, concludes.is_ok(), &touched)?;
                all.extend(left.iter().map(|t| t.file.clone()));
                all.sort();
                all.dedup();
                Ok(all)
            });
            match all {
                Ok(all) => files = all,
                Err(e) => unchecked = Some(e),
            }
        }
        if let Some(why) = unchecked {
            let (said, mut note) = self.not_saved_why(task_id, &why);
            let text = format!("the work is in the worktree and was not committed, because it could not be checked: {said}");
            note["text"] = json!(format!("Not committed: {text}."));
            self.emit(task_id, sid, "note", note);
            self.note(task_id, "workroom", "work.problem", json!({"session": sid, "turn": ctx.turn_id, "what": "check", "why": clip(&why, 1000)}));
            problem.get_or_insert(text);
        } else if !files.is_empty() {
            self.note(task_id, "workroom", "work.problem", json!({"session": sid, "turn": ctx.turn_id, "what": "two versions not combined", "files": files}));
            // The update waits, and what this turn combined does not have to be done again.
            if concludes.is_ok() {
                if let Err(e) = self.take_combined(task_id, sid, &brought, &removed) {
                    self.note(task_id, "workroom", "work.problem", json!({"session": sid, "turn": ctx.turn_id, "what": "keep what was combined", "why": clip(&e, 1000)}));
                }
            }
            // A person is asked once the agent is done with it: for its own text files it goes on first.
            let asked = (files.len() == left.len() && concludes.is_ok())
                .then(|| self.ask_which_version(task_id, sid, &left));
            if may_leave {
                parts.open.splice(0..0, files);
            } else {
                let text = asked.unwrap_or_else(|| {
                    let text = not_combined(&files);
                    self.emit(
                        task_id,
                        sid,
                        "note",
                        json!({"text": format!("Not done yet: {text}."), "error": true}),
                    );
                    text
                });
                problem.get_or_insert(text);
            }
        } else {
            match self.commit_turn(ctx, &brought, merging.as_deref()) {
                Ok(sha) => commit = sha,
                Err(text) => {
                    problem.get_or_insert(text);
                }
            }
        }
        if !parts.open.is_empty() {
            let text = format!(
                "The two versions of these files are not combined yet: {}. What the agent changed in this turn is kept in \
                 the task's copy, and is saved once they are. Press Finish or Update to go on with it.",
                parts.open.join(", ")
            );
            self.tell(task_id, sid, &text);
        }
        // A file put back for holding a token is back in the worktree as it was, but the sandbox's copy still
        // has it as the agent wrote it. The next take-back would then read the agent's fix of it as "changed on
        // the host" and leave it out, every turn after, while the turns went on as if it were there. So this
        // sandbox ends now and the next turn's is made from the worktree, where the agent finds the file as it
        // is; the next prompt says why (`tokens_note`). Anything else the take-back left out is set aside whole.
        if tokens_put_back {
            if left_out > 0 {
                outside.push(format!("{left_out}{LEFT_OUT}"));
                self.work_is_outside(sid, &outside);
            }
            // Work that did not come out, the task's own or another project's, is in the sandbox's folder still.
            self.drop_live(sid, outside.is_empty());
        }
        problem = with_parts(problem, parts);
        // The files a command writes, where the turn combined the others.
        let mut follow_up = None;
        if problem.is_none() {
            (commit, follow_up) = self.made_after_turn(ctx, commit, &live.stop_asked);
        }
        // Only other projects' work moved, or the task's own could not be committed.
        if commit.is_empty() && worktree::merge_head(&ctx.worktree).is_none() {
            match self.name_parts(task_id, &ctx.worktree) {
                Ok(named) => commit = named.unwrap_or_default(),
                Err(e) => {
                    problem.get_or_insert(e.text);
                }
            }
        }
        let came = !(brought.is_empty() && removed.is_empty());
        KeptWork {
            wrote: !commit.is_empty() || came && holds_work(&ctx.worktree),
            commit,
            problem,
            follow_up,
        }
    }

    /// Take the turn's work out of the sandbox into the task's worktree, and say what came and what did not.
    fn take_back(&self, live: &Arc<Live>, ctx: &TurnCtx) -> Taken {
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        let mut fence = lock(&live.fence);
        let gone = wall::drop_placeholders(fence.work_copy(), &ctx.worktree);
        // Builds of this turn may have made more than comes back in one go: the work copy is made smaller then, and the
        // work itself comes back. What git tracks is asked of the task's repository, never of a `.git` in the copy.
        let work = fence.work_copy().to_path_buf();
        let tree = worktree::made_again::Tree {
            worktree: &ctx.worktree,
            copy: Some(&work),
        };
        // What the turns before brought in belongs to the project's own size by now.
        fence.set_limits(self.copy_limits(&ctx.worktree));
        let first = fence.take_back();
        let whole = first.is_ok();
        let task = self.row("tasks", task_id).unwrap_or(Value::Null);
        let taken = self.copy_or_clear(&task, sid, tree, first, || fence.take_back());
        drop(fence);
        self.say_placeholders(task_id, sid, gone);
        match taken {
            Ok(receipt) => {
                let rep = receipt.report();
                let left_out: Vec<Value> = rep
                    .left_out
                    .iter()
                    .map(|(p, why)| json!([p, why]))
                    .collect();
                if rep.changed() || !left_out.is_empty() {
                    self.emit(
                        task_id,
                        sid,
                        "note",
                        json!({"text": format!("Out of the sandbox: {} files written, {} removed, {} left out.",
                            rep.written.len(), rep.removed.len(), left_out.len()),
                            "lines": takeback_lines(&ctx.worktree, &rep.written, &rep.removed, &rep.left_out)}),
                    );
                }
                self.note(
                    task_id,
                    "workroom",
                    "work.takeback",
                    json!({"session": sid, "turn": ctx.turn_id, "written": rep.written.len(), "removed": rep.removed.len(),
                        "kept_host": rep.kept_host.len(), "left_out": left_out, "bytes": rep.bytes}),
                );
                self.say_settings_written(task_id, sid, &rep.written, "this repository");
                Taken {
                    brought: rep.written.clone(),
                    removed: if whole {
                        rep.removed.clone()
                    } else {
                        Vec::new()
                    },
                    left_out: rep.left_out.len(),
                    problem: None,
                    outside: None,
                }
            }
            Err(e) => {
                let (text, said) = if crate::copy_size::too_big(&e.to_string()) {
                    // For someone who may know nothing of sandboxes: what the program said is under Details.
                    let (text, details) = self.not_taken_back(&ctx.worktree, &work, &e.to_string());
                    let said = json!({"text": format!("{text}."), "error": true, "warn": true, "output": details});
                    (text, said)
                } else {
                    let helps = what_helps(&e.to_string(), &Tree::own(&ctx.worktree), &work);
                    let text = format!("the work could not be brought out of the sandbox: {e}. Nothing is deleted: it is still in {}.{helps}{UNTIL_A_NEW_ONE}", work.display());
                    let said = json!({"text": format!("Not brought back: {text}."), "error": true});
                    (text, said)
                };
                self.emit(task_id, sid, "note", said);
                self.note(task_id, "workroom", "work.problem", json!({"session": sid, "turn": ctx.turn_id, "what": "take-back", "why": clip(&e.to_string(), 1000), "work_copy": work.to_string_lossy()}));
                Taken {
                    problem: Some(text),
                    outside: Some(e.to_string()),
                    ..Taken::default()
                }
            }
        }
    }

    /// Say that the agent wrote settings files of its own program into the work, `there`: they can change what that
    /// program does.
    pub(super) fn say_settings_written(
        &self,
        task_id: i64,
        sid: i64,
        written: &[String],
        there: &str,
    ) {
        let kind = self
            .agent_of_task(task_id)
            .map(|a| a.kind)
            .unwrap_or(AgentKind::Claude);
        let settings: Vec<&str> = written
            .iter()
            .filter(|p| kind.project_settings().iter().any(|s| p.starts_with(s)))
            .map(String::as_str)
            .collect();
        if settings.is_empty() {
            return;
        }
        let files = settings.join(", ");
        let text = if kind == AgentKind::Claude {
            format!("The agent wrote Claude settings files into the work ({files}). Workroom's sessions do not load them, but your own claude in {there} would. Look at them in the diff.")
        } else {
            format!("The agent wrote settings files of {} into the work ({files}). The program reads such files from its working folder, so they can change what it does in this task's next turns, and in your own runs of it in {there}. Look at them in the diff.", kind.name())
        };
        self.emit(task_id, sid, "note", json!({"text": text, "error": true}));
    }

    /// Commit the work in the task's worktree. Gives the commit, empty when nothing changed, or what to say when it
    /// could not be made. `merging` is the tip of the base branch whose merge this commit concludes.
    fn commit_turn(
        &self,
        ctx: &TurnCtx,
        brought: &[String],
        merging: Option<&str>,
    ) -> Result<String, String> {
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        let message = self.turn_commit_message(ctx);
        // The other projects' work is committed by now (`keep_parts`), and this commit stands for it too.
        let message = self
            .with_part_lines(task_id, message)
            .map_err(|e| format!("the work could not be committed: {}", e.text))?;
        let concluded = merging.map(|_| self.combined_words(ctx));
        let done = worktree::commit_work(&ctx.worktree, &message, &self.agent_id(task_id));
        if let Ok(c) = &done {
            self.left_out_build_output(
                task_id,
                sid,
                ctx.turn_id,
                &Tree::own(&ctx.worktree),
                &c.left_out,
                brought,
            );
        }
        match done.map(|c| c.commit) {
            Ok(Some(sha)) => {
                self.emit(task_id, sid, "note", json!({"text": if self.is_chat(task_id) { format!("Kept the chat's files: {}.", &sha[..sha.len().min(10)]) } else if self.task_is_kept(task_id) { "Saved this turn's work in the task's copy of your folder.".to_string() } else { format!("Committed on the task's branch: {}.", &sha[..sha.len().min(10)]) }}));
                self.note(
                    task_id,
                    "workroom",
                    "work.commit",
                    json!({"session": sid, "turn": ctx.turn_id, "commit": sha, "concludes_update": merging.is_some()}),
                );
                if let Some(base_tip) = merging {
                    self.save_once(
                        &format!("the base commit of task {task_id} after an update"),
                        |c| {
                            db::exec(
                                c,
                                "UPDATE tasks SET base_sha = ?1 WHERE id = ?2",
                                params![base_tip, task_id],
                            )
                            .map(|_| ())
                        },
                    );
                    self.clear_versions(task_id);
                    self.tell(task_id, sid, &concluded.unwrap_or_default());
                }
                Ok(sha)
            }
            Ok(None) => Ok(String::new()),
            Err(e) => {
                let (said, mut note) = self.not_saved_why(task_id, &e);
                let text =
                    format!("the work is in the worktree but could not be committed: {said}");
                note["text"] = json!(format!("Not committed: {text}."));
                self.emit(task_id, sid, "note", note);
                self.note(task_id, "workroom", "work.problem", json!({"session": sid, "turn": ctx.turn_id, "what": "commit", "why": clip(&e, 1000)}));
                Err(text)
            }
        }
    }

    /// What is said when the turn's commit ends an update: who else changed the text files the agent combined. The other
    /// files each had a line of their own when they were settled.
    fn combined_words(&self, ctx: &TurnCtx) -> String {
        let done = "This task has the project's newest files now.";
        let texts = worktree::unmerged(&ctx.worktree).unwrap_or_default();
        if texts.is_empty() {
            return done.to_string();
        }
        let task = self.row("tasks", ctx.task_id).unwrap_or(Value::Null);
        let project = self
            .row("projects", task["project_id"].as_i64().unwrap_or(0))
            .unwrap_or(Value::Null);
        format!(
            "{}. The agent combined the two versions. {done}",
            self.who_changed_words(&task, &project, &texts)
        )
    }

    /// The message of the turn's commit. It is named after the item, and the step of its workflow the turn ran in:
    /// not after the first line of what the agent was told, which is the same for every item that passes a step.
    pub(super) fn turn_commit_message(&self, ctx: &TurnCtx) -> String {
        let task_id = ctx.task_id;
        let task = self.row("tasks", task_id).unwrap_or(Value::Null);
        let step = Some(&task)
            .filter(|t| Self::on_own_workflow(t))
            .and_then(|t| {
                let parsed = self
                    .version(t["workflow_sha"].as_str().unwrap_or(""))
                    .ok()?;
                let id = t["step"].as_str().unwrap_or("");
                let step = super::task_facts::step_of(&parsed, id)?;
                Some(step["name"].as_str().unwrap_or(id).to_string())
            });
        // A merged item that a message reopened does new work: named after that message.
        let again = self.flow_kept(task_id, "reopened");
        // A key the person sent in it all the same (`api/key_notice.rs`) stays in the conversation, out of the history.
        let message = again["message"].as_str().map(agent::keys::redact);
        commit_message(
            task_id,
            task["title"].as_str().unwrap_or(""),
            message.as_deref(),
            step.as_deref(),
            ctx.turn_no,
        )
    }

    /// Say which build-output folders were left out of a turn's commit: those this turn's work wrote into. A folder
    /// left out before and not written again is not named again.
    pub(super) fn left_out_build_output(
        &self,
        task_id: i64,
        sid: i64,
        turn_id: i64,
        tree: &Tree,
        folders: &[String],
        brought: &[String],
    ) {
        // Not for a file there that the history holds: its change was saved.
        let mut seen = worktree::Seen::default();
        let named: Vec<&String> = folders
            .iter()
            .filter(|f| {
                brought.iter().any(|b| {
                    b.starts_with(&format!("{f}/"))
                        && worktree::build_output_of(tree.wt, b, &mut seen).is_some()
                })
            })
            .collect();
        if named.is_empty() {
            return;
        }
        let list = named
            .iter()
            .map(|f| format!("{}/", tree.named(f)))
            .collect::<Vec<_>>()
            .join(", ");
        self.emit(
            task_id,
            sid,
            "note",
            json!({"text": if self.task_is_kept(task_id) { format!("Not saved with the work, as files a program made: {list}. They stay in the task's copy of your folder.") } else { format!("Not committed, as build output: {list}. The files stay in the task's worktree. Add them to the project's .gitignore to make this the project's own rule.") }}),
        );
        self.note(
            task_id,
            "workroom",
            "work.left_out",
            json!({"session": sid, "turn": turn_id, "build_output": named}),
        );
    }
}

/// The message of the commit Workroom makes of a turn's work: the item's title, then the step of its workflow
/// the turn ran in (an item on the built-in workflow has none to name) and the turn's number in the item's
/// session. The item's number is in the body, so the first line reads as what the work is. An item that was merged
/// and reopened by a message (`again`) does new work on top of what was merged: its first line is that message's,
/// and the body names the item it adds to.
fn commit_message(
    task_id: i64,
    title_in: &str,
    again: Option<&str>,
    step: Option<&str>,
    turn_no: i64,
) -> String {
    let again = again.map(str::trim).filter(|a| !a.is_empty());
    let named = again.unwrap_or(title_in);
    let title = match subject_line(named, 60) {
        t if t.is_empty() => format!("Item T{task_id}"),
        t => t,
    };
    let step = step.map(|s| subject_line(s, 40)).filter(|s| !s.is_empty());
    let at = match &step {
        Some(step) => format!("{step}, turn {turn_no}"),
        None => format!("turn {turn_no}"),
    };
    // A title cut for the first line is in the body whole, so the log keeps what the item is called.
    let whole = title_whole(named);
    let mut full = if whole != title.trim_end_matches('…') && !whole.is_empty() {
        format!("{whole}\n\n")
    } else {
        String::new()
    };
    if again.is_some() {
        let item = title_whole(title_in);
        full.push_str(&format!(
            "More work on {}, after it was merged.\n\n",
            if item.is_empty() {
                format!("item T{task_id}")
            } else {
                format!("\"{item}\"")
            }
        ));
    }
    format!("{title} ({at})\n\n{full}Workroom item T{task_id}, turn {turn_no}.")
}

/// The first line of an item's title, whole.
fn title_whole(title: &str) -> String {
    title.lines().next().unwrap_or("").trim().to_string()
}

/// The lines of a take-back's note, most needed first: each file left out with why, then each file of the work
/// written or removed, then one line for each build-output folder (`worktree::BUILD_OUTPUT`), which is not
/// committed and is said as a count, not file by file. A build writes hundreds of files there in every turn, and
/// listed one by one they hid the file that was left out. At most 40 lines of each kind.
pub(super) fn takeback_lines(
    wt: &Path,
    written: &[String],
    removed: &[String],
    left_out: &[(String, String)],
) -> Vec<String> {
    let mut seen = worktree::Seen::default();
    let mut folders: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut own = Vec::new();
    for (path, wrote) in written
        .iter()
        .map(|p| (p, true))
        .chain(removed.iter().map(|p| (p, false)))
    {
        match worktree::build_output_of(wt, path, &mut seen) {
            Some(folder) => {
                let n = folders.entry(folder).or_default();
                if wrote {
                    n.0 += 1;
                } else {
                    n.1 += 1;
                }
            }
            None => own.push(format!(
                "{} {path}",
                if wrote { "wrote" } else { "removed" }
            )),
        }
    }
    let count = |n: usize, what: &str| (n > 0).then(|| format!("{what} {n}"));
    left_out
        .iter()
        .take(40)
        .map(|(p, why)| format!("left out {p}: {why}"))
        .chain(own.into_iter().take(40))
        .chain(folders.into_iter().take(40).map(|(folder, (w, r))| {
            let did: Vec<String> = [count(w, "wrote"), count(r, "removed")]
                .into_iter()
                .flatten()
                .collect();
            format!(
                "{} files in {folder}/ (build output, not committed)",
                did.join(" and ")
            )
        }))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_went_wrong_in_other_projects_is_said_after_the_tasks_own() {
        let parts = |tokens: &[&str], problems: &[&str]| KeptParts {
            tokens: tokens.iter().map(|t| t.to_string()).collect(),
            problems: problems.iter().map(|p| p.to_string()).collect(),
            ..KeptParts::default()
        };
        assert_eq!(with_parts(None, KeptParts::default()), None);
        let own = || Some("not combined yet".to_string());
        assert_eq!(with_parts(own(), parts(&[], &[])), own());
        assert_eq!(
            with_parts(own(), parts(&["../more/a/k.txt"], &["b did not come"])).unwrap(),
            format!("not combined yet; {TOKENS_NOT_KEPT}: ../more/a/k.txt; b did not come")
        );
        // One list, which is all that the next turn's agent is told of.
        assert_eq!(
            with_parts(
                Some(format!("{TOKENS_NOT_KEPT}: k.txt")),
                parts(&["../more/a/k.txt", "../more/b/k.txt"], &[])
            )
            .unwrap(),
            format!("{TOKENS_NOT_KEPT}: k.txt, ../more/a/k.txt, ../more/b/k.txt")
        );
    }

    #[test]
    fn a_turns_commit_is_named_after_the_item_and_its_step() {
        assert_eq!(
            commit_message(7, "Add a dark mode", None, Some("Building"), 2),
            "Add a dark mode (Building, turn 2)\n\nWorkroom item T7, turn 2."
        );
        // An item on the built-in workflow has no step of the person's to name.
        assert_eq!(
            commit_message(7, "Add a dark mode\nand more", None, None, 1),
            "Add a dark mode (turn 1)\n\nWorkroom item T7, turn 1."
        );
        // A long title is cut, so the first line stays one line of a log; an empty one names the item.
        let long = commit_message(3, &"x".repeat(200), None, Some("Review"), 1);
        assert!(long.lines().next().unwrap().chars().count() < 80, "{long}");
        // It is cut between words, never inside one, and the body has it whole.
        let title = "Write the named-agent docs so a person can make one from the page without reading code";
        let made = commit_message(4, title, None, None, 1);
        let first = made.lines().next().unwrap();
        assert_eq!(
            first,
            "Write the named-agent docs so a person can make one from the… (turn 1)"
        );
        assert!(
            made.contains(&format!("\n\n{title}\n\nWorkroom item T4, turn 1.")),
            "{made}"
        );
        // A title that fits is not said twice.
        assert_eq!(
            commit_message(5, "Short", None, None, 1)
                .matches("Short")
                .count(),
            1
        );
        assert!(commit_message(3, " ", None, None, 1).starts_with("Item T3 (turn 1)"));
    }

    #[test]
    fn a_reopened_items_commit_is_named_after_the_message_that_reopened_it() {
        // Seen in a run: a docstring asked for after the merge was committed as "Fix slugify trailing dash".
        let made = commit_message(
            7,
            "Fix slugify trailing dash",
            Some("Add a docstring to slugify"),
            Some("Building"),
            3,
        );
        assert_eq!(
            made,
            "Add a docstring to slugify (Building, turn 3)\n\nMore work on \"Fix slugify trailing dash\", after it was \
             merged.\n\nWorkroom item T7, turn 3."
        );
        // A long message is cut on the first line and whole in the body; an empty one leaves the title.
        let long = "Also handle the case where the input is nothing but dashes and spaces and say so in the docs";
        let made = commit_message(7, "Fix slugify", Some(long), None, 4);
        assert!(made.lines().next().unwrap().chars().count() < 80, "{made}");
        assert!(
            made.contains(&format!("\n\n{long}\n\nMore work on \"Fix slugify\"")),
            "{made}"
        );
        assert!(commit_message(7, "Fix slugify", Some("  "), None, 4)
            .starts_with("Fix slugify (turn 4)"));
    }

    #[test]
    fn a_take_backs_note_says_what_was_left_out_first_and_build_output_as_a_count() {
        let wt =
            std::env::temp_dir().join(format!("workroom-takeback-lines-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&wt);
        std::fs::create_dir_all(&wt).unwrap();
        let git = |args: &[&str]| {
            let ok = std::process::Command::new("git")
                .args(args)
                .current_dir(&wt)
                .env_remove("GIT_DIR")
                .output()
                .unwrap()
                .status
                .success();
            assert!(ok, "git {args:?}");
        };
        git(&["init", "-q"]);
        std::fs::write(wt.join("Cargo.toml"), "[package]\n").unwrap();
        git(&["add", "-A"]);
        git(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.invalid",
            "commit",
            "-q",
            "-m",
            "first",
        ]);
        let written: Vec<String> = [
            "target/debug/a",
            "src/lib.rs",
            "target/debug/b",
            "node_modules/x/y.js",
        ]
        .map(String::from)
        .to_vec();
        let removed = vec!["target/debug/c".to_string()];
        let left_out = vec![(
            "src/key.rs".to_string(),
            "changed on the host since it was handed in".to_string(),
        )];
        assert_eq!(
            takeback_lines(&wt, &written, &removed, &left_out),
            [
                "left out src/key.rs: changed on the host since it was handed in",
                "wrote src/lib.rs",
                "wrote 1 files in node_modules/ (build output, not committed)",
                "wrote 2 and removed 1 files in target/ (build output, not committed)",
            ]
        );
        std::fs::remove_dir_all(&wt).unwrap();
    }
}
