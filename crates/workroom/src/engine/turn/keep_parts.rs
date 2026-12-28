//! A task that changes other projects too (`task_parts.rs`): in a turn, each of them has a work copy of its own beside
//! the task's, at `../more/NAME`. Here: what they are called, how they are handed in, what the agent is told of them,
//! and how what it wrote there is kept, each on the branch of the task's part in that project.
//!
//! **Each project is kept by itself.** One whose work can't be brought back or committed is said by its name and fails
//! the turn, as the task's own work does; the others are kept all the same.
//!
//! **What was handed in is written down first** ([`LIST`]), so that a start of Workroom after a cut turn knows which copy
//! is whose, whatever the projects are called by then.
//!
//! What a person reads stands in the task's conversation. The record's entries are about the part, in the other project.

use super::keep_work::{may_conclude, not_combined, takeback_lines};
use super::*;
use crate::engine::big_copy::UNTIL_A_NEW_ONE;
use crate::engine::not_kept::what_helps;
use crate::engine::part_copies::{PartCopy, MORE};

/// The file in a session's folder that says which further copy belongs to which part: `[{"name", "part"}]`.
const LIST: &str = "parts.json";
/// What became of a turn's work in the other projects.
#[derive(Default)]
pub(super) struct KeptParts {
    /// What went wrong, each with its project's name.
    pub problems: Vec<String>,
    /// The files put back for holding a sign-in token, as [`TOKENS_NOT_KEPT`] is followed by them.
    pub tokens: Vec<String>,
    /// How many files the take-backs left out.
    pub left_out: usize,
    /// Why work is still in the sandbox, each with its project's name.
    pub pending: Vec<String>,
    /// The files with two versions that a message's turn left as they were, which is no problem of the turn.
    pub open: Vec<String>,
}

impl Engine {
    /// Hand these in to a sandbox just made, whose folder is `dir`.
    pub(in crate::engine) fn hand_in_parts(
        &self,
        fence: &mut Session,
        dir: &Path,
        mut parts: Vec<PartCopy>,
    ) -> R<Vec<PartCopy>> {
        if parts.is_empty() {
            return Ok(parts);
        }
        let list: Vec<Value> = parts
            .iter()
            .map(|p| json!({"name": p.name, "part": p.id}))
            .collect();
        std::fs::write(dir.join(LIST), Value::from(list).to_string())
            .map_err(|e| no(500, format!("the session folder can't be written: {e}")))?;
        for part in &mut parts {
            // Read before the copy is made, as the work copy's is.
            part.held = worktree::head(&part.worktree).unwrap_or_default();
            fence.set_limits(self.copy_limits(&part.worktree));
            if let Err(e) = fence.hand_in_more(&part.name, &part.worktree) {
                let why = e.to_string();
                let _ = fence::sys::open_dir_readable(&dir.join(MORE).join(&part.name))
                    .and_then(|top| fence::remove::empty_dir(&top));
                return Err(if crate::copy_size::too_big(&why) {
                    no(
                        409,
                        format!(
                            "The task's copy of {} is too big for the agent. Clear files that its tools can make again out \
                             of {}, or take big files out of the project ({why}).",
                            part.project,
                            part.worktree.display()
                        ),
                    )
                } else {
                    no(
                        500,
                        format!(
                            "the copy of {} could not be handed to the sandbox: {why}",
                            part.project
                        ),
                    )
                });
            }
        }
        Ok(parts)
    }

    /// Does the sandbox still hold what the parts' branches are at?
    pub(in crate::engine) fn holds_parts(live: &Live) -> bool {
        lock(&live.parts)
            .iter()
            .all(|p| !p.held.is_empty() && worktree::head(&p.worktree).is_ok_and(|h| h == p.held))
    }

    /// Where the read-only git view of a further copy is kept, and the objects it reads from (`git_view.rs`).
    pub(in crate::engine) fn view_place_of_part(
        &self,
        sid: i64,
        part: &PartCopy,
    ) -> Option<(PathBuf, PathBuf)> {
        let objects = worktree::objects_of(&part.worktree).ok()?;
        let dir = self
            .home
            .join("git-views")
            .join(git_view::of_parts(sid))
            .join(&part.name);
        Some((dir, objects))
    }

    /// Bring those views to the commits the copies hold, before a turn.
    pub(super) fn git_views_of_parts(&self, sid: i64, live: &Live) {
        for part in lock(&live.parts).clone() {
            let Some(work) = lock(&live.fence).more_copy(&part.name) else {
                continue;
            };
            let dir = self.view_place_of_part(sid, &part).map(|(dir, _)| dir);
            let from = (
                part.worktree.as_path(),
                part.branch.as_str(),
                part.held.as_str(),
            );
            self.view_of_copy(sid, part.id, dir, from, &work);
        }
    }

    /// What the agent is told of them: where each is, what becomes of what it changes there, and each project's own
    /// instructions.
    pub(in crate::engine) fn parts_note(&self, ctx: &TurnCtx) -> String {
        if ctx.parts.is_empty() {
            return String::new();
        }
        let mut out = String::from(
            "\n\nThis task is about other projects too. Each has a folder of its own beside your working folder:\n",
        );
        for part in &ctx.parts {
            // Who changes nothing there has nothing to check.
            let check = match ctx.access {
                Access::Writes if !part.check.is_empty() => {
                    format!(", checked with `{}`", part.check)
                }
                _ => String::new(),
            };
            out.push_str(&format!(
                "- {}: the project {:?}{check}\n",
                part.here(),
                part.project
            ));
        }
        out.push_str(match ctx.access {
            Access::Reads => "Read there what you need, as in your working folder.",
            Access::Tries => "You can try things there as in your working folder, and nothing of it is kept either.",
            Access::Writes => {
                "Change files there as you do in your working folder: what you change in each is kept and committed in its \
                 own project. Commit nothing yourself. run_check, where you have it, looks at your working folder alone: \
                 test what you changed in another project with commands of your own, in its folder. When the task is \
                 checked, each project you changed is, with its own check."
            }
        });
        let from_base = self.notes_from_base(ctx);
        let mut left = MAX_PROJECT_NOTES;
        for part in &ctx.parts {
            let base = from_base.then_some(part.base.as_str());
            for (name, text) in super::spawn::notes_in(&part.worktree, base, &mut left) {
                out.push_str(&format!(
                    "\n\nThe instructions of the project {:?} (its {name}), which you follow for what you do in {}:\n\n{text}",
                    part.project,
                    part.here()
                ));
            }
        }
        out
    }

    /// Bring back and commit what the turn did in the other projects. Before the sandbox can end for what became of
    /// the task's own work: it holds the only copy of this.
    pub(super) fn keep_parts(
        &self,
        live: &Arc<Live>,
        ctx: &TurnCtx,
        ended_well: bool,
    ) -> KeptParts {
        let mut kept = KeptParts::default();
        let parts = lock(&live.parts).clone();
        for part in parts {
            let held = self.keep_part(live, ctx, (&part, ended_well), &mut kept);
            if let Some(p) = lock(&live.parts).iter_mut().find(|p| p.id == part.id) {
                p.held = held;
            }
        }
        kept
    }

    /// One of them. Gives the commit its copy holds from now on, empty for none.
    fn keep_part(
        &self,
        live: &Arc<Live>,
        ctx: &TurnCtx,
        (part, ended_well): (&PartCopy, bool),
        kept: &mut KeptParts,
    ) -> String {
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        let problem = |what: &str, why: &str| {
            self.note(
                part.id,
                "workroom",
                "work.problem",
                json!({"part_of": task_id, "session": sid, "turn": ctx.turn_id, "what": what, "why": clip(why, 1000)}),
            );
        };
        let (taken, copy) = {
            let mut fence = lock(&live.fence);
            let copy = fence.more_copy(&part.name);
            if let Some(copy) = &copy {
                let gone = wall::drop_placeholders(copy, &part.worktree);
                self.say_placeholders(task_id, sid, gone);
            }
            fence.set_limits(self.copy_limits(&part.worktree));
            (fence.take_back_more(&part.name), copy.unwrap_or_default())
        };
        let receipt = match taken {
            Ok(receipt) => receipt,
            Err(e) => {
                let why = e.to_string();
                let helps = what_helps(&why, &Tree::of(part), &copy);
                let text = format!(
                    "the work in {} could not be brought out of the sandbox: {why}. Nothing is deleted: it is still in {}.{helps}{UNTIL_A_NEW_ONE}",
                    part.project,
                    copy.display()
                );
                self.emit(
                    task_id,
                    sid,
                    "note",
                    json!({"text": format!("Not brought back: {text}."), "error": true}),
                );
                problem("take-back", &why);
                kept.pending.push(format!("{}: {why}", part.project));
                kept.problems.push(text);
                // Its branch did not move: the next turn goes on in the same copy, and can bring this back.
                return part.held.clone();
            }
        };
        let rep = receipt.report();
        let left_out: Vec<Value> = rep
            .left_out
            .iter()
            .map(|(p, why)| json!([p, why]))
            .collect();
        kept.left_out += left_out.len();
        if rep.changed() || !left_out.is_empty() {
            self.emit(
                task_id,
                sid,
                "note",
                json!({"text": format!("Out of the sandbox, in {}: {} files written, {} removed, {} left out.",
                    part.project, rep.written.len(), rep.removed.len(), left_out.len()),
                    "lines": takeback_lines(&part.worktree, &rep.written, &rep.removed, &rep.left_out)}),
            );
        }
        self.note(
            part.id,
            "workroom",
            "work.takeback",
            json!({"part_of": task_id, "session": sid, "turn": ctx.turn_id, "written": rep.written.len(),
                "removed": rep.removed.len(), "kept_host": rep.kept_host.len(), "left_out": left_out, "bytes": rep.bytes}),
        );
        self.say_settings_written(task_id, sid, &rep.written, &part.project);
        let not_committed = |why: &str| {
            format!(
                "the work in {} is in its worktree and was not committed: {}",
                part.project,
                self.not_saved_why(task_id, why).0
            )
        };
        match self.drop_tokens(task_id, sid, &Tree::of(part), &rep.written) {
            Ok(None) => {}
            Ok(Some(text)) => {
                let files = text.trim_start_matches(TOKENS_NOT_KEPT);
                kept.tokens
                    .push(files.trim_start_matches(':').trim().to_string());
            }
            Err(why) => {
                problem("check", &why);
                kept.problems.push(not_committed(&why));
                return String::new();
            }
        }
        let message = self.turn_commit_message(ctx);
        let (told, concludes) = (
            ctx.extra.told_combine,
            may_conclude(ctx, ended_well).is_ok(),
        );
        let touched = [&rep.written[..], &rep.removed[..]];
        let done = stays_open(&part.worktree, told, concludes, &touched).and_then(|open| {
            if !open.is_empty() && concludes {
                // What this turn combined there is settled, though another file is not.
                self.take_combined(part.id, sid, &rep.written, &rep.removed)?;
                if told == Told::Message {
                    kept.open
                        .extend(open.iter().map(|f| Tree::of(part).named(f)));
                    return Ok(None);
                }
            }
            self.commit_part(task_id, sid, (part, &open), &message)
                .map(Some)
        });
        let commit = match done {
            Ok(None) => return String::new(),
            Ok(Some(done)) => {
                self.left_out_build_output(
                    task_id,
                    sid,
                    ctx.turn_id,
                    &Tree::of(part),
                    &done.left_out,
                    &rep.written,
                );
                done.commit.unwrap_or_default()
            }
            Err(why) => {
                problem("commit", &why);
                kept.problems.push(not_committed(&why));
                return String::new();
            }
        };
        let end = worktree::head(&part.worktree).unwrap_or_default();
        let before = worktree::parent(&part.worktree, &end);
        crate::workflows::commit_of_turn(&part.held, &end, &commit, before.as_deref())
            .unwrap_or_default()
    }

    /// Commit what is in a part's worktree, say so, and write down where its branch is. An update there that is not
    /// concluded (`parts_update.rs`) is by this commit, when it has left no file with two versions `open`
    /// ([`stays_open`]).
    fn commit_part(
        &self,
        task_id: i64,
        sid: i64,
        (part, open): (&PartCopy, &[String]),
        message: &str,
    ) -> Result<worktree::Committed, String> {
        if !open.is_empty() {
            let open: Vec<String> = open.iter().map(|f| Tree::of(part).named(f)).collect();
            return Err(not_combined(&open));
        }
        let merging = worktree::merge_head(&part.worktree);
        let done = worktree::commit_work(&part.worktree, message, &self.agent_id(task_id))?;
        if let Some(sha) = &done.commit {
            let short = &sha[..sha.len().min(10)];
            self.emit(
                task_id,
                sid,
                "note",
                json!({"text": format!("Saved the work in {}: {short}.", part.project)}),
            );
            self.note(
                part.id,
                "workroom",
                "work.commit",
                json!({"part_of": task_id, "session": sid, "commit": sha}),
            );
        }
        if let (Some(tip), Some(_)) = (&merging, &done.commit) {
            self.part_is_at(part.id, tip, &part.worktree)?;
            self.tell(
                task_id,
                sid,
                &format!("This task has the newest files of {} now.", part.project),
            );
        }
        let head = worktree::head(&part.worktree)?;
        self.save(&format!("where the work of task {} is", part.id), |c| {
            db::exec(
                c,
                "UPDATE tasks SET head_sha = ?1 WHERE id = ?2",
                params![head, part.id],
            )
            .map(|_| ())
        });
        Ok(done)
    }

    /// A start of Workroom after a turn was cut: what it had written in the other projects comes back too, by the list
    /// written when they were handed in. What can't be brought back stays where it is: why goes to `outside`.
    pub(in crate::engine) fn recover_parts(
        &self,
        sid: i64,
        task_id: i64,
        outside: &mut Vec<String>,
    ) {
        let dir = self.home.join("sessions").join(format!("s{sid}"));
        let Some(list) = std::fs::read_to_string(dir.join(LIST))
            .ok()
            .and_then(|text| serde_json::from_str::<Vec<Value>>(&text).ok())
        else {
            return;
        };
        for one in list {
            let (Some(name), Some(id)) = (one["name"].as_str(), one["part"].as_i64()) else {
                continue;
            };
            let (work, handed) = (
                dir.join(MORE).join(name),
                dir.join(format!("{MORE}-{name}.list")),
            );
            // One that was not handed in yet has no list.
            let Ok(row) = self.row("tasks", id) else {
                continue;
            };
            if !work.is_dir() || !handed.is_file() {
                continue;
            }
            let project = self.row("projects", row["project_id"].as_i64().unwrap_or(0));
            let part = PartCopy {
                id,
                name: name.to_string(),
                project: project
                    .ok()
                    .and_then(|p| p["name"].as_str().map(str::to_string))
                    .unwrap_or_else(|| name.to_string()),
                worktree: PathBuf::from(row["worktree"].as_str().unwrap_or("")),
                ..PartCopy::default()
            };
            let gone = wall::drop_placeholders(&work, &part.worktree);
            self.say_placeholders(task_id, sid, gone);
            if let Err(why) = self.copy_out(&work, &handed, &part.worktree) {
                self.tell_failed(
                    task_id,
                    sid,
                    &format!(
                        "What the interrupted turn wrote in {} could not be brought back: {why}",
                        part.project
                    ),
                );
                outside.push(format!("{}: {why}", part.project));
                continue;
            }
            let message = format!("T{task_id}: recovered after a stop mid-turn");
            let done = self
                .drop_tokens(task_id, sid, &Tree::of(&part), &[])
                .and_then(|_| stays_open(&part.worktree, Told::Nothing, false, &[]))
                .and_then(|open| self.commit_part(task_id, sid, (&part, &open), &message));
            if let Err(why) = done {
                let (why, mut note) = self.not_saved_why(task_id, &why);
                note["text"] = json!(format!(
                    "What the interrupted turn wrote in {} is in its worktree and was not committed: {why}",
                    part.project
                ));
                self.emit(task_id, sid, "note", note);
            }
        }
    }

    /// The commit that names what came back in the other projects, where one is needed. Not into an update of the task's
    /// own that is not concluded: the commit that concludes it does.
    pub(in crate::engine) fn name_recovered(&self, task_id: i64) -> Option<String> {
        let task = self.row("tasks", task_id).ok()?;
        let wt = Path::new(task["worktree"].as_str()?);
        if worktree::merge_head(wt).is_some() {
            return None;
        }
        self.name_parts(task_id, wt).ok().flatten()
    }
}
