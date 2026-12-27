//! An item whose work was combined with newer work at Finish, and whose step says where `combined` leads: it goes there,
//! so that its workflow's reader sees what nobody has read yet.
//!
//! The line of finished work (`finish_combine.rs`) says that it is combined, in the item's row there, and the row stays
//! until the item is moved: it goes with the very write that moves it. So whatever holds the item meanwhile (its project
//! is paused, its workflow is busy, Workroom ends) holds up the move and loses nothing: the next look finds the row.

use super::project_check::told_of;
use super::*;
use crate::workflows::COMBINED;

/// The row of an item that is moved for this, or that its workflow does not move.
pub(super) fn row_goes(c: &Connection, task_id: i64) -> Result<(), String> {
    let gone = db::exec(
        c,
        "DELETE FROM finish_line WHERE task_id = ?1 AND state = 'combines'",
        params![task_id],
    )?;
    match gone {
        0 => Ok(()),
        _ => finish_line::kept_out(
            c,
            task_id,
            "it had to be combined with newer work first",
            "",
        ),
    }
}

impl Engine {
    /// Each item that is combined and not moved yet goes where its step says, in a thread of its own.
    pub(in crate::engine) fn combined_go_on(self: &Arc<Self>) {
        if self.starts_no_turns() {
            return;
        }
        let rows = self.db(|c| {
            db::rows(
                c,
                "SELECT * FROM finish_line WHERE state = 'combines' AND kind = ?1",
                params![finish_combine::FOLLOWED],
            )
        });
        for row in rows.unwrap_or_default() {
            let task_id = row["task_id"].as_i64().unwrap_or(0);
            if self.task_held(task_id).is_some() {
                continue;
            }
            let Some(claim) = self.flow_try_claim(task_id) else {
                continue;
            };
            let me = self.clone();
            let _ = std::thread::Builder::new()
                .name(format!("flow-{task_id}"))
                .spawn(move || {
                    people::by(people::of(&row), || {
                        me.combined_goes(task_id);
                        me.flow_done(claim);
                    });
                });
        }
    }

    /// The caller holds the item.
    fn combined_goes(self: &Arc<Self>, task_id: i64) {
        // Again, now that nothing else can act on the item: the person may have taken it out of the line.
        let row = self.finish_row(task_id).unwrap_or(Value::Null);
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        if row["state"] != "combines"
            || row["kind"] != finish_combine::FOLLOWED
            || task["state"] != TaskState::Idle
            || !matches!(self.running_session(task_id), Ok(None))
        {
            return;
        }
        // Not known where it leads is no reason to let it go: the next look asks again.
        let Ok(at) = self.at_step(&task, "enter") else {
            return;
        };
        let leads = at.and_then(|at| follow(&at.step, COMBINED).ok().map(|to| (at, to)));
        // None where the person moved it by hand meanwhile.
        if let Some((at, to)) = leads {
            let mut chain = Chain::new(Cause::event(format!("finish:{task_id}"), BY_COMBINED));
            let mut told = format!(
                "The person finished the item, and its work did not go in: {}. The two versions were combined since, so \
                 that newer work is in the item's branch now. Nobody has read the combined work yet, and nothing of it \
                 is in the project.",
                row["why"].as_str().unwrap_or("")
            );
            let check = self.last_check(task_id);
            if check["state"] == COMMAND_FAILED && check["current"] == json!(true) {
                told.push_str(&format!("\n\n{}", told_of(&check)));
                chain.told_check = true;
            }
            chain.command = Some(told);
            match self.flow_enter(&at, &to, COMBINED, &mut chain) {
                Ok(true) => return self.flow_chain(task_id, "enter", chain),
                // It waits for room there, and the workflow's own wait keeps that.
                Ok(false) => {}
                Err(why) => self.flow_flag(&at, &mut chain, &why),
            }
        }
        let _ = self.db(|c| row_goes(c, task_id));
        self.line_changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::finish_line::tests::place;

    #[test]
    fn an_item_whose_workflow_cannot_be_read_now_is_still_to_be_moved() {
        let p = place("combined-unread", false);
        let t = p.task("a.txt", "one's\n");
        let sha = p.e.row("tasks", t).unwrap()["workflow_sha"].clone();
        let reads = |sha: &str| {
            p.e.db(|c| {
                db::exec(
                    c,
                    "UPDATE tasks SET workflow_sha = ?1 WHERE id = ?2",
                    params![sha, t],
                )
            })
            .unwrap();
            p.e.combined_goes(t);
            p.e.finish_row(t).is_some()
        };
        p.e.db(|c| {
            db::exec(
                c,
                "INSERT INTO finish_line (task_id, project_id, pos, since, run, state, kind, seen, choices) \
                 VALUES (?1, ?2, 1, 1, 1, 'combines', ?3, '', '')",
                params![t, p.project, finish_combine::FOLLOWED],
            )
        })
        .unwrap();
        assert!(reads("not there"), "it keeps its place");
        // Read again, its step names no `combined`: there is nothing to follow, and that is known.
        assert!(!reads(sha.as_str().unwrap()));
    }
}
