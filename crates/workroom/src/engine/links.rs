//! Links between tasks, in any projects: one task `blocks` another, `relates` to it, or `uses` what it makes.
//! One more is made with a task and by nobody: a task has `begun` from an earlier message of another (`begun_from.rs`).
//!
//! A link is a record the program keeps, not an agent's words: the page and the API show it, and a task's workflow
//! can hang a list on `unblocked`, which runs once every task that blocks it has ended (`actions::blocked`). Only
//! `blocks` changes what happens; `relates` and `uses` are for reading. A link that would make a task wait on
//! itself through others is refused.
//!
//! A `blocks` link can also carry that the blocked task starts by itself once the other is finished (`starts`, asked for
//! with `after`): `starts_after.rs`.

use serde_json::{json, Value};

use super::*;

/// How many links one task may have, in both directions.
pub const MAX_LINKS: i64 = 50;

/// What a task's page sends for a new link (the kinds stored are `blocks`, `relates` and `uses`: `from_task`
/// blocks, relates to, or uses `to_task`), from that task's side: the stored kind, and whether the task is its
/// `from_task`.
fn from_side(word: &str) -> Option<(&'static str, bool)> {
    Some(match word {
        "blocks" => ("blocks", true),
        "blocked_by" | "after" => ("blocks", false),
        "relates" => ("relates", true),
        "uses" => ("uses", true),
        "used_by" => ("uses", false),
        _ => return None,
    })
}

/// A link from one task's side, in the words the page shows.
fn seen_from(kind: &str, from_here: bool) -> &'static str {
    match (kind, from_here) {
        ("blocks", true) => "blocks",
        ("blocks", false) => "blocked_by",
        ("uses", true) => "uses",
        ("uses", false) => "used_by",
        ("begun", true) => "gone_on_in",
        ("begun", false) => "goes_on",
        _ => "relates",
    }
}

impl Engine {
    /// The links of a task that is being made: all of them or none. `starts`: it starts by itself after them, else they
    /// only block it. The entry that records the task (`task.create`) names them.
    pub(super) fn links_of_new_task(
        &self,
        task_id: i64,
        after: &[i64],
        starts: bool,
        by: &str,
    ) -> R<()> {
        if after.is_empty() {
            return Ok(());
        }
        let person = self.person_for(by, "", task_id);
        self.db(|c| {
            let tx = db::write_tx(c)?;
            for other in after {
                let id = new_number(&tx, "links")?;
                db::exec(
                    &tx,
                    "INSERT INTO links (id, from_task, to_task, kind, starts, by, ts, person_id) VALUES (?1, ?2, ?3, 'blocks', ?4, ?5, ?6, ?7)",
                    params![id, other, task_id, starts, by, now(), person],
                )?;
            }
            tx.commit().map_err(|e| format!("database: {e}"))
        })
    }

    /// A task that can be linked: one that is there (a side question is no task), is not a quick chat, and was not discarded.
    fn linkable(&self, task_id: i64) -> R<rows::Task> {
        let task = self.task(task_id)?;
        if task.side_of != 0 {
            return Err(not_found("task", task_id));
        }
        if self.is_chat(task_id) {
            return Err(no(400, "a quick chat has no links: make it a task first"));
        }
        if task.state == TaskState::Discarded.as_str() {
            return Err(no(409, format!("task {task_id} was discarded")));
        }
        self.not_an_attempt(task_id, "linked")?;
        Ok(task)
    }

    /// Whether `from` reaches `to` along links of kind `blocks`.
    fn blocks_reach(&self, from: i64, to: i64) -> R<bool> {
        let edges = self.db(|c| {
            db::rows(
                c,
                "SELECT from_task, to_task FROM links WHERE kind = 'blocks'",
                [],
            )
        })?;
        let mut next: HashMap<i64, Vec<i64>> = HashMap::new();
        for e in edges {
            next.entry(e["from_task"].as_i64().unwrap_or(0))
                .or_default()
                .push(e["to_task"].as_i64().unwrap_or(0));
        }
        let (mut seen, mut todo) = (HashSet::new(), vec![from]);
        while let Some(at) = todo.pop() {
            if at == to {
                return Ok(true);
            }
            if seen.insert(at) {
                todo.extend(next.get(&at).cloned().unwrap_or_default());
            }
        }
        Ok(false)
    }

    /// The links of a task, each from its side (`as`: blocks, blocked_by, relates, uses, used_by), with the task at
    /// the other end: its title, state, project, and whether it has ended. `blocked` is whether a task that blocks
    /// this one has not ended.
    pub fn task_links(&self, task_id: i64) -> R<Value> {
        self.task(task_id)?;
        let rows = self.db(|c| {
            db::rows(
                c,
                "SELECT l.id, l.from_task, l.to_task, l.kind, l.starts, l.by, l.ts, t.id AS other, t.title, t.state, t.step, \
                 t.workflow_sha, t.project_id, p.name AS project FROM links l \
                 JOIN tasks t ON t.id = CASE WHEN l.from_task = ?1 THEN l.to_task ELSE l.from_task END \
                 LEFT JOIN projects p ON p.id = t.project_id \
                 WHERE (l.from_task = ?1 OR l.to_task = ?1) AND t.state != 'discarded' ORDER BY l.id",
                params![task_id],
            )
        })?;
        let mut blocked = false;
        let links: Vec<Value> = rows
            .into_iter()
            .map(|r| {
                let from_here = r["from_task"].as_i64() == Some(task_id);
                let kind = r["kind"].as_str().unwrap_or("");
                let ended = self.has_ended(&r);
                let seen = seen_from(kind, from_here);
                if seen == "blocked_by" && !ended {
                    blocked = true;
                }
                json!({
                    "id": r["id"], "as": seen, "kind": kind, "by": r["by"], "ts": r["ts"], "starts": r["starts"] == json!(1),
                    "task": {"id": r["other"], "title": r["title"], "state": r["state"], "step": r["step"],
                             "project_id": r["project_id"], "project": r["project"], "ended": ended},
                })
            })
            .collect();
        Ok(
            json!({"links": links, "blocked": blocked, "kinds": ["blocks", "blocked_by", "after", "relates", "uses", "used_by"]}),
        )
    }

    /// Link a task to another (`{"task": N, "as": "blocks"}`, from this task's side). Refused: a task linked to
    /// itself, the same link twice, a quick chat or a discarded task, more than [`MAX_LINKS`] on either task, and a
    /// `blocks` that would close a loop (a task that would wait on itself). `after` is `blocked_by` with which this
    /// task, not started yet, starts by itself once the other, of the same project, is finished; a `blocked_by` that is
    /// there already is made one.
    pub fn add_link(&self, task_id: i64, body: &Value, by: &str) -> R<Value> {
        let word = body["as"].as_str().unwrap_or("");
        let Some((kind, from_here)) = from_side(word) else {
            return Err(no(
                400,
                "as is blocks, blocked_by, after, relates, uses or used_by: what this task is to the other",
            ));
        };
        let Some(other) = body["task"].as_i64() else {
            return Err(no(400, "task is the number of the other task"));
        };
        let starts = word == "after";
        if other == task_id {
            return Err(no(400, "a task is not linked to itself"));
        }
        let here = self.linkable(task_id)?;
        let there = self.linkable(other)?;
        // Organizations are kept apart: a link would show each the other's task.
        if !self.same_org(task_id, other)? {
            return Err(no(
                409,
                "the two tasks are in different organizations, which are kept apart: link tasks of one organization",
            ));
        }
        if starts {
            if here.project_id != there.project_id {
                return Err(no(
                    409,
                    "a task starts by itself only after tasks of its own project: link it as blocked_by instead",
                ));
            }
            if here.state != TaskState::New.as_str() || self.in_line(task_id) {
                return Err(no(
                    409,
                    "this task has started already, so it cannot wait to start: link it as blocked_by instead",
                ));
            }
        }
        let (from, to) = if from_here {
            (task_id, other)
        } else {
            (other, task_id)
        };
        let same = self.db(|c| {
            db::one(
                c,
                "SELECT id, starts FROM links WHERE kind = ?3 AND ((from_task = ?1 AND to_task = ?2) \
                 OR (?3 = 'relates' AND from_task = ?2 AND to_task = ?1))",
                params![from, to, kind],
            )
        })?;
        let same = match same {
            Some(l) if starts && l["starts"] != json!(1) => l["id"].as_i64(),
            Some(_) => return Err(no(409, "these two tasks already have that link")),
            None => None,
        };
        if same.is_none() {
            self.link_room(task_id)?;
            self.link_room(other)?;
        }
        if kind == "blocks" && self.blocks_reach(to, from)? {
            return Err(no(
                409,
                format!(
                    "“{}” already waits, through the tasks it blocks, on “{}”: this link would make each wait on the other",
                    if from_here { &there.title } else { &here.title },
                    if from_here { &here.title } else { &there.title },
                ),
            ));
        }
        let ts = now();
        let person = self.person_for(by, "", task_id);
        let id = self.db(|c| match same {
            Some(id) => {
                db::exec(c, "UPDATE links SET starts = 1 WHERE id = ?1", params![id]).map(|_| id)
            }
            None => {
                let id = new_number(c, "links")?;
                db::exec(
                    c,
                    "INSERT INTO links (id, from_task, to_task, kind, starts, by, ts, person_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![id, from, to, kind, starts, by, ts, person],
                )?;
                Ok(id)
            }
        })?;
        let mut detail = json!({"link": id, "from": from, "to": to, "kind": kind});
        if starts {
            detail["starts"] = json!(true);
        }
        if let Err(e) = self.rec(by, "link.add", &subject(task_id), detail) {
            // A link that is not in the record is not made.
            let undo = match same {
                Some(_) => "UPDATE links SET starts = 0 WHERE id = ?1",
                None => "DELETE FROM links WHERE id = ?1",
            };
            let undo = move |c: &Connection| db::exec(c, undo, params![id]);
            return Err(self.link_as_it_was(e, (id, from, to), undo));
        }
        for t in [from, to] {
            self.emit(t, 0, "state", json!({"links": id}));
        }
        // A blocker that has ended already: the task it blocks may be due its `unblocked` now, or its start.
        if kind == "blocks" {
            self.unblocked_soon(to);
            self.after_soon();
        }
        Ok(json!({"ok": true, "id": id, "from": from, "to": to, "kind": kind}))
    }

    /// The record refused a change of a link, for the reason `e`: `undo` takes it back. Then the pages read the links again,
    /// and what waits on them is looked at again. Gives what is told.
    fn link_as_it_was(
        &self,
        e: String,
        (id, from, to): (i64, i64, i64),
        undo: impl Fn(&Connection) -> Result<usize, String> + Send + 'static,
    ) -> Refusal {
        let undone = self.save_soon(
            &format!("that a link of task {from} is as it was"),
            undo,
            move |eng| {
                for t in [from, to] {
                    eng.emit(t, 0, "state", json!({"links": id}));
                }
                eng.unblocked_soon(to);
                eng.after_soon();
            },
        );
        saved::not_in_the_record(e, undone)
    }

    /// One task may be linked once more.
    pub(super) fn link_room(&self, task_id: i64) -> R<()> {
        let n = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT COUNT(*) AS n FROM links WHERE from_task = ?1 OR to_task = ?1",
                    params![task_id],
                )
            })?
            .map_or(0, |r| r["n"].as_i64().unwrap_or(0));
        if n >= MAX_LINKS {
            return Err(no(
                409,
                format!("task {task_id} has {MAX_LINKS} links, the most a task may have"),
            ));
        }
        Ok(())
    }

    /// Remove a link. A task that waited only on the blocker taken away may be due its `unblocked` now.
    pub fn remove_link(&self, link_id: i64, by: &str) -> R<Value> {
        let Some(l) =
            self.db(|c| db::one(c, "SELECT * FROM links WHERE id = ?1", params![link_id]))?
        else {
            return Err(not_found("link", link_id));
        };
        let (from, to) = (
            l["from_task"].as_i64().unwrap_or(0),
            l["to_task"].as_i64().unwrap_or(0),
        );
        self.db(|c| db::exec(c, "DELETE FROM links WHERE id = ?1", params![link_id]).map(|_| ()))?;
        let detail = json!({"link": link_id, "from": from, "to": to, "kind": l["kind"]});
        if let Err(e) = self.rec(by, "link.remove", &subject(from), detail) {
            // A link's number is given to no other link while Workroom lives on (`new_number`), so the
            // number is free here and the link goes back under it.
            let put_back = move |c: &Connection| {
                db::exec(
                    c,
                    "INSERT INTO links (id, from_task, to_task, kind, starts, by, ts, person_id) VALUES \
                     ((SELECT ?1 WHERE NOT EXISTS (SELECT 1 FROM links WHERE id = ?1)), ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![link_id, from, to, l["kind"].as_str().unwrap_or(""), l["starts"].as_i64().unwrap_or(0), l["by"].as_str().unwrap_or(""), l["ts"].as_i64().unwrap_or(0), people::of(&l)],
                )
            };
            return Err(self.link_as_it_was(e, (link_id, from, to), put_back));
        }
        for t in [from, to] {
            self.emit(t, 0, "state", json!({"links": link_id}));
        }
        if l["kind"] == "blocks" {
            self.unblocked_soon(to);
            self.after_soon();
        }
        Ok(json!({"ok": true}))
    }

    /// Every link between tasks that are not discarded, for the page's state: each `blocks` link says whether its
    /// blocker has ended (`ended`), so the page can say what is blocked without asking per task.
    pub(super) fn state_links(&self) -> Value {
        let rows = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT l.id, l.from_task, l.to_task, l.kind, f.state, f.step, f.workflow_sha FROM links l \
                     JOIN tasks f ON f.id = l.from_task JOIN tasks t ON t.id = l.to_task \
                     WHERE f.state != 'discarded' AND t.state != 'discarded' ORDER BY l.id",
                    [],
                )
            })
            .unwrap_or_default();
        json!(rows
            .into_iter()
            .map(|r| {
                let mut v = json!({"id": r["id"], "from": r["from_task"], "to": r["to_task"], "kind": r["kind"]});
                if r["kind"] == "blocks" {
                    v["ended"] = json!(self.has_ended(&r));
                }
                v
            })
            .collect::<Vec<_>>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tests::engine_in;

    const A_TASK: &str =
        "INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (?1, 't', 'p', 'idle', 1)";

    /// An engine of its own with a project and two tasks of it, as `saved.rs` makes its two.
    fn two_tasks(dir: &testdir::TestDir) -> (Arc<Engine>, i64, i64, i64) {
        let folder = dir.join("p").to_string_lossy().into_owned();
        std::fs::create_dir(&folder).unwrap();
        let eng = engine_in(dir, &format!("[hooks.post]\nproject = \"{folder}\"\n"));
        let (project, one, two) = eng
            .db(|c| {
                let project = project_folder::for_a_test(c, "one", &folder)?;
                let one = db::insert(c, A_TASK, params![project])?;
                Ok((project, one, db::insert(c, A_TASK, params![project])?))
            })
            .unwrap();
        (eng, project, one, two)
    }

    /// A task of the project, and its number.
    fn another(eng: &Engine, project: i64) -> i64 {
        eng.db(|c| db::insert(c, A_TASK, params![project])).unwrap()
    }

    /// A link of two tasks as the page asks for it, and its number.
    fn linked(eng: &Engine, from: i64, to: i64) -> i64 {
        eng.add_link(from, &json!({"task": to, "as": "relates"}), "person")
            .unwrap()["id"]
            .as_i64()
            .unwrap()
    }

    /// The numbers of the links in the table.
    fn ids(eng: &Engine) -> Vec<i64> {
        eng.db(|c| db::rows(c, "SELECT id FROM links", []))
            .unwrap()
            .iter()
            .map(|r| r["id"].as_i64().unwrap())
            .collect()
    }

    /// A link's number is given to no other link while Workroom lives on, also where its link went.
    #[test]
    fn a_removed_links_number_is_given_to_no_other_link() {
        let dir = testdir::TestDir::new("wr", "links-number");
        let (eng, project, one, two) = two_tasks(&dir);
        let first = linked(&eng, one, two);
        eng.remove_link(first, "person").unwrap();
        // Two other tasks and a link of theirs, made after: a page a few seconds old reaches no such link.
        let second = linked(&eng, another(&eng, project), another(&eng, project));
        let why = eng.remove_link(first, "person").unwrap_err().text;
        assert!(why.contains(&format!("no link {first}")), "{why}");
        assert_ne!(second, first);
    }

    /// Each link of a new task has a number of its own, and one made after they all went has one too.
    #[test]
    fn a_new_tasks_links_have_numbers_of_their_own() {
        let dir = testdir::TestDir::new("wr", "links-new");
        let (eng, project, one, two) = two_tasks(&dir);
        eng.links_of_new_task(another(&eng, project), &[one, two], false, "person")
            .unwrap();
        let given = ids(&eng);
        assert_eq!(given.len(), 2);
        assert_ne!(given[0], given[1]);
        for id in &given {
            eng.remove_link(*id, "person").unwrap();
        }
        // Another task's links, made by the same way after all of theirs went: no number given before comes again.
        eng.links_of_new_task(another(&eng, project), &[one, two], false, "person")
            .unwrap();
        let again = ids(&eng);
        assert_eq!(again.len(), 2);
        for id in &again {
            assert!(!given.contains(id), "{id} was given before");
        }
    }

    /// A link of a task that begun from an earlier message has its number the same way.
    #[test]
    fn a_link_of_a_task_that_begun_from_one_has_a_number_of_its_own() {
        let dir = testdir::TestDir::new("wr", "links-begun");
        let (eng, project, one, two) = two_tasks(&dir);
        let from = || begun_from::FromMessage {
            task: eng.task(one).unwrap(),
            message: 1,
            data: json!({}),
            nth: 1,
            into: None,
            turn: 0,
            before: 0,
            nothing_before: true,
            commit: String::new(),
        };
        eng.keep_begun_from(two, Some(&from())).unwrap();
        let begun = ids(&eng);
        assert_eq!(begun.len(), 1);
        eng.remove_link(begun[0], "person").unwrap();
        // Another task begun from the same message: its link's number is not the one that went.
        eng.keep_begun_from(another(&eng, project), Some(&from()))
            .unwrap();
        let again = ids(&eng);
        assert_eq!(again.len(), 1);
        assert_ne!(again[0], begun[0]);
    }

    /// Numbers asked for at the same time, each of its own thread: all of them different.
    #[test]
    fn numbers_asked_for_at_once_are_all_different() {
        let given = std::sync::Mutex::new(Vec::new());
        let start = std::sync::Barrier::new(8);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    let c = rusqlite::Connection::open_in_memory().unwrap();
                    c.execute("CREATE TABLE links (id INTEGER PRIMARY KEY)", [])
                        .unwrap();
                    // Every thread asks only once all are there, so that they ask at once.
                    start.wait();
                    let own: Vec<i64> =
                        (0..200).map(|_| new_number(&c, "links").unwrap()).collect();
                    given.lock().unwrap().extend(own);
                });
            }
        });
        assert_eq!(given.lock().unwrap().len(), 1600);
        let all: std::collections::HashSet<i64> = given.lock().unwrap().iter().copied().collect();
        assert_eq!(all.len(), 1600);
    }
}
