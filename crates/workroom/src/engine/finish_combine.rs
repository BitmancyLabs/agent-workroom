//! Finished work that clashes when its turn comes (`finish_line.rs`): its agent combines it with what is in the project
//! by then, as after the person's Update, and the others go in meanwhile.
//!
//! The row stands at `combines`, at its place, until it is known how that went ([`Engine::finish_combined`], asked with
//! every look along the line):
//!
//! - **Combined, and its check passed or there is none**: it is new work, which nobody has read. It is shown to the
//!   person first (`left`, of the kind `combined`) and keeps its place for when they finish it. Or it waits to go in,
//!   ahead of all that came later, where the project says so (`projects.after_combine`).
//! - **Going in unseen is for what combining made, and nothing else** ([`Engine::may_go_unseen`]). A row at `waits` of
//!   the kind `combined` is work nobody has read. Whether it still may go in is asked again right before it does, of the
//!   project as it goes in there: a command after Finish, "Show me first", a question of its agent's or its workflow's,
//!   and any other turn's work in it mean that it is shown.
//! - **Not combined**, or its check did not pass: it leaves the line, with the reason, as every other.
//! - **Where the step the item is in says where `combined` leads**, its workflow decides instead: neither shown nor going
//!   in, combined work goes there ([`Engine::finish_combined_leads`]), also after the person chose between two versions.
//! - **A choice between two versions** of a document always is the person's.
//!
//! In a project with a command after Finish combined work is always shown first: such a command runs outside the sandbox,
//! on work somebody has read.
//!
//! One that clashes for a third time is the person's: others keep changing the same thing, and each round costs a turn.

use super::*;

/// How often the line has the same task combined before it is the person's.
const ROUNDS: i64 = 2;
/// What `projects.after_combine` says where combined work goes in without being shown; empty where it is shown.
const GOES_IN: &str = "goes_in";
const NOT_COMBINED: &str = "Its agent did not combine the two versions";
const CHOOSE: &str = "Two versions of a file wait for your choice";
/// The kind of a row at `combines` whose work is combined, and whose step says where that leads: its workflow moves it on
/// (`actions/combined.rs`), and the line leaves it alone.
pub(super) const FOLLOWED: &str = "followed";
/// The kind of a row that is combined, though the person would have been asked, as it was not known whether its step names
/// `combined`: they settled the clash themselves, or finished it with nobody ahead. Where it does not, they see the work.
const SETTLED: &str = "settled";
/// Why combined work waits where its workflow cannot be read.
const LEADS_UNREAD: &str =
    "Workroom cannot read whether its workflow has a next step for combined work. Until it can, \
     nothing of it goes in, and it looks again by itself";
/// Who has a task brought up to date for the line. Taken out of it meanwhile, it is not.
pub(super) const FOR_THE_LINE: &str = "workroom";
/// How the turn that combines two versions begins.
pub(super) const COMBINE_OPENING: &str = "Workroom merged the branch ";
/// The kind of a row whose work its agent combined and the person has not read: it is shown to them, or waits to go in.
pub(super) const COMBINED: &str = "combined";

fn int(row: &Value, key: &str) -> i64 {
    row[key].as_i64().unwrap_or(0)
}

fn text<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key].as_str().unwrap_or("")
}

/// Whether a task left the line for a clash, by its row of `finish_line`. Nobody but the person has a turn begin on it
/// after that, and that lets go of what is kept of it.
pub(super) fn not_combined_yet(row: &Value) -> bool {
    text(row, "state") == "left" && ["clash", "choice", "choose"].contains(&text(row, "kind"))
}

/// Whether combined work goes in by itself in this project.
fn goes_in(project: &Value) -> bool {
    project["after_combine"] == GOES_IN
        && after_finish::commands(project).is_empty()
        && !finish_pull::goes_online(project)
}

impl Engine {
    /// `POST /api/projects/ID/after-combine` with `{"goes_in": true}` or false: whether work that its agent combined in
    /// the line of finished work goes in by itself, or is shown to the person first.
    pub fn set_after_combine(&self, project_id: i64, body: &Value) -> R<Value> {
        let project = self.row("projects", project_id)?;
        if self.project(project_id)?.is_chats() {
            return Err(no(409, "a quick chat is never finished"));
        }
        let wanted = body["goes_in"]
            .as_bool()
            .ok_or_else(|| no(400, "send {\"goes_in\": true} or false"))?;
        if wanted && !after_finish::commands(&project).is_empty() {
            return Err(no(
                409,
                "This project runs a command after Finish, and that runs only on work you have seen: combined work is \
                 shown to you first.",
            ));
        }
        if wanted && finish_pull::goes_online(&project) {
            return Err(no(
                409,
                "Finished work of this project goes online, and only work you have seen is sent there: combined work is \
                 shown to you first.",
            ));
        }
        if wanted == (project["after_combine"] == GOES_IN) {
            return Ok(project);
        }
        let saved = self.save_project_setting(
            project_id,
            "UPDATE projects SET after_combine = ?1 WHERE id = ?2",
            params![if wanted { GOES_IN } else { "" }, project_id],
            "project.after_combine",
            json!({"project": project_id, "goes_in": wanted}),
        )?;
        // What waits to go in unseen is shown now.
        self.finish_soon();
        Ok(saved)
    }

    /// The project has a command after Finish from now on: combined work is shown again, also once that command is taken
    /// away.
    pub(super) fn combined_is_shown(&self, project: &rows::Project) -> R<()> {
        if project.after_combine == GOES_IN {
            self.set_after_combine(project.id, &json!({"goes_in": false}))?;
        }
        Ok(())
    }

    /// Why the work of `row` does not fit what is in the project now, as going in would be refused for it; none where it
    /// fits, or where that cannot be told: then its turn tells.
    pub(super) fn finish_does_not_fit(&self, row: &Value, project: &Value) -> Option<Refusal> {
        // The person chose between two versions already.
        if !text(row, "choices").is_empty() {
            return None;
        }
        let (task_id, seen) = (int(row, "task_id"), text(row, "seen"));
        let files = self.beside_newest(task_id).ok()?.clashes.files;
        if files.is_empty() {
            return None;
        }
        let task = self.row("tasks", task_id).ok()?;
        let (folder, base) = (Path::new(project.folder()), project.base_branch());
        if !kept::is_kept(project) {
            let who = self.who_changed_at_finish(&task, project, seen, &files);
            return Some(tasks::combine_first(base, &files, false, &who));
        }
        // What the person changed there since is one of the two versions.
        self.save_kept(project, "finished work was looked at")
            .ok()?;
        let tip = worktree::head_of(folder, base).ok()?;
        let at = |commit: &str, file: &str| worktree::version_at(folder, commit, file);
        let clashes = files.iter().map(|file| worktree::Clash {
            file: file.clone(),
            start: at(text(&task, "base_sha"), file),
            here: at(&tip, file),
            incoming: at(seen, file),
            marks: false,
        });
        let why = worktree::KeepRefused::BothChanged(clashes.collect());
        Some(self.keep_refused(why, &task, project, seen))
    }

    /// The work of `row`, whose turn it was, clashes, for the reason `why`: its agent is asked to combine it. False: it
    /// was asked often enough, and the task leaves. `kind` is what it leaves as where its agent cannot be asked.
    pub(super) fn finish_combines(
        &self,
        row: &Value,
        project: &Value,
        why: &str,
        kind: &str,
    ) -> bool {
        let task_id = int(row, "task_id");
        let taken = self.db(|c| {
            db::exec(
                c,
                "UPDATE finish_line SET state = 'combines', rounds = rounds + 1, why = ?1, \
                   kind = CASE WHEN kind = 'settled' THEN kind ELSE ?2 END, still = '', turn = \
                   (SELECT COALESCE(MAX(t.id), 0) FROM turns t JOIN sessions s ON s.id = t.session_id WHERE s.task_id = ?3) \
                 WHERE task_id = ?3 AND state = 'going' AND rounds < ?4",
                params![why, kind, task_id, ROUNDS],
            )
        });
        if !taken.is_ok_and(|n| n > 0) {
            return false;
        }
        self.note(
            task_id,
            "workroom",
            "finish.line.combines",
            json!({"why": why, "head": row["seen"]}),
        );
        let who = if kind == "choose" {
            "You choose which version to keep"
        } else {
            "Its agent combines the two"
        };
        let mut words = format!("{why}. {who}, and the others in line go in meanwhile.");
        if let Some(first) = words.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        self.tell(
            task_id,
            0,
            &format!("{words} {}.", self.finish_then(task_id, project)),
        );
        self.finish_combine_begins(task_id);
        self.line_changed();
        true
    }

    /// Whether this task's combined work goes in by itself: none that goes online does.
    fn combined_goes_in(&self, task_id: i64, project: &Value) -> bool {
        goes_in(project) && !self.pull_goes(task_id, project)
    }

    /// What comes when it is combined.
    fn finish_then(&self, task_id: i64, project: &Value) -> &'static str {
        match self.combined_leads(task_id) {
            Err(_) => LEADS_UNREAD,
            Ok(true) => "Its workflow says where it goes when that is done",
            Ok(false)
                if self.combined_goes_in(task_id, project)
                    && self
                        .finish_row(task_id)
                        .is_some_and(|r| text(&r, "kind") != SETTLED) =>
            {
                "It goes in by itself when that is done"
            }
            Ok(false) => "You see the result before it goes in",
        }
    }

    /// Have the task brought up to date, in a thread of its own: the command that writes the project's made files may
    /// run for long, and the line goes on.
    fn finish_combine_begins(&self, task_id: i64) {
        let Some(me) = self.me.get().and_then(std::sync::Weak::upgrade) else {
            return;
        };
        lock(&self.finish_line.combining).insert(task_id, true);
        let work = move || {
            let ended = me.update_by(task_id, FOR_THE_LINE);
            if let (Err(e), Some(row)) = (ended, me.finish_row(task_id)) {
                if text(&row, "state") == "combines" {
                    let why = format!("Its agent could not combine it: {}", e.text);
                    me.finish_not_combined(&row, why.trim_end_matches('.'));
                }
            }
            // Asked, and not to be asked again by whoever finds it as it was.
            lock(&me.finish_line.combining).insert(task_id, false);
            me.finish_soon();
        };
        let begun = std::thread::Builder::new()
            .name(format!("finish-combine-{task_id}"))
            .spawn(work);
        if begun.is_err() {
            // The next look begins it.
            lock(&self.finish_line.combining).remove(&task_id);
        }
    }

    /// Nothing was combined: it leaves for the reason it had, and why its agent did not put that right.
    fn finish_not_combined(&self, row: &Value, why: &str) {
        let kind = match text(row, "kind") {
            SETTLED => "clash".to_string(),
            kind => kind.to_string(),
        };
        self.finish_leaves(row, &format!("{}. {why}", text(row, "why")), &kind);
    }

    /// Whether the task waits in line for room. A turn held for the part of a plan the person keeps is none of its
    /// combining, which they asked for: another agent wrote to it, say, and that may wait for days (`kept_for_me.rs`).
    /// Nor is one that waits for an agent the person paused, but for the combining itself, which waits there too when no
    /// agent that could do it is started (`writer.rs`); nor a held turn that waits for room on the next account.
    pub(super) fn combines_when_room(&self, task_id: i64) -> bool {
        self.in_line(task_id)
            && self.held_in_line(task_id).is_none()
            && (self.paused_in_line(task_id).is_none() || self.ask_in_line(task_id))
    }

    /// Whether what waits in line for the task is something Workroom asks for itself.
    fn ask_in_line(&self, task_id: i64) -> bool {
        let row = self.db(|c| {
            db::one(
                c,
                "SELECT task_id FROM turn_line WHERE task_id = ?1 AND how = 'turn' \
                 AND COALESCE(json_extract(NULLIF(extra, ''), '$.ask'), '') != ''",
                params![task_id],
            )
        });
        row.is_ok_and(|r| r.is_some())
    }

    /// Whether something of the task still runs, or waits to: its combining is not over.
    fn finish_at_work(&self, task_id: i64) -> bool {
        lock(&self.finish_line.combining).get(&task_id) == Some(&true)
            || self.finish_busy(task_id).is_some()
            || self.combines_when_room(task_id)
            || self.turn_held(task_id)
            || !matches!(
                self.db(|c| {
                    db::one(
                        c,
                        "SELECT 1 FROM resume_after_limit WHERE task_id = ?1",
                        params![task_id],
                    )
                }),
                Ok(None)
            )
    }

    /// How the combining of those of the project that stand at it went, where that is known by now. One that waits to
    /// go in and may not any more is shown.
    pub(super) fn finish_combined(&self, project: &Value) {
        for row in self.finish_rows(int(project, "id")) {
            let task_id = int(&row, "task_id");
            if text(&row, "state") == "combines" {
                if text(&row, "kind") != FOLLOWED && !self.finish_at_work(task_id) {
                    self.finish_combined_one(&row, project);
                }
            } else if text(&row, "state") == "waits"
                // Whether that one is in already is looked for first.
                && int(&row, "unread") == 0
                && !self.may_go_unseen(task_id, project)
            {
                self.finish_combined_is_shown(&row, project);
            }
        }
    }

    /// Whether the task's work may go in as far as somebody has to have read it: they did, or it is combined work, the
    /// project lets that in by itself, and nothing of the task's waits for the person's answer.
    pub(super) fn may_go_unseen(&self, task_id: i64, project: &Value) -> bool {
        let unseen = self.db(|c| {
            db::one(
                c,
                "SELECT 1 FROM finish_line WHERE task_id = ?1 AND kind = ?2 AND state IN ('waits', 'going')",
                params![task_id, COMBINED],
            )
        });
        // Not known whether somebody read it is not that they did.
        matches!(unseen, Ok(None))
            || (self.combined_goes_in(task_id, project) && !self.asks_the_person(task_id))
    }

    /// Whether what the task got since it was finished is what combining made of it, and what the repair of its own
    /// failed check made of that: `own`, its commits since, newest first. A turn that another agent's message woke, or
    /// was read in, may have done anything else.
    fn only_combined(&self, row: &Value, own: &[(String, bool)]) -> bool {
        let Some(((_, joined), after)) = own.split_last() else {
            return false;
        };
        let turns = self.db(|c| {
            db::rows(
                c,
                "SELECT t.by, t.request, t.commit_sha, \
                   EXISTS (SELECT 1 FROM message_turns m WHERE m.turn_id = t.id) AS told \
                 FROM turns t JOIN sessions s ON s.id = t.session_id WHERE s.task_id = ?1 AND t.id > ?2 ORDER BY t.id",
                params![int(row, "task_id"), int(row, "turn")],
            )
        });
        let Ok(turns) = turns else {
            return false;
        };
        *joined
            && turns.iter().enumerate().all(|(n, t)| {
                let asked = text(t, "request");
                text(t, "by") == "workroom"
                    && int(t, "told") == 0
                    && (n == 0
                        || asked.starts_with(COMBINE_OPENING)
                        || check_fix::sent_a_check(asked))
            })
            && after.iter().all(|(commit, joined)| {
                !joined && turns.iter().any(|t| text(t, "commit_sha") == commit)
            })
    }

    fn finish_combined_one(&self, row: &Value, project: &Value) {
        let task_id = int(row, "task_id");
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        if task["state"] != TaskState::Idle {
            return;
        }
        let leads = self.combined_leads(task_id);
        let wt = Path::new(text(&task, "worktree"));
        if worktree::merge_head(wt).is_some() {
            if self.choice_before_finish(&task, project).is_some() {
                // Its reader is told later what clashed.
                let why = if !matches!(leads, Ok(false)) {
                    format!("{}. {CHOOSE}", text(row, "why"))
                } else {
                    "two versions of a file wait for your choice".into()
                };
                self.finish_leaves(row, &why, "choose");
            } else {
                // Half of it stands in the task's copy: the agent goes on with that.
                self.finish_leaves(
                    row,
                    &format!("{}. {NOT_COMBINED}", text(row, "why")),
                    "clash",
                );
            }
            return;
        }
        if self.parts_in_two(task_id).is_some() {
            let why = format!("{}. {NOT_COMBINED}", text(row, "why"));
            self.finish_leaves(row, &why, "clash");
            return;
        }
        let head = worktree::head(wt).unwrap_or_default();
        if head.is_empty() {
            return;
        }
        // Only what the project had is joined to it by a commit of two: anything else is what stood in its copy.
        let own = match worktree::line_of_work(wt, text(row, "seen"), &head) {
            Ok(own) => own,
            Err(_) => return,
        };
        if !own.iter().any(|(_, joined)| *joined)
            && !self.parts_were_combined(task_id, wt, text(row, "seen"))
        {
            if lock(&self.finish_line.combining).contains_key(&task_id) {
                self.finish_not_combined(row, NOT_COMBINED);
            } else if !self.starts_no_turns() && int(project, "paused_ts") == 0 {
                // Workroom was stopped before its agent was asked.
                self.finish_combine_begins(task_id);
            }
            return;
        }
        // It is combined. Not known where that leads is no reason to let it in: the next look asks again.
        let (Ok(leads), Ok(failed_leads)) = (
            leads,
            self.step_leads(&task, crate::workflows::COMMAND_FAILED),
        ) else {
            return;
        };
        let last = match self.db(|c| {
            db::one(
                c,
                "SELECT id, head, state, why FROM checks WHERE task_id = ?1 ORDER BY id DESC LIMIT 1",
                params![task_id],
            )
        }) {
            Ok(last) => last.unwrap_or(Value::Null),
            Err(_) => return,
        };
        let checked = last["head"] == head;
        if !checked && lock(&self.checking).contains_key(&task_id) {
            return; // its check is about to begin
        }
        // Its agent may get what the quick check finds in it (`quick_after.rs`).
        if self.quick_after_runs(task_id) {
            return;
        }
        let alone = self.combined_goes_in(task_id, project)
            && text(row, "kind") != SETTLED
            && self.only_combined(row, &own)
            && !self.asks_the_person(task_id)
            // Of several projects somebody looks at the whole.
            && matches!(self.parts_of(task_id), Ok(parts) if parts.is_empty());
        // Work that nobody looks at goes in only checked, also where the project's check runs only when asked for.
        let unchecked = !checked
            || text(&last, "state") == check::NOT_NEEDED
            || text(&last, "why") == check::CUT_BY_A_STOP;
        if unchecked && alone && !self.check_words_of(&task).is_empty() {
            match self.finish_check_again(task_id) {
                Ok(()) => return,
                // Its reader sees it all the same.
                Err(_) if leads => {}
                Err(e) => {
                    let why = format!("combined, but its check could not run: {}", e.text);
                    return self.finish_leaves(row, &why, "check");
                }
            }
        }
        match text(&last, "state") {
            "running" if checked => return,
            // Where the step names `failed` too, the item goes there, and only there: its check's end sees to that.
            "failed" if checked && (!leads || failed_leads) => {
                self.finish_leaves(row, check_fix::COMBINED_DID_NOT_PASS, "check");
                return;
            }
            "unsure" | "error" if checked && alone && !leads => {
                self.finish_leaves(
                    row,
                    "combined, but its check is not known to have passed",
                    "check",
                );
                return;
            }
            _ => {}
        }
        if leads {
            self.finish_combined_leads(task_id, project, &head);
        } else if alone {
            self.finish_combined_goes(
                row,
                project,
                &head,
                if checked { int(&last, "id") } else { 0 },
            );
        } else {
            self.finish_combined_is_shown(row, project);
        }
    }

    /// Its workflow says what comes next, and moves it (`actions/combined.rs`). It stays in its place until then.
    fn finish_combined_leads(&self, task_id: i64, project: &Value, head: &str) {
        let followed = self.db(|c| {
            db::exec(
                c,
                "UPDATE finish_line SET kind = ?1 WHERE task_id = ?2 AND state = 'combines'",
                params![FOLLOWED, task_id],
            )
        });
        if followed.is_ok_and(|n| n > 0) {
            self.note(
                task_id,
                "workroom",
                "finish.line.combined",
                json!({"head": head, "goes_in": false}),
            );
            let newer = self.newer(task_id, project);
            let words = format!("Combined with {newer}. Its workflow says what comes next, and nothing of it went in.");
            self.tell(task_id, 0, &words);
            self.line_changed();
        }
    }

    /// Whether a Finish that clashes with nobody ahead asks the person first. Not where the task's step names `combined`.
    /// Nor where that is not known: what is combined then is shown to them if the step does not, and the row says so. One
    /// that cannot be marked so asks.
    pub(super) fn finish_asks_first(&self, task_id: i64) -> bool {
        self.combined_leads(task_id).map_or_else(
            |_| {
                let marked = self.db(|c| {
                    db::exec(
                        c,
                        "UPDATE finish_line SET kind = ?1 WHERE task_id = ?2 AND state IN ('waits', 'going')",
                        params![SETTLED, task_id],
                    )
                });
                !marked.is_ok_and(|n| n > 0)
            },
            |leads| !leads,
        )
    }

    /// The person had a task's work combined that had left the line for a clash, or chose between two versions of it: where
    /// its step says where `combined` leads, it goes there once that is done. Whether that is so, or may be.
    pub(super) fn finish_combines_again(&self, task_id: i64) -> bool {
        let row = self.finish_row(task_id).unwrap_or(Value::Null);
        if !not_combined_yet(&row) {
            return false;
        }
        let kind = match self.combined_leads(task_id) {
            Ok(false) => return false,
            Ok(true) => text(&row, "kind"),
            Err(_) => SETTLED,
        };
        // What clashed, without what came of it then.
        let mut why = text(&row, "why");
        for end in [NOT_COMBINED, CHOOSE] {
            why = why.split(end).next().unwrap_or(why);
        }
        let again = self.db(|c| {
            db::exec(
                c,
                "UPDATE finish_line SET state = 'combines', why = ?1, kind = ?3 WHERE task_id = ?2 AND state = 'left'",
                params![why.trim_end_matches(". "), task_id, kind],
            )
        });
        self.line_changed();
        self.finish_soon();
        again.is_ok_and(|n| n > 0)
    }

    /// It waits to go in, as it is now.
    fn finish_combined_goes(&self, row: &Value, project: &Value, head: &str, checked: i64) {
        let task_id = int(row, "task_id");
        let waits = self.db(|c| {
            db::exec(
                c,
                "UPDATE finish_line SET state = 'waits', seen = ?1, checked = ?2, choices = '', why = '', kind = ?4 \
                 WHERE task_id = ?3 AND state = 'combines'",
                params![head, checked, task_id, COMBINED],
            )
        });
        if waits.is_ok_and(|n| n > 0) {
            self.note(
                task_id,
                "workroom",
                "finish.line.combined",
                json!({"head": head, "goes_in": true}),
            );
            let newer = self.newer(task_id, project);
            self.tell(
                task_id,
                0,
                &format!("Combined with {newer}. It goes in now."),
            );
            self.line_changed();
        }
    }

    /// It is the person's to look at and to finish. It keeps its place for that.
    pub(super) fn finish_combined_is_shown(&self, row: &Value, project: &Value) {
        let task_id = int(row, "task_id");
        let shown = self.db(|c| {
            db::exec(
                c,
                "UPDATE finish_line SET state = 'left', kind = ?1, why = '', still = '' WHERE task_id = ?2 \
                 AND state IN ('combines', 'waits', 'going')",
                params![COMBINED, task_id],
            )
        });
        if !shown.is_ok_and(|n| n > 0) {
            return;
        }
        self.note(
            task_id,
            "workroom",
            "finish.line.combined",
            json!({"goes_in": false}),
        );
        let words = self.finish_combined_words(task_id, project);
        self.tell(task_id, 0, &format!("{words}."));
        let task = self.row("tasks", task_id).unwrap_or(Value::Null);
        self.notice(notices::Notice {
            key: format!(
                "finish-combined-{task_id}-{}-{}",
                int(row, "since"),
                int(row, "rounds")
            ),
            kind: "ready",
            task_id,
            room_id: 0,
            title: format!("{} is combined and ready for you", text(&task, "title")),
            body: format!("{words}."),
        });
        self.line_changed();
    }

    /// The newer work, as the person knows it.
    fn newer(&self, task_id: i64, project: &Value) -> String {
        match self.parts_of(task_id) {
            Ok(parts) if !parts.is_empty() => "newer work in its projects".into(),
            _ => format!("newer work in {}", finish_line::into_words(project)),
        }
    }

    fn finish_combined_words(&self, task_id: i64, project: &Value) -> String {
        let newer = self.newer(task_id, project);
        format!("Combined with {newer}: look at it, then finish it")
    }

    /// The place of a row at `combines`, or of one that is shown, in words, and what comes after.
    pub(super) fn finish_combine_place(&self, row: &Value, project: &Value) -> (String, String) {
        let task_id = int(row, "task_id");
        if text(row, "state") != "combines" {
            return (
                self.finish_combined_words(task_id, project),
                "Nothing of it went in yet. It keeps its place in line".into(),
            );
        }
        let newer = self.newer(task_id, project);
        if text(row, "kind") == FOLLOWED {
            let then = match self.task_held(task_id) {
                _ if self.combined_leads(task_id).is_err() => LEADS_UNREAD,
                Some(_) => "It goes where its workflow says once the project goes on",
                None => "It goes where its workflow says by itself",
            };
            return (format!("Combined with {newer}"), then.into());
        }
        let asked = lock(&self.finish_line.combining).contains_key(&task_id);
        let at = match self.finish_busy(task_id) {
            None if lock(&self.checking).contains_key(&task_id) => {
                format!("combined with {}, waits for its check", newer)
            }
            None if self.quick_after_runs(task_id) => {
                format!("combined with {}, waits for its quick check", newer)
            }
            _ if self.ask_in_line(task_id) && self.paused_in_line(task_id).is_some() => {
                format!(
                    "it is combined with {newer} once you start one of its agents again, which you paused"
                )
            }
            _ if self.combines_when_room(task_id) => {
                format!("its agent combines it with {} when there is room", newer)
            }
            // Asked and done, and where it goes cannot be read.
            None if (asked || self.task_held(task_id).is_none())
                && !self.finish_at_work(task_id)
                && self.combined_leads(task_id).is_err() =>
            {
                format!("combined with {newer}")
            }
            _ => format!("its agent combines it with {}", newer),
        };
        (
            format!("In line to finish: {at}"),
            self.finish_then(int(row, "task_id"), project).into(),
        )
    }
}

#[cfg(test)]
#[path = "finish_combine_tests.rs"]
mod tests;
