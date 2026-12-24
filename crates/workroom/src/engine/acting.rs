//! For whom this thread acts: the person or event that set off what it is doing, which every entry it writes to the
//! record names (`Engine::entry`), whichever part of the engine writes it; and which person that is (`crate::people`).

use std::cell::RefCell;

use rusqlite::params;

use super::Engine;
use crate::{db, people, uid};

thread_local! {
    /// The person or event that set off the list of actions this thread is carrying out, while it does.
    static ACTING_FOR: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Who or what set off the workflow's run that this thread is carrying out, when it is carrying one out. Every
/// entry the run writes to the record names it (`Engine::entry`), whichever part of the engine writes the
/// entry: the start of a task, a prompt sent, a prompt file kept.
pub(super) fn acting_for() -> Option<String> {
    ACTING_FOR.with(|p| p.borrow().clone())
}

/// Run `f` with `principal` as who set off what it writes to the record, as a workflow's run does: a turn that a
/// message between agents started names that message (`message:N`).
pub(super) fn with_principal<T>(principal: &str, f: impl FnOnce() -> T) -> T {
    let outer = ACTING_FOR.with(|p| p.replace(Some(principal.to_string())));
    let out = f();
    ACTING_FOR.with(|p| *p.borrow_mut() = outer);
    out
}

impl Engine {
    /// Which person a step or a row on a task is kept with: the one who does it, when `actor` or what set it off
    /// (`principal`) is a person, and else the one whose task it is, for whom it runs. Empty when nobody knows: a step
    /// from before people were kept that goes on now, or one that is on no task and nobody's.
    pub(super) fn person_for(&self, actor: &str, principal: &str, task_id: i64) -> String {
        if actor == "person" || principal == "person" {
            return people::at_hand();
        }
        self.person_of_task(task_id)
    }

    /// What the database knows of this person. Asked of every request with a sign-in, so it is read beside whatever waits
    /// to write. An error: it could not be read just now, which says nothing of the person.
    pub fn person_standing(&self, id: &str) -> Result<people::Standing, String> {
        crate::page_reads::reading(|| self.db(|c| people::standing(c, id))).map_err(|e| e.text)
    }

    /// The id that the task, the project or the Workroom an entry is about has on every computer (`crate::uid`).
    pub(super) fn uid_of_subject(&self, subject: &str) -> Option<String> {
        if subject == uid::WORKROOM {
            return self.db(uid::own).ok()?;
        }
        let (kind, number) = subject.split_once('/')?;
        let sql = match kind {
            "task" => "SELECT uid FROM tasks WHERE id = ?1",
            "project" => "SELECT uid FROM projects WHERE id = ?1",
            _ => return None,
        };
        let id: i64 = number.parse().ok()?;
        let row = self.db(|c| db::one(c, sql, params![id])).ok()??;
        row[uid::FIELD].as_str().map(str::to_string)
    }

    /// Whose task it is.
    pub(super) fn person_of_task(&self, task_id: i64) -> String {
        if task_id == 0 {
            return String::new();
        }
        self.db(|c| {
            db::one(
                c,
                "SELECT person_id FROM tasks WHERE id = ?1",
                params![task_id],
            )
        })
        .ok()
        .flatten()
        .map(|t| people::of(&t).to_string())
        .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::{json, Value};

    use super::*;
    use crate::engine::tests::engine_in;
    use crate::engine::{composer, new_task};
    use crate::project_folder;

    /// An engine with a project, and a second person beside the one who runs the computer.
    fn two_people(dir: &std::path::Path) -> (Arc<Engine>, i64, String, String) {
        let eng = engine_in(dir, "");
        let folder = dir.join("shop");
        std::fs::create_dir_all(&folder).unwrap();
        let project = eng
            .db(|c| project_folder::for_a_test(c, "shop", folder.to_str().unwrap()))
            .unwrap();
        let ada = eng.own_person.clone();
        let ben = eng.db(|c| people::make(c, None, false)).unwrap();
        (eng, project, ada, ben)
    }

    fn whose(eng: &Engine, table: &str, id: i64) -> String {
        people::of(&eng.row(table, id).unwrap()).to_string()
    }

    fn made_by(eng: &Engine, id: i64) -> String {
        let row = eng.row("tasks", id).unwrap();
        row["made_by_id"].as_str().unwrap().to_string()
    }

    /// The last entry of the record with this action: who acted, and the person.
    fn entry(eng: &Engine, action: &str) -> (String, String) {
        let all = eng.record_entries(None, Some(action), usize::MAX).unwrap();
        let entries = all["entries"].as_array().unwrap();
        let newest = entries.iter().max_by_key(|e| e["seq"].as_i64()).unwrap();
        (
            newest["actor"].as_str().unwrap().to_string(),
            newest["detail"][people::FIELD]
                .as_str()
                .unwrap_or("nobody")
                .to_string(),
        )
    }

    fn new_task(eng: &Engine, project: i64, actor: &str, made: Option<new_task::Made>) -> i64 {
        let body = json!({"project_id": project, "title": "t", "prompt": "p"});
        let task = eng.create_task_by(&body, actor, made).unwrap();
        task["id"].as_i64().unwrap()
    }

    #[test]
    fn a_new_task_is_the_persons_it_was_made_for_whatever_made_it() {
        let dir = testdir::TestDir::new("wr", "people-tasks");
        let (eng, project, ada, ben) = two_people(&dir);
        let made = |parent, for_task, principal| {
            Some(new_task::Made {
                parent,
                for_task,
                principal,
                source: "",
                by: "a test",
                hold: None,
            })
        };
        let bens = people::by(&ben, || new_task(&eng, project, "person", None));
        assert_eq!(
            (whose(&eng, "tasks", bens), made_by(&eng, bens)),
            (ben.clone(), ben.clone())
        );
        assert_eq!(entry(&eng, "task.create"), ("person".into(), ben.clone()));

        // What Ben's task makes is Ben's, also while Ada is at hand, and no person made it.
        for from in [made(bens, 0, "turn:1"), made(0, bens, "turn:1")] {
            let id = people::by(&ada, || new_task(&eng, project, "workroom", from));
            assert_eq!(
                (whose(&eng, "tasks", id), made_by(&eng, id).as_str()),
                (ben.clone(), "")
            );
            assert_eq!(entry(&eng, "task.create"), ("workroom".into(), ben.clone()));
        }
        // Ada pressed what made it: she did it, and the task stays with Ben's.
        let id = people::by(&ada, || {
            new_task(&eng, project, "workroom", made(bens, 0, "person"))
        });
        assert_eq!(
            (whose(&eng, "tasks", id), made_by(&eng, id)),
            (ben.clone(), ada.clone())
        );
        assert_eq!(entry(&eng, "task.create"), ("workroom".into(), ada.clone()));
        // A schedule's or a hook's by itself: the files are those of whoever runs the computer.
        let id = new_task(&eng, project, "hook:h", made(0, 0, "hook:h"));
        assert_eq!(
            (whose(&eng, "tasks", id), made_by(&eng, id).as_str()),
            (ada.clone(), "")
        );
        assert_eq!(entry(&eng, "task.create"), ("hook:h".into(), ada));
    }

    #[test]
    fn a_step_says_who_took_it_and_one_no_person_took_whose_task_it_is_about() {
        let dir = testdir::TestDir::new("wr", "people-steps");
        let (eng, project, ada, ben) = two_people(&dir);
        let task = people::by(&ben, || new_task(&eng, project, "person", None));
        let step = |actor: &str, detail: Value, about: &str| {
            eng.rec(actor, "task.archive", about, detail).unwrap();
            entry(&eng, "task.archive")
        };
        let its = format!("task/{task}");
        // Ada acts on Ben's task: it is her step.
        assert_eq!(
            people::by(&ada, || step("person", json!({}), &its)).1,
            ada.clone()
        );
        assert_eq!(
            people::by(&ada, || step(
                "workroom",
                json!({"principal": "person"}),
                &its
            ))
            .1,
            ada.clone()
        );
        assert_eq!(
            people::by(&ada, || step("workroom", json!({}), &its)).1,
            ben
        );
        assert_eq!(
            step("agent:claude", json!({"principal": "turn:1"}), &its).1,
            ben
        );
        assert_eq!(step("workroom", json!({}), "workroom").1, "nobody");

        // A task from before people were kept: nobody is made up for it.
        eng.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET person_id = '' WHERE id = ?1",
                params![task],
            )
        })
        .unwrap();
        assert_eq!(step("workroom", json!({}), &its).1, "nobody");
    }

    #[test]
    fn a_copy_put_back_is_kept_with_who_runs_the_computer_when_a_start_writes_it_down() {
        let dir = testdir::TestDir::new("wr", "people-put-back");
        let (eng, _, ada, _) = two_people(&dir);
        eng.db(|c| {
            db::exec(
                c,
                "INSERT INTO database_log (actor, action, detail) VALUES ('person', 'database.put_back', '{}')",
                [],
            )
        })
        .unwrap();
        eng.database_steps_to_record();
        assert_eq!(
            entry(&eng, "database.put_back"),
            ("person".to_string(), ada)
        );
    }

    #[test]
    fn a_message_that_waits_stays_its_writers_also_when_it_is_put_back() {
        let dir = testdir::TestDir::new("wr", "people-queue");
        let (eng, project, ada, ben) = two_people(&dir);
        let task = people::by(&ada, || new_task(&eng, project, "person", None));
        let id = people::by(&ben, || {
            eng.db(|c| composer::queue_message(c, task, "from Ben", "", false))
                .unwrap()
        });
        assert_eq!(whose(&eng, "queued", id), ben);
        // Taken out of the line and put back in it, it stays Ben's.
        people::by(&ada, || {
            let row = eng.db(|c| composer::take_queued(c, id)).unwrap().unwrap();
            eng.db(|c| composer::queued_back(c, &row)).unwrap();
        });
        assert_eq!(whose(&eng, "queued", id), ben);
    }
}
