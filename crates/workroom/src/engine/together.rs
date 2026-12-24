//! Projects whose tasks may change another project too: an app and the login it uses, a site and its documents.
//!
//! The person chooses them in a project's settings, each time in one direction ([`Engine::set_together`]). It is an answer
//! of the person's, like a shared folder (`shares.rs`), and not a setting: it is in no settings file. No agent, workflow or
//! schedule comes here.
//!
//! **A choice counts only while it holds.** Both projects are of one organization and neither is archived: that is asked
//! again each time it is used ([`Engine::may_also_change`]), and a project that goes to another organization takes none
//! along, in either direction (`placing.rs`, `leave_behind`).
//!
//! The page does not show it yet, and no task can be given a part but in a test ([`in_use`]).
//!
//! Area: Accounts and agents.

use super::*;

/// How many other projects one project's tasks may change.
const MOST: usize = 5;

/// Whether the page's API takes these requests. Not yet: no task can be given a part in another project. A test switches
/// them on; a release build cannot.
pub fn in_use() -> bool {
    test_hook!("WORKROOM_TEST_TOGETHER").is_some()
}

/// What such a request is told until then.
pub fn not_yet() -> Refusal {
    no(
        409,
        "A task that changes several projects can't be made yet: this version of Workroom has only a part of it.",
    )
}

/// Two projects of one organization. One that cannot be placed is in none.
pub(super) fn one_org(at: &placing::Placing, a: i64, b: i64) -> bool {
    at.of_project(a).is_some() && at.of_project(a) == at.of_project(b)
}

/// Whose parts in other projects a task works with: its own, and a side question those of the task it is about.
pub(super) fn whose_parts(task: &rows::Task) -> i64 {
    match task.side_of {
        0 => task.id,
        of => of,
    }
}

impl Engine {
    /// `POST /api/projects/ID/together` with `{"projects": [N, ...]}`: the other projects that this one's tasks may change
    /// too, all of them; an empty list for none.
    pub fn set_together(&self, project_id: i64, body: &Value) -> R<Value> {
        let project = self.can_be_together(project_id)?;
        let given = body["projects"]
            .as_array()
            .and_then(|list| list.iter().map(Value::as_i64).collect::<Option<Vec<_>>>())
            .ok_or_else(|| no(400, "projects: a list of the numbers of projects"))?;
        let mut also: Vec<i64> = Vec::new();
        for id in given {
            if !also.contains(&id) {
                also.push(id);
            }
        }
        if also.len() > MOST {
            return Err(no(
                400,
                format!("a task may change at most {MOST} other projects"),
            ));
        }
        if project.archived_ts != 0 && !also.is_empty() {
            return Err(no(409, "this project is archived"));
        }
        let at = self.placed()?;
        for id in &also {
            // One of another organization is told as one that is not there.
            let other = self.project(*id)?;
            if other.is_chats() || !one_org(&at, project_id, *id) {
                return Err(not_found("project", *id));
            }
            if *id == project_id {
                return Err(no(400, "a project's tasks change it in any case"));
            }
            if other.archived_ts != 0 {
                return Err(no(409, format!("{:?} is archived", other.name)));
            }
        }
        let changed = self.db(|c| {
            let tx = db::write_tx(c)?;
            let before = db::rows(
                &tx,
                "SELECT also_id FROM project_links WHERE project_id = ?1",
                params![project_id],
            )?;
            let before: Vec<i64> = before.iter().filter_map(|r| r["also_id"].as_i64()).collect();
            let mut changed = 0;
            for gone in before.iter().filter(|id| !also.contains(id)) {
                changed += db::exec(
                    &tx,
                    "DELETE FROM project_links WHERE project_id = ?1 AND also_id = ?2",
                    params![project_id, gone],
                )?;
            }
            for new in also.iter().filter(|id| !before.contains(id)) {
                changed += db::exec(
                    &tx,
                    "INSERT INTO project_links (project_id, also_id, person_id, created_ts) VALUES (?1, ?2, ?3, ?4)",
                    params![project_id, new, people::at_hand(), now()],
                )?;
            }
            tx.commit().map_err(|e| format!("database: {e}"))?;
            Ok(changed)
        })?;
        if changed > 0 {
            // By their numbers alone: this entry goes where the project goes, and the others' names stay where they are.
            self.happened(
                "person",
                "project.together",
                &format!("project/{project_id}"),
                json!({"project": project_id, "count": also.len(), "projects": also}),
            );
            self.emit(0, 0, "state", json!({ "project": project_id }));
        }
        self.together_view(project_id)
    }

    /// The project, which is not the quick chats'.
    fn can_be_together(&self, project_id: i64) -> R<rows::Project> {
        let project = self.project(project_id)?;
        if project.is_chats() {
            return Err(no(
                409,
                "quick chats are not a project to change with others",
            ));
        }
        Ok(project)
    }

    /// `GET /api/projects/ID/together`: the projects its tasks may change too, and those whose tasks may change it.
    pub fn together_view(&self, project_id: i64) -> R<Value> {
        self.can_be_together(project_id)?;
        let shown = |list: Vec<rows::Project>| -> Vec<Value> {
            list.iter()
                .map(|p| json!({"id": p.id, "name": p.name}))
                .collect()
        };
        Ok(json!({
            "projects": shown(self.may_also_change(project_id)?),
            "changed_from": shown(self.may_change_it(project_id)?),
        }))
    }

    /// For the page's state: each project's others that its tasks may change now, by number. None while this can't be used.
    pub(super) fn together_now(&self) -> R<Option<BTreeMap<i64, Vec<i64>>>> {
        if !in_use() {
            return Ok(None);
        }
        let linked = self.db(|c| {
            db::rows(
                c,
                "SELECT DISTINCT project_id FROM project_links ORDER BY project_id",
                [],
            )
        })?;
        let mut now = BTreeMap::new();
        for link in linked {
            let id = link["project_id"].as_i64().unwrap_or(0);
            let others = self.may_also_change(id)?;
            now.insert(id, others.iter().map(|p| p.id).collect());
        }
        Ok(Some(now))
    }

    /// The other projects that this one's tasks may change now, by name.
    pub(super) fn may_also_change(&self, project_id: i64) -> R<Vec<rows::Project>> {
        self.linked("project_id", "also_id", project_id)
    }

    /// The agent as the other project's own settings have it. Refused where they don't offer it: what holds for that
    /// project's tasks holds for a part there.
    pub(super) fn other_allows(&self, other: &rows::Project, agent: &AgentEntry) -> R<AgentEntry> {
        self.agent_of_kind(other.folder(), &agent.id)
            .ok_or_else(|| {
                no(
                    409,
                    format!(
                        "{} can't work in the project {:?}: its own settings don't offer it there",
                        self.account_name(&agent.id),
                        other.name
                    ),
                )
            })
    }

    /// The same, for every project that this task changes beside its own.
    pub(super) fn parts_allow(&self, task_id: i64, agent: &AgentEntry) -> R<()> {
        self.held_to_parts(task_id, agent.clone()).map(|_| ())
    }

    /// The task's agent held to what each other project it changes lets its own agents do: the stricter answer of both
    /// to every request, and only the places on the network that both name.
    pub(super) fn held_to_parts(&self, task_id: i64, mut agent: AgentEntry) -> R<AgentEntry> {
        for part in self.parts_of(task_id)? {
            let other = self.project(part["project_id"].as_i64().unwrap_or(0))?;
            let there = self.other_allows(&other, &agent)?;
            agent.rules = agent.rules.stricter(&there.rules);
            agent.egress.retain(|place| there.egress.contains(place));
            agent
                .commands_egress
                .retain(|place| there.commands_egress.contains(place));
        }
        Ok(agent)
    }

    /// A task's parts in other projects that were not discarded, in the order of the projects' numbers.
    pub(super) fn parts_of(&self, task_id: i64) -> R<Vec<Value>> {
        self.db(|c| {
            db::rows(
                c,
                "SELECT * FROM tasks WHERE part_of = ?1 AND state != 'discarded' ORDER BY project_id",
                params![task_id],
            )
        })
    }

    /// The projects whose tasks may change this one now, by name.
    fn may_change_it(&self, project_id: i64) -> R<Vec<rows::Project>> {
        self.linked("also_id", "project_id", project_id)
    }

    /// The projects in the column `other` where `this` is the project: those with which it still holds.
    fn linked(&self, this: &str, other: &str, project_id: i64) -> R<Vec<rows::Project>> {
        let rows = self.db(|c| {
            db::rows(
                c,
                &format!("SELECT {other} AS id FROM project_links WHERE {this} = ?1"),
                params![project_id],
            )
        })?;
        if rows.is_empty() || self.project(project_id)?.archived_ts != 0 {
            return Ok(Vec::new());
        }
        let at = self.placed()?;
        let mut found = Vec::new();
        for id in rows.iter().filter_map(|r| r["id"].as_i64()) {
            let project = self.project(id)?;
            if project.archived_ts == 0 && one_org(&at, project_id, id) {
                found.push(project);
            }
        }
        found.sort_by(|a, b| (&a.name, a.id).cmp(&(&b.name, b.id)));
        Ok(found)
    }

    /// A project went to another organization: take back what ties it to one it is not with any more, in either
    /// direction. Gives how many.
    pub(super) fn together_no_more(&self, project_id: i64) -> R<usize> {
        let at = self.placed()?;
        let ties =
            "SELECT project_id, also_id FROM project_links WHERE project_id = ?1 OR also_id = ?1";
        let rows = self.db(|c| db::rows(c, ties, params![project_id]))?;
        let mut taken = 0;
        for row in rows {
            let id = |key: &str| row[key].as_i64().unwrap_or(0);
            let (from, to) = (id("project_id"), id("also_id"));
            if !one_org(&at, from, to) {
                taken += self.db(|c| {
                    let tie = "DELETE FROM project_links WHERE project_id = ?1 AND also_id = ?2";
                    db::exec(c, tie, params![from, to])
                })?;
            }
        }
        Ok(taken)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::finish_line::tests::{place, Place};

    /// Another project of the same Workroom.
    fn other(p: &Place, name: &str) -> i64 {
        let folder = p.dir.join(name);
        std::fs::create_dir(&folder).unwrap();
        p.e.db(|c| project_folder::for_a_test(c, name, &folder.to_string_lossy()))
            .unwrap()
    }

    fn named(list: &Value) -> Vec<&str> {
        let list = list.as_array().unwrap().iter();
        list.map(|p| p["name"].as_str().unwrap()).collect()
    }

    fn refused<T>(said: R<T>, status: u16, with: &str) {
        let e = said.err().unwrap_or_else(|| panic!("not refused: {with}"));
        assert_eq!(e.status, status, "{}", e.text);
        assert!(e.text.contains(with), "{}", e.text);
    }

    #[test]
    fn the_person_chooses_them_and_it_goes_one_way() {
        let p = place("together-set", false);
        let (login, docs) = (other(&p, "login"), other(&p, "docs"));
        let set = |list: Value| p.e.set_together(p.project, &json!({ "projects": list }));
        let view = set(json!([login, docs, login])).unwrap();
        assert_eq!(named(&view["projects"]), ["docs", "login"]);
        assert_eq!(named(&view["changed_from"]), [""; 0]);
        let of_login = p.e.together_view(login).unwrap();
        assert_eq!(named(&of_login["changed_from"]), ["p"]);
        assert_eq!(named(&of_login["projects"]), [""; 0], "one way only");
        let view = set(json!([docs])).unwrap();
        assert_eq!(named(&view["projects"]), ["docs"]);
        assert_eq!(named(&set(json!([])).unwrap()["projects"]), [""; 0]);
    }

    #[test]
    fn what_is_no_such_project_is_refused_and_nothing_of_it_is_kept() {
        let p = place("together-refused", false);
        let docs = other(&p, "docs");
        let set = |list: Value| p.e.set_together(p.project, &json!({ "projects": list }));
        let chats = p.e.chats_project().unwrap();
        refused(set(json!("docs")), 400, "a list of the numbers");
        refused(set(json!([docs, "x"])), 400, "a list of the numbers");
        refused(set(json!([docs, 99])), 404, "project");
        refused(set(json!([docs, chats])), 404, "project");
        refused(set(json!([docs, p.project])), 400, "in any case");
        refused(
            p.e.set_together(chats, &json!({"projects": [docs]})),
            409,
            "quick chats",
        );
        p.e.db(|c| {
            db::exec(
                c,
                "UPDATE projects SET archived_ts = 1 WHERE id = ?1",
                params![docs],
            )
        })
        .unwrap();
        refused(set(json!([docs])), 409, "is archived");
        let many: Vec<i64> = (0..=MOST).map(|i| other(&p, &format!("o{i}"))).collect();
        refused(set(json!(many)), 400, "at most 5");
        let view = p.e.together_view(p.project).unwrap();
        assert_eq!(named(&view["projects"]), [""; 0]);
    }

    #[test]
    fn one_that_is_archived_counts_no_more_until_it_is_back_and_one_that_is_gone_never() {
        let p = place("together-archived", false);
        let (login, docs) = (other(&p, "login"), other(&p, "docs"));
        p.e.set_together(p.project, &json!({"projects": [login, docs]}))
            .unwrap();
        let archived = |id: i64, ts: i64| {
            let sql = "UPDATE projects SET archived_ts = ?2 WHERE id = ?1";
            p.e.db(|c| db::exec(c, sql, params![id, ts])).unwrap();
        };
        let now_may = || -> Vec<i64> {
            let may = p.e.may_also_change(p.project).unwrap();
            may.iter().map(|x| x.id).collect()
        };
        archived(login, 1);
        assert_eq!(now_may(), [docs]);
        archived(login, 0);
        assert_eq!(now_may(), [docs, login]);
        archived(p.project, 1);
        assert_eq!(now_may(), [0; 0]);
        archived(p.project, 0);
        p.e.db(|c| db::exec(c, "DELETE FROM projects WHERE id = ?1", params![docs]))
            .unwrap();
        assert_eq!(now_may(), [login]);
    }
}
