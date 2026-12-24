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

use super::keep_work::takeback_lines;
use super::*;

/// The file in a session's folder that says which further copy belongs to which part: `[{"name", "part"}]`.
const LIST: &str = "parts.json";
/// The folder of the further copies beside the work copy (`fence::session`).
const MORE: &str = "more";

/// A copy of another project that a turn can change.
#[derive(Debug, Clone, Default, PartialEq)]
pub(in crate::engine) struct PartCopy {
    /// The part's row in `tasks`.
    pub id: i64,
    /// What its folder is called in the sandbox: plain letters, from the project's name, no two the same.
    pub name: String,
    /// The project's own name.
    pub project: String,
    pub worktree: PathBuf,
    pub branch: String,
    pub base: String,
    /// The commit the copy holds; empty when it is not known to hold one, and before it is handed in.
    pub held: String,
}

impl PartCopy {
    /// Where the agent finds it, from its working folder.
    pub fn here(&self) -> String {
        format!("../{MORE}/{}", self.name)
    }
}

/// What became of a turn's work in the other projects.
#[derive(Default)]
pub(super) struct KeptParts {
    /// What went wrong, each with its project's name.
    pub problems: Vec<String>,
    /// The files put back for holding a sign-in token, as [`TOKENS_NOT_KEPT`] is followed by them.
    pub tokens: Vec<String>,
    /// How many files the take-backs left out.
    pub left_out: usize,
    /// Why work is still in the sandbox, when some is.
    pub pending: Option<String>,
}

/// Names for the folders of these projects, `(name, number)`, in their order.
fn plain_names(projects: &[(&str, i64)]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for (name, id) in projects {
        let plain = match slug(name) {
            none if none.is_empty() => format!("project-{id}"),
            plain => plain,
        };
        let taken = names.contains(&plain);
        names.push(if taken {
            format!("{plain}-{id}")
        } else {
            plain
        });
    }
    names
}

impl Engine {
    /// The copies a turn of the task gets now, before they are handed in. A side question gets its task's.
    pub(in crate::engine) fn copies_of_parts(&self, task_id: i64) -> R<Vec<PartCopy>> {
        let parts = self.parts_of(together::whose_parts(&self.task(task_id)?))?;
        let mut copies = Vec::new();
        for part in &parts {
            let project = self.project(part["project_id"].as_i64().unwrap_or(0))?;
            let text = |key: &str| part[key].as_str().unwrap_or("").to_string();
            if !super::super::tasks::has_worktree(part) {
                return Err(no(
                    409,
                    format!(
                        "the task's copy of {} is not there: {}",
                        project.name,
                        text("worktree")
                    ),
                ));
            }
            copies.push((
                project.id,
                PartCopy {
                    id: part["id"].as_i64().unwrap_or(0),
                    name: String::new(),
                    project: project.name.to_string(),
                    worktree: PathBuf::from(text("worktree")),
                    branch: text("branch"),
                    base: text("base_sha"),
                    held: String::new(),
                },
            ));
        }
        let named: Vec<(&str, i64)> = copies
            .iter()
            .map(|(id, c)| (c.project.as_str(), *id))
            .collect();
        let names = plain_names(&named);
        Ok(copies
            .into_iter()
            .zip(names)
            .map(|((_, copy), name)| PartCopy { name, ..copy })
            .collect())
    }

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
            out.push_str(&format!(
                "- {}: the project {:?}\n",
                part.here(),
                part.project
            ));
        }
        out.push_str(match ctx.access {
            Access::Reads => "Read there what you need, as in your working folder.",
            Access::Tries => "You can try things there as in your working folder, and nothing of it is kept either.",
            Access::Writes => {
                "Change files there as you do in your working folder: what you change in each is kept and committed in its \
                 own project. Commit nothing yourself. run_check, where you have it, looks at your working folder alone."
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
    pub(super) fn keep_parts(&self, live: &Arc<Live>, ctx: &TurnCtx) -> KeptParts {
        let mut kept = KeptParts::default();
        let parts = lock(&live.parts).clone();
        for part in parts {
            let held = self.keep_part(live, ctx, &part, &mut kept);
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
        part: &PartCopy,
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
        let taken = {
            let mut fence = lock(&live.fence);
            if let Some(copy) = fence.more_copy(&part.name) {
                let gone = wall::drop_placeholders(&copy, &part.worktree);
                self.say_placeholders(task_id, sid, gone);
            }
            fence.take_back_more(&part.name)
        };
        let receipt = match taken {
            Ok(receipt) => receipt,
            Err(e) => {
                let why = e.to_string();
                let text = format!(
                    "the work in {} could not be brought out of the sandbox: {why}. It is still there, in the copy {}",
                    part.project,
                    part.here()
                );
                self.emit(
                    task_id,
                    sid,
                    "note",
                    json!({"text": format!("Not brought back: {text}."), "error": true}),
                );
                problem("take-back", &why);
                kept.pending
                    .get_or_insert(format!("{}: {why}", part.project));
                kept.problems.push(text);
                return String::new();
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
                "the work in {} is in its worktree and was not committed: {why}",
                part.project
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
        let commit = match self.commit_part(task_id, sid, part, &message) {
            Ok(done) => {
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

    /// Commit what is in a part's worktree, say so, and write down where its branch is.
    fn commit_part(
        &self,
        task_id: i64,
        sid: i64,
        part: &PartCopy,
        message: &str,
    ) -> Result<worktree::Committed, String> {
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
    /// written when they were handed in. What can't be brought back stays where it is.
    pub(in crate::engine) fn recover_parts(&self, sid: i64, task_id: i64) {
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
            if !work.is_dir() || !handed.is_file() || !super::super::tasks::has_worktree(&row) {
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
                self.work_is_pending(sid, &format!("{}: {why}", part.project));
                continue;
            }
            let message = format!("T{task_id}: recovered after a stop mid-turn");
            let done = self
                .drop_tokens(task_id, sid, &Tree::of(&part), &[])
                .and_then(|_| self.commit_part(task_id, sid, &part, &message));
            if let Err(why) = done {
                self.tell_failed(
                    task_id,
                    sid,
                    &format!(
                        "What the interrupted turn wrote in {} is in its worktree and was not committed: {}",
                        part.project,
                        clip(&why, 600)
                    ),
                );
            }
        }
    }

    /// The session's folder holds work that did not come out of it: it is kept when the next sandbox is made.
    pub(super) fn work_is_pending(&self, sid: i64, why: &str) {
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE sessions SET work_pending = ?1 WHERE id = ?2",
                params![clip(why, 600), sid],
            )
        });
    }
}

/// A worktree whose files are looked at, and what goes before a file's name where a person reads it: nothing for the
/// task's own, the copy's name for another project's.
pub(in crate::engine) struct Tree<'a> {
    pub wt: &'a Path,
    pub within: String,
}

impl<'a> Tree<'a> {
    pub fn own(wt: &'a Path) -> Tree<'a> {
        Tree {
            wt,
            within: String::new(),
        }
    }

    fn of(part: &'a PartCopy) -> Tree<'a> {
        Tree {
            wt: &part.worktree,
            within: format!("{}/", part.here()),
        }
    }

    pub fn named(&self, path: &str) -> String {
        format!("{}{path}", self.within)
    }
}

#[cfg(test)]
mod tests {
    use super::plain_names;

    #[test]
    fn each_folder_has_a_plain_name_of_its_own() {
        let names = plain_names(&[("Sign-in & keys", 2), ("Büro", 3), ("日本", 4), ("büro", 5)]);
        assert_eq!(names, ["sign-in-keys", "b-ro", "project-4", "b-ro-5"]);
    }
}
