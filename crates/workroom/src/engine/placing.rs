//! Which organization a thing is in, as the page's lists have it: a project's is the one it is in now, a task's its
//! project's, a quick chat's the one it was begun in. An answer asked for one organization (`?org=ID`) holds what is
//! in it and what is no organization's (this computer's own), and of the rest only a number, `elsewhere`: never a
//! name, a title or a path. What cannot be placed is not taken for the asked organization's.
//!
//! One reading of the tables answers for a whole list, so that all of it is by the same moment.

use super::*;
use crate::orgs::{self, DEFAULT};

pub(super) struct Placing {
    known: HashSet<String>,
    projects: HashMap<i64, String>,
    /// The same by each project's folder.
    folders: HashMap<String, String>,
    tasks: HashMap<i64, String>,
    rooms: HashMap<i64, String>,
    /// The organizations that this computer's accounts, tools and hooks are for, by `account/ID`, `tool/ID` and
    /// `hook/ID`: those an account is limited to, those with an agent that has the tool, the one a hook makes tasks
    /// in. One that every organization has is not here.
    only: HashMap<String, Vec<String>>,
}

/// The account, tool or hook an entry of the record is about, as [`Placing::only`] names it.
fn thing_of(entry: &Value) -> Option<String> {
    let action = entry["action"].as_str().unwrap_or("");
    let detail = &entry["detail"];
    let named = |kind: &str, key: &str| detail[key].as_str().map(|id| format!("{kind}/{id}"));
    if action.starts_with("settings.account.") {
        named("account", "id")
    } else if action.starts_with("account.") {
        named("account", "account")
    } else if action.starts_with("settings.mcp.") || action.starts_with("service.tool_") {
        named("tool", "id")
    } else if action.starts_with("hook.") {
        named("hook", "id")
    } else {
        None
    }
}

/// Where a thing is, seen from one organization.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Place {
    Here,
    Computer,
    Elsewhere,
}

impl Placing {
    /// An organization as the lists have it: one whose folder is gone counts as the built-in one, as on the page.
    fn listed(&self, org: &str) -> String {
        if self.known.contains(org) {
            org.to_string()
        } else {
            DEFAULT.to_string()
        }
    }

    pub(super) fn of_task(&self, id: i64) -> Option<&str> {
        self.tasks.get(&id).map(String::as_str)
    }

    pub(super) fn of_project(&self, id: i64) -> Option<&str> {
        self.projects.get(&id).map(String::as_str)
    }

    /// The organization a budget counts; none for an account's and for the one of each item.
    pub(super) fn of_scope<'a>(&self, scope: &'a str) -> Option<&'a str> {
        let named = scope
            .strip_prefix("org:")
            .or_else(|| scope.strip_prefix("workflow:"))?;
        named.split('/').next()
    }

    /// Where a notice is: at its task or its team chat. One about neither (a new version) is this computer's.
    pub(super) fn of_notice(&self, notice: &Value, org: &str) -> Place {
        let id = |key: &str| notice[key].as_i64().filter(|n| *n != 0);
        let at = match (id("room_id"), id("task_id")) {
            (Some(room), _) => self.rooms.get(&room).map(String::as_str),
            (None, Some(task)) => self.of_task(task),
            (None, None) => return Place::Computer,
        };
        seen_from(org, at)
    }

    /// Where an entry of the record is: at the task, project or team chat it is about, at the organization it was
    /// written with, or at the ones it names (an account that only some may use, a budget of one, a project's folder).
    /// One about none is this computer's.
    pub(super) fn of_entry(&self, entry: &Value, org: &str) -> Place {
        let subject = entry["subject"].as_str().unwrap_or("");
        let detail = &entry["detail"];
        let number = |kind: &str| {
            subject
                .strip_prefix(kind)
                .and_then(|n| n.parse::<i64>().ok())
        };
        let about = number("task/")
            .and_then(|t| self.of_task(t))
            .or_else(|| number("project/").and_then(|p| self.of_project(p)))
            .or_else(|| number("room/").and_then(|r| self.rooms.get(&r).map(String::as_str)))
            .or_else(|| detail["org"].as_str())
            .or_else(|| {
                ["org/", "workflow/", "prompt/", "schedule/"]
                    .iter()
                    .find_map(|kind| subject.strip_prefix(kind))
                    .and_then(|rest| rest.split('/').next())
            })
            .or_else(|| detail["scope"].as_str().and_then(|s| self.of_scope(s)))
            // A folder made, copied or tracked before it was a project.
            .or_else(|| {
                self.folders
                    .get(detail["path"].as_str()?)
                    .map(String::as_str)
            });
        let of_some = ["task/", "project/", "room/"];
        if about.is_some() || of_some.iter().any(|kind| number(kind).is_some()) {
            return seen_from(org, about);
        }
        // As it is now; one that is gone, as the entry has it.
        let named: Vec<&str> = match thing_of(entry).and_then(|t| self.only.get(&t)) {
            Some(orgs) => orgs.iter().map(String::as_str).collect(),
            None => {
                let listed = detail["orgs"].as_array().into_iter().flatten();
                let hook = [&detail["hook"]["org"], &detail["was"]["org"]];
                listed
                    .chain(hook)
                    .filter_map(Value::as_str)
                    .filter(|o| !o.is_empty())
                    .collect()
            }
        };
        if named.is_empty() || named.contains(&org) {
            Place::Computer
        } else {
            Place::Elsewhere
        }
    }
}

/// A thing that is in some organization, seen from one: one that cannot be placed is not shown as this one's.
fn seen_from(org: &str, at: Option<&str>) -> Place {
    if at == Some(org) {
        Place::Here
    } else {
        Place::Elsewhere
    }
}

impl Engine {
    /// The organization a project belongs to. The quick chats' own project is in the built-in one.
    pub(super) fn org_of_project(&self, project: &Value) -> String {
        if project["kind"] == chats::CHATS {
            return DEFAULT.into();
        }
        self.agents().org_of(project.folder()).to_string()
    }

    /// Whether a project is the one that holds the quick chats, which is in no organization's lists.
    pub(super) fn is_chats_project(&self, project_id: i64) -> bool {
        self.project(project_id).is_ok_and(|p| p.is_chats())
    }

    /// Where everything is now, for an answer about one organization. One that is not there is not found.
    pub(super) fn placing(&self, org: &str) -> R<Placing> {
        let mut known: HashSet<String> = orgs::root()
            .map(|root| orgs::list(&root).into_iter().map(|l| l.id).collect())
            .unwrap_or_default();
        known.insert(DEFAULT.to_string());
        if !known.contains(org) {
            return Err(not_found("organization", org));
        }
        let (projects, tasks, rooms) = self.db(|c| {
            Ok((
                project_folder::all(c)?,
                db::rows(c, "SELECT id, project_id, lead_of, org FROM tasks", [])?,
                db::rows(c, "SELECT id, org FROM rooms", [])?,
            ))
        })?;
        let mut placing = Placing {
            known,
            projects: HashMap::new(),
            folders: HashMap::new(),
            tasks: HashMap::new(),
            rooms: HashMap::new(),
            only: HashMap::new(),
        };
        let id = |row: &Value, key: &str| row[key].as_i64().unwrap_or(0);
        for p in projects.iter().filter(|p| p["kind"] != chats::CHATS) {
            let at = placing.listed(&self.org_of_project(p));
            placing.folders.insert(p.folder().to_string(), at.clone());
            placing.projects.insert(id(p, "id"), at);
        }
        for t in &tasks {
            // A project's coordinator talks in a quick chat, which is that project's.
            let project = match id(t, "lead_of") {
                0 => id(t, "project_id"),
                led => led,
            };
            let at = match placing.projects.get(&project) {
                Some(org) => org.clone(),
                None => placing.listed(t["org"].as_str().unwrap_or("")),
            };
            placing.tasks.insert(id(t, "id"), at);
        }
        for r in &rooms {
            let at = placing.listed(r["org"].as_str().unwrap_or(""));
            placing.rooms.insert(id(r, "id"), at);
        }
        placing.only = self.things_of_some(&placing);
        Ok(placing)
    }

    /// What [`Placing::only`] says, by the settings and the agents' files as they are now.
    fn things_of_some(&self, placing: &Placing) -> HashMap<String, Vec<String>> {
        let here = self.agents();
        let mut only: HashMap<String, Vec<String>> = here
            .account_orgs
            .iter()
            .map(|(id, orgs)| (format!("account/{id}"), orgs.clone()))
            .collect();
        for user in orgs::root().map_or_else(Vec::new, |root| orgs::tool_users(&root)) {
            for id in user.tools.iter().filter(|id| !here.mcp_every.contains(*id)) {
                only.entry(format!("tool/{id}"))
                    .or_default()
                    .push(user.org.clone());
            }
        }
        for (id, hook) in &here.hooks {
            // By the organization it was made for, as on Triggers, also where its project went to another.
            let at = if hook.org.is_empty() {
                let project = self.db(|c| project_folder::at(c, &hook.project));
                project
                    .ok()
                    .flatten()
                    .and_then(|p| placing.of_project(p["id"].as_i64().unwrap_or(0)))
                    .map_or_else(|| DEFAULT.to_string(), str::to_string)
            } else {
                placing.listed(&hook.org)
            };
            only.insert(format!("hook/{id}"), vec![at]);
        }
        only
    }

    /// Whether two tasks are in one organization, as the lists have it.
    pub(super) fn same_org(&self, a: i64, b: i64) -> R<bool> {
        let placing = self.placing(DEFAULT)?;
        Ok(placing.of_task(a) == placing.of_task(b))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placing() -> Placing {
        let of = |rows: &[(i64, &str)]| rows.iter().map(|(n, o)| (*n, o.to_string())).collect();
        Placing {
            known: ["default", "press"].iter().map(|o| o.to_string()).collect(),
            projects: of(&[(1, "default"), (2, "press")]),
            folders: [("/srv/press".to_string(), "press".to_string())].into(),
            tasks: of(&[(10, "default"), (20, "press")]),
            rooms: of(&[(5, "press")]),
            only: ["account/press-login", "tool/printer", "hook/letters"]
                .iter()
                .map(|t| (t.to_string(), vec!["press".to_string()]))
                .collect(),
        }
    }

    #[test]
    fn a_notice_is_where_its_task_or_team_chat_is_and_news_is_the_computers() {
        let p = placing();
        let at = |task: i64, room: i64| {
            p.of_notice(&json!({"task_id": task, "room_id": room}), "default")
        };
        assert_eq!(at(10, 0), Place::Here);
        assert_eq!(at(20, 0), Place::Elsewhere);
        assert_eq!(at(0, 5), Place::Elsewhere);
        assert_eq!(at(0, 0), Place::Computer);
        // A task that is not there any more cannot be placed, so it is not shown as this organization's.
        assert_eq!(at(99, 0), Place::Elsewhere);
    }

    #[test]
    fn an_entry_of_the_record_is_where_what_it_is_about_is() {
        let p = placing();
        let at = |e: Value| (p.of_entry(&e, "default"), p.of_entry(&e, "press"));
        let (here, there, computer) = (Place::Here, Place::Elsewhere, Place::Computer);
        // A task by its project as it is now, whatever it was written with.
        assert_eq!(
            at(json!({"subject": "task/20", "detail": {"org": "default"}})),
            (there, here)
        );
        assert_eq!(
            at(json!({"subject": "project/1", "detail": {}})),
            (here, there)
        );
        assert_eq!(
            at(json!({"subject": "task/99", "detail": {}})),
            (there, there)
        );
        // A team chat's words, which name no organization themselves; one that is gone cannot be placed.
        assert_eq!(
            at(json!({"subject": "room/5", "detail": {"text": "hello"}})),
            (there, here)
        );
        assert_eq!(
            at(json!({"subject": "room/9", "detail": {"text": "hello"}})),
            (there, there)
        );
        for subject in [
            "workflow/press/letters",
            "prompt/press/prompts/a.md",
            "schedule/press/letters/morning",
        ] {
            assert_eq!(
                at(json!({"subject": subject, "detail": {}})),
                (there, here),
                "{subject}"
            );
        }
        assert_eq!(
            at(json!({"subject": "page", "detail": {"path": "/srv/press"}})),
            (there, here)
        );
        assert_eq!(
            at(json!({"subject": "agents", "detail": {"org": "press"}})),
            (there, here)
        );
        assert_eq!(
            at(json!({"subject": "settings", "detail": {"scope": "workflow:press/letters"}})),
            (there, here)
        );
        assert_eq!(
            at(json!({"subject": "settings", "detail": {"orgs": ["press"]}})),
            (there, computer)
        );
        assert_eq!(
            at(json!({"subject": "settings", "detail": {"scope": "account:claude"}})),
            (computer, computer)
        );
    }

    #[test]
    fn an_entry_about_an_account_a_tool_or_a_hook_is_where_it_is_used() {
        let p = placing();
        let at = |action: &str, detail: Value| {
            let e = json!({"action": action, "subject": "settings", "detail": detail});
            (p.of_entry(&e, "default"), p.of_entry(&e, "press"))
        };
        let (there, computer) = (Place::Elsewhere, Place::Computer);
        // Added before it was limited: where it is used now counts.
        for (action, detail) in [
            ("settings.account.add", json!({"id": "press-login"})),
            ("account.rest", json!({"account": "press-login"})),
            ("settings.mcp.add", json!({"id": "printer"})),
            (
                "service.tool_choice",
                json!({"id": "printer", "tool": "find", "choice": "off"}),
            ),
            ("hook.add", json!({"id": "letters"})),
            // One that is gone, by what the entry says of it.
            (
                "hook.remove",
                json!({"id": "old", "hook": null, "was": {"org": "press"}}),
            ),
        ] {
            assert_eq!(at(action, detail), (there, computer), "{action}");
        }
        // One that every organization has is this computer's.
        assert_eq!(
            at("settings.account.add", json!({"id": "claude-work"})),
            (computer, computer)
        );
    }

    #[test]
    fn an_organization_that_is_gone_counts_as_the_built_in_one() {
        let p = placing();
        assert_eq!(p.listed("gone"), "default");
        assert_eq!(p.listed(""), "default");
        assert_eq!(p.listed("press"), "press");
    }
}
