//! A task that changes other projects too: an app and the login it uses, in one piece of work.
//!
//! **A part is a row of its own.** The task's work in another project is a row of `tasks` in that project, with `part_of`,
//! the task it belongs to. So its work copy, its branch, its commits and its check are what any task's are there, by that
//! project's own settings. It has no agent, no conversation and no turns: the task's agent works in it. It is no task a
//! person sees: `db::SEEN_TASKS` leaves it out of every list, and a request that names it finds nothing
//! (`Engine::no_side_as_task`).
//!
//! **Only a person gives a task a part**, when they make it, and only in a project they chose for that before
//! (`together.rs`). That project must take new work and offer the task's agent.
//!
//! **Nothing goes in by halves.** One Finish takes the task and all its parts (`finish_parts.rs`), and one Update brings
//! each up to date (`parts_update.rs`). What takes the task's own project alone is refused: a push and the undoing of a
//! keep ([`Engine::not_with_parts`]), and any Finish of an earlier Workroom, by the database (`db/together.rs`).
//! Discarding the task discards its parts (`tasks.rs`).
//!
//! Area: Project setup.

use super::*;

impl Engine {
    /// The other projects a new task changes too, checked: `also` of the request, a list of numbers or null.
    pub(super) fn also_of_new_task(
        &self,
        project_id: i64,
        also: &Value,
        agent: &AgentEntry,
        by_person: bool,
    ) -> R<Vec<i64>> {
        if also.is_null() {
            return Ok(Vec::new());
        }
        let mut asked = also
            .as_array()
            .and_then(|list| list.iter().map(Value::as_i64).collect::<Option<Vec<_>>>())
            .ok_or_else(|| no(400, "also: a list of the numbers of projects"))?;
        asked.sort_unstable();
        asked.dedup();
        if asked.is_empty() {
            return Ok(asked);
        }
        if !by_person {
            return Err(no(
                409,
                "only a person has a task change other projects too. Leave also out",
            ));
        }
        let may = self.may_also_change(project_id)?;
        for id in &asked {
            let Some(other) = may.iter().find(|p| p.id == *id) else {
                return Err(no(
                    409,
                    format!(
                        "this project's tasks may not change project {id}: allow that in the project's settings first"
                    ),
                ));
            };
            if let Some(why) = self.project_held(*id, 0) {
                return Err(no(409, why));
            }
            self.other_allows(other, agent)?;
        }
        Ok(asked)
    }

    /// The rows of a new task's parts. They go with the task's row (`db/together.rs`).
    pub(super) fn make_parts(&self, task_id: i64, also: &[i64]) -> R<()> {
        if also.is_empty() {
            return Ok(());
        }
        self.db(|c| {
            let tx = db::write_tx(c)?;
            for project in also {
                db::insert(
                    &tx,
                    "INSERT INTO tasks (project_id, title, prompt, state, org, org_name, workflow, person_id, made_by_id, part_of, \
                     created_ts) \
                     SELECT ?2, title, '', 'new', org, org_name, ?3, person_id, made_by_id, id, created_ts FROM tasks WHERE id = ?1",
                    params![task_id, project, crate::workflows::BUILTIN],
                )?;
            }
            tx.commit().map_err(|e| format!("database: {e}"))
        })
    }

    /// The tasks that change other projects too, for the lists of tasks.
    pub(super) fn tasks_with_parts(&self) -> HashSet<i64> {
        let of = "SELECT DISTINCT part_of FROM tasks WHERE part_of != 0 AND state != 'discarded'";
        let rows = self.db(|c| db::rows(c, of, [])).unwrap_or_default();
        rows.iter().filter_map(|r| r["part_of"].as_i64()).collect()
    }

    /// The row whose files are meant by a request about a task that names a project: the task's own, or its part there.
    pub fn work_there(&self, task_id: i64, project: Option<&str>) -> R<i64> {
        let Some(project) = project.filter(|p| !p.is_empty()) else {
            return Ok(task_id);
        };
        let parts = self.parts_of(task_id)?;
        let there = project.parse::<i64>().unwrap_or(0);
        let part = parts.iter().find(|p| p["project_id"] == there);
        part.and_then(|p| p["id"].as_i64())
            .ok_or_else(|| no(404, "the task changes no such project"))
    }

    /// The other projects a task changes too, as the page is told: their numbers and names. One that went to another
    /// organization since has no name here.
    pub(super) fn parts_view(&self, task_id: i64) -> R<Vec<Value>> {
        let parts = self.parts_of(task_id)?;
        if parts.is_empty() {
            return Ok(Vec::new());
        }
        let (own, at) = (self.task(task_id)?.project_id, self.placed()?);
        parts
            .iter()
            .map(|part| {
                let other = self.project(part["project_id"].as_i64().unwrap_or(0))?;
                let name = match together::one_org(&at, own, other.id) {
                    true => other.name.as_str(),
                    false => "",
                };
                Ok(json!({"project_id": other.id, "project": name}))
            })
            .collect()
    }

    /// Why nothing starts in a task for the sake of the other projects it changes: one is paused or archived, or this
    /// project's tasks may not change it any more.
    pub(super) fn parts_held(&self, task: &rows::Task) -> Option<String> {
        let parts = match self.parts_of(together::whose_parts(task)) {
            Ok(parts) if parts.is_empty() => return None,
            Ok(parts) => parts,
            Err(e) => return Some(e.text),
        };
        let may = match self.may_also_change(task.project_id) {
            Ok(may) => may,
            Err(e) => return Some(e.text),
        };
        parts.iter().find_map(|part| {
            let id = part["project_id"].as_i64().unwrap_or(0);
            if may.iter().any(|p| p.id == id) {
                return self.project_held(id, 0);
            }
            Some(
                "this task changes another project too, which this project's tasks may not change now: it is archived, or \
                 the project's settings don't allow it any more"
                    .to_string(),
            )
        })
    }

    /// Refuse, saying `not_done`, where one of the projects `others` may not be changed by this one's tasks any more.
    pub(super) fn still_allowed<'a>(
        &self,
        project_id: i64,
        others: impl Iterator<Item = &'a Value>,
        not_done: &str,
    ) -> R<()> {
        let mut others = others.peekable();
        if others.peek().is_none() {
            return Ok(());
        }
        let may = self.may_also_change(project_id)?;
        match others.find(|other| may.iter().all(|p| other["id"] != p.id)) {
            Some(other) => {
                let name = other["name"].as_str().unwrap_or("");
                Err(no(
                    409,
                    format!(
                        "{not_done}: this project's tasks may not change the project {name:?} any more. It is archived, \
                         or this project's settings don't allow it."
                    ),
                ))
            }
            None => Ok(()),
        }
    }

    /// Refuse what would take the task's own project alone. `what`: what was asked for, to follow "Not".
    pub(super) fn not_with_parts(&self, task_id: i64, what: &str) -> R<()> {
        if self.parts_of(task_id)?.is_empty() {
            return Ok(());
        }
        Err(no(
            409,
            format!(
                "Not {what}: this task changes other projects too, and this version of Workroom can't take them \
                 together yet."
            ),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::finish_line::tests::{place, Place};

    /// Another project, which this one's tasks may change too.
    fn linked(p: &Place, name: &str) -> i64 {
        let folder = p.dir.join(name);
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("a.txt"), "one\n").unwrap();
        let id =
            p.e.db(|c| project_folder::for_a_test(c, name, &folder.to_string_lossy()))
                .unwrap();
        let mut all: Vec<i64> =
            p.e.may_also_change(p.project)
                .unwrap()
                .iter()
                .map(|o| o.id)
                .collect();
        all.push(id);
        p.e.set_together(p.project, &json!({ "projects": all }))
            .unwrap();
        id
    }

    fn refused<T>(said: R<T>, status: u16, with: &str) {
        let e = said.err().unwrap_or_else(|| panic!("not refused: {with}"));
        // The text can hold an account's name, so what was looked for is named, and not the text.
        assert_eq!(e.status, status, "the refusal with {with:?}");
        assert!(e.text.contains(with), "no {with:?} in the refusal");
    }

    fn part_rows(p: &Place) -> Vec<Value> {
        let all = "SELECT id, project_id, part_of, state FROM tasks WHERE part_of != 0 ORDER BY id";
        p.e.db(|c| db::rows(c, all, [])).unwrap()
    }

    #[test]
    fn a_part_is_a_row_of_its_own_that_nobody_reaches_by_its_number() {
        let p = place("parts-rows", false);
        let (docs, login) = (linked(&p, "docs"), linked(&p, "login"));
        let task = p.task("a.txt", "two\n");
        let listed = p.e.tasks_standing(None, true).unwrap();
        p.e.make_parts(task, &[docs, login]).unwrap();
        assert_eq!(p.e.tasks_standing(None, true).unwrap(), listed);
        let rows = part_rows(&p);
        assert_eq!(rows.len(), 2);
        assert!(rows
            .iter()
            .all(|r| r["part_of"] == task && r["state"] == "new"));
        assert_eq!(
            p.e.task_view(task).unwrap()["task"]["also"],
            json!([{"project_id": docs, "project": "docs"}, {"project_id": login, "project": "login"}])
        );
        let part = rows[0]["id"].as_i64().unwrap();
        refused(p.e.no_side_as_task(&part.to_string()), 404, "task");
        refused(p.e.discard(part), 404, "task");
        refused(p.e.lead_reads(docs, part), 404, "task");
    }

    #[test]
    fn it_is_not_taken_by_halves_and_its_parts_go_with_it() {
        let p = place("parts-halves", false);
        let docs = linked(&p, "docs");
        let task = p.task("a.txt", "two\n");
        p.e.make_parts(task, &[docs]).unwrap();
        let row = p.e.row("tasks", task).unwrap();
        let head = worktree::head(Path::new(row["worktree"].as_str().unwrap())).unwrap();
        // Before its first turn it has no copy there, and so no work: this program's own folder is not looked at.
        assert!(p.e.parts_with_work(task).unwrap().is_empty());
        // What names no work in the other project is not what the person looked at, once there is some.
        refused(p.e.not_with_parts(task, "pushed"), 409, "Not pushed");
        for args in [&["init", "-q", "-b", "main"][..], &["add", "-A"]] {
            let mut git = std::process::Command::new("git");
            let ran = git.current_dir(p.dir.join("docs")).args(args).status();
            assert!(ran.unwrap().success());
        }
        worktree::commit_all(&p.dir.join("docs"), "first", "test").unwrap();
        p.e.parts_worktrees(task, "person").unwrap();
        let part = part_rows(&p)[0]["id"].as_i64().unwrap();
        let there = p.e.row("tasks", part).unwrap()["worktree"].clone();
        let there = PathBuf::from(there.as_str().unwrap());
        assert!(there.starts_with(p.dir.path()), "{}", there.display());
        std::fs::write(there.join("d.txt"), "new\n").unwrap();
        worktree::commit_all(&there, "there", "test").unwrap();
        refused(
            p.e.merge(task, Some(&head), None, ""),
            409,
            "not the one you",
        );
        assert!(!p.dir.join("docs").join("d.txt").exists());
        // A copy that is gone is said, and not taken for one without work.
        let away = p.dir.join("away");
        std::fs::rename(&there, &away).unwrap();
        refused(p.e.parts_with_work(task), 409, "is not there");
        std::fs::rename(&away, &there).unwrap();
        p.e.discard(task).unwrap();
        assert_eq!(part_rows(&p)[0]["state"], "discarded");
        assert_eq!(p.e.parts_view(task).unwrap(), [Value::Null; 0]);
    }

    #[test]
    fn only_a_person_asks_for_one_and_only_in_a_project_that_takes_it() {
        let p = place("parts-asked", false);
        let docs = linked(&p, "docs");
        let agent = p.e.agent_for(p.e.project(p.project).unwrap().folder());
        let ask = |also: Value, by_person: bool| {
            p.e.also_of_new_task(p.project, &also, &agent, by_person)
        };
        assert_eq!(ask(Value::Null, false).unwrap(), [0; 0]);
        assert_eq!(ask(json!([]), true).unwrap(), [0; 0]);
        assert_eq!(ask(json!([docs, docs]), true).unwrap(), [docs]);
        refused(ask(json!([docs]), false), 409, "only a person");
        refused(ask(json!("docs"), true), 400, "a list of the numbers");
        refused(ask(json!([docs, p.project]), true), 409, "may not change");
        refused(ask(json!([99]), true), 409, "may not change project 99");
        // The other way round nobody chose.
        refused(
            p.e.also_of_new_task(docs, &json!([p.project]), &agent, true),
            409,
            "may not change",
        );
        let set = |sql: &str| p.e.db(|c| db::exec(c, sql, params![docs])).unwrap();
        set("UPDATE projects SET paused_ts = 1 WHERE id = ?1");
        refused(ask(json!([docs]), true), 409, "is paused");
        set("UPDATE projects SET paused_ts = 0 WHERE id = ?1");
        // An account the other project does not offer.
        let mut elsewhere = agent.clone();
        elsewhere.id = "lent".into();
        refused(
            p.e.also_of_new_task(p.project, &json!([docs]), &elsewhere, true),
            409,
            "can't work in the project \"docs\"",
        );
    }
}
