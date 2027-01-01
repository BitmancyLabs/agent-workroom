//! Which organization a thing is in, as the page's lists have it: a project's is the one it is in now, a task's its
//! project's, a quick chat's the one it was begun in. An answer asked for one organization (`?org=ID`) holds what is
//! in it and what is no organization's (this computer's own), and of the rest only a number, `elsewhere`: never a
//! name, a title or a path. What cannot be placed is not taken for the asked organization's.
//!
//! One reading of the tables answers for a whole list, so that all of it is by the same moment.

use super::*;
use crate::orgs::{self, DEFAULT};
use crate::{budgets, workspaces};

/// In place of a workspace's id: what is in none of the organization's. No id starts so.
const IN_NONE: &str = "-";

/// How the keys begin of the notices about a project and no item of it; its number comes next.
pub(super) const OF_PROJECT: &str = "project-";

/// The project that a notice is about when it is about no item.
pub(super) fn project_told_of(notice: &Value) -> Option<i64> {
    let rest = notice["key"].as_str()?.strip_prefix(OF_PROJECT)?;
    rest.split('-').next()?.parse().ok()
}

/// How the keys begin of the notices about an account's sign-in; the account comes next, up to a `/`.
pub(super) const OF_ACCOUNT: &str = "sign-in/";

/// The account that a notice is about.
pub(super) fn account_told_of(notice: &Value) -> Option<&str> {
    let rest = notice["key"].as_str()?.strip_prefix(OF_ACCOUNT)?;
    rest.split('/').next()
}

pub(crate) struct Placing {
    known: HashSet<String>,
    projects: HashMap<i64, String>,
    /// The same by each project's folder.
    folders: HashMap<String, String>,
    tasks: HashMap<i64, String>,
    rooms: HashMap<i64, String>,
    /// The organizations that this computer's accounts, tools and hooks are for, by `account/ID`, `tool/ID` and
    /// `hook/ID`: those an account is limited to, those a tool's key is
    /// for or else those with an agent that has the tool, the one a hook makes tasks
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
    } else if action.starts_with("tool.key.") || action.starts_with("tool.sign_in.") {
        named("tool", "tool")
    } else if action.starts_with("hook.") {
        named("hook", "id")
    } else {
        None
    }
}

/// The organization a budget's scope names; none for an account's, for a project's and for the one of each item.
fn of_scope(scope: &str) -> Option<&str> {
    let named = ["org:", "workflow:", "workspace:"]
        .iter()
        .find_map(|kind| scope.strip_prefix(kind))?;
    named.split('/').next()
}

/// The folder of the project a budget's scope names.
fn folder_of_scope(scope: &str) -> Option<&str> {
    scope.strip_prefix("project:")
}

/// A thing that is in one organization, as a request names it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Thing {
    Task(i64),
    Project(i64),
    Room(i64),
    Org(String),
    Proposal(i64),
    /// The project a proposal names, where it is accepted for that one.
    ProposalsProject(i64),
    Share(i64),
    /// What an agent suggests for an agent's notes or skills.
    Suggestion(i64),
    Message(i64),
    /// A message an agent asked to send to another project.
    Crossing(i64),
    Permission(i64),
    Link(i64),
    Notice(i64),
    Hook(String),
    Budget(String),
    /// The project in this very folder, as a budget names it.
    ProjectIn(String),
    /// A folder of this computer, by its whole path.
    Folder(String),
}

/// Where one thing is: in an organization, or in none, as what is this computer's.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum At {
    Org(String),
    Computer,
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
        self.of_org(org).to_string()
    }

    /// The same, for a thing that names its organization itself.
    pub(crate) fn of_org(&self, org: &str) -> &str {
        self.known.get(org).map_or(DEFAULT, String::as_str)
    }

    pub(crate) fn of_task(&self, id: i64) -> Option<&str> {
        self.tasks.get(&id).map(String::as_str)
    }

    pub(crate) fn of_project(&self, id: i64) -> Option<&str> {
        self.projects.get(&id).map(String::as_str)
    }

    pub(crate) fn of_room(&self, id: i64) -> Option<&str> {
        self.rooms.get(&id).map(String::as_str)
    }

    /// Where a notice is: at its task, its team chat or its project. One about none (a new version) is this computer's,
    /// and so is one about an account, but not for an organization that may not use the account.
    pub(super) fn of_notice(&self, notice: &Value, org: &str) -> Place {
        let only = account_told_of(notice).and_then(|a| self.only.get(&format!("account/{a}")));
        if only.is_some_and(|orgs| !orgs.is_empty() && !orgs.iter().any(|o| o == org)) {
            return Place::Elsewhere;
        }
        let id = |key: &str| notice[key].as_i64().filter(|n| *n != 0);
        let at = match (id("room_id"), id("task_id")) {
            (Some(room), _) => self.rooms.get(&room).map(String::as_str),
            (None, Some(task)) => self.of_task(task),
            (None, None) => match project_told_of(notice) {
                Some(project) => self.of_project(project),
                None => return Place::Computer,
            },
        };
        seen_from(org, at)
    }

    /// Where an entry of the record is: at the task, project or team chat it is about, at the organization it was
    /// written with, or at the ones it names (an account that only some may use, a budget of one, a project's folder).
    /// One about none is this computer's. A project put in a workspace stays with the organization it was in then: the
    /// entry names that one's workspace, wherever the project is now. One about a suggestion is where the agent is that
    /// it is about, as its card is, also when the task it came from is elsewhere by now.
    pub(super) fn of_entry(&self, entry: &Value, org: &str) -> Place {
        let subject = entry["subject"].as_str().unwrap_or("");
        let detail = &entry["detail"];
        // Added to an organization and a workspace at once, it is one entry about both.
        let added = entry["action"] == "project.org" && detail["workspace"].is_string();
        if added || entry["action"] == "project.workspace" {
            return seen_from(org, detail["org"].as_str());
        }
        let number = |kind: &str| {
            subject
                .strip_prefix(kind)
                .and_then(|n| n.parse::<i64>().ok())
        };
        let suggested = entry["action"]
            .as_str()
            .is_some_and(|a| a.starts_with("suggestion."));
        let about = detail["org"]
            .as_str()
            .filter(|_| suggested)
            .or_else(|| number("task/").and_then(|t| self.of_task(t)))
            .or_else(|| number("project/").and_then(|p| self.of_project(p)))
            .or_else(|| number("room/").and_then(|r| self.rooms.get(&r).map(String::as_str)))
            .or_else(|| detail["org"].as_str())
            .or_else(|| {
                ["org/", "workflow/", "prompt/", "schedule/"]
                    .iter()
                    .find_map(|kind| subject.strip_prefix(kind))
                    .and_then(|rest| rest.split('/').next())
            })
            .or_else(|| detail["scope"].as_str().and_then(of_scope))
            // A folder made, copied or tracked before it was a project.
            .or_else(|| {
                let of_budget = detail["scope"].as_str().and_then(folder_of_scope);
                self.folders
                    .get(of_budget.or(detail["path"].as_str())?)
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

/// Whether an organization's folder is there. The built-in one always is.
pub(super) fn is_there(org: &str) -> bool {
    let plain = !org.is_empty() && !org.starts_with('.') && !org.contains(['/', '\\']);
    org == DEFAULT || plain && orgs::root().is_some_and(|root| orgs::folder_of(&root, org).is_dir())
}

/// An organization as the lists have it, as [`Placing::listed`] says it.
pub(super) fn listed(org: &str) -> String {
    if is_there(org) { org } else { DEFAULT }.to_string()
}

/// The organization a budget is listed and changed in; none for an account's and for the one of each item. One of an
/// organization that was removed is the built-in one's, as its projects are.
pub(super) fn org_of_budget(agents: &settings::Agents, budget: &budgets::Budget) -> Option<String> {
    match &budget.scope {
        budgets::Scope::Project(folder) => Some(listed(agents.org_of(folder))),
        scope => of_scope(&scope.text()).map(listed),
    }
}

/// Where every project, task and team chat is now, read from `c` with `project_orgs` (folder -> organization) and the
/// known organization folders looked up once.
pub(crate) fn placed_in(
    c: &Connection,
    project_orgs: &BTreeMap<String, String>,
) -> Result<Placing, String> {
    let mut known: HashSet<String> = orgs::root()
        .map(|root| orgs::folders(&root).into_iter().collect())
        .unwrap_or_default();
    known.insert(DEFAULT.to_string());
    let (projects, tasks, rooms) = (
        project_folder::all(c)?,
        db::rows(c, "SELECT id, project_id, lead_of, org FROM tasks", [])?,
        db::rows(c, "SELECT id, org FROM rooms", [])?,
    );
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
        let folder = p.folder();
        let org = project_orgs.get(folder).map_or(DEFAULT, String::as_str);
        let at = placing.listed(org);
        placing.folders.insert(folder.to_string(), at.clone());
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
    Ok(placing)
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
        let mut placing = self.placed()?;
        if !placing.known.contains(org) {
            return Err(not_found("organization", org));
        }
        placing.only = self.things_of_some(&placing);
        Ok(placing)
    }

    /// Where every project, task and team chat is now. It does not say whose the computer's things are
    /// ([`Placing::only`]), which are read from more files.
    pub(crate) fn placed(&self) -> R<Placing> {
        let project_orgs = self.agents().orgs.clone();
        self.db(|c| placed_in(c, &project_orgs))
    }

    /// Which turns of an organization are one workspace's: those of the tasks whose project is in it now, a project's
    /// coordinator with them. With [`IN_NONE`] all the others, quick chats among them, so that the parts add up to the
    /// whole. One that cannot be used, or that is another organization's, is not there.
    pub(super) fn turns_of_workspace(
        &self,
        placing: &Placing,
        org: &str,
        id: &str,
    ) -> R<budgets::Only> {
        let usable: Vec<String> = orgs::root()
            .map(|root| workspaces::list(&root, org))
            .unwrap_or_default()
            .into_iter()
            .filter(|l| l.workspace.is_ok())
            .map(|l| l.id)
            .collect();
        if id != IN_NONE && !usable.iter().any(|w| w == id) {
            return Err(not_found("workspace", id));
        }
        let agents = self.agents();
        let (projects, tasks) = self.db(|c| {
            Ok((
                project_folder::all(c)?,
                db::rows(c, "SELECT id, project_id, lead_of FROM seen_tasks", [])?,
            ))
        })?;
        let number = |row: &Value, key: &str| row[key].as_i64().unwrap_or(0);
        let sorted: HashSet<i64> = projects
            .iter()
            .filter(|p| placing.of_project(number(p, "id")) == Some(org))
            .filter(|p| {
                let word = agents.workspaces.get(p.folder());
                word.is_some_and(|w| w == id || id == IN_NONE && usable.contains(w))
            })
            .map(|p| number(p, "id"))
            .collect();
        let its = tasks
            .iter()
            .filter(|t| {
                sorted.contains(&number(t, "project_id")) || sorted.contains(&number(t, "lead_of"))
            })
            .map(|t| number(t, "id"))
            .collect();
        Ok(budgets::Only {
            tasks: its,
            projects: sorted.into_iter().collect(),
            but: id == IN_NONE,
        })
    }

    /// The organizations each account is limited to; one that every organization may use is not here.
    pub(crate) fn orgs_of_accounts(&self) -> HashMap<String, Vec<String>> {
        let limited = self.agents().account_orgs.clone();
        limited.into_iter().filter(|(_, o)| !o.is_empty()).collect()
    }

    /// Whether a thing belongs to the open organization, or to none. What is not there, or cannot be placed, does not.
    pub(crate) fn is_open_in(&self, thing: &Thing, open: &str) -> bool {
        let here = |at: Option<At>| match at {
            Some(At::Org(org)) => org == open,
            Some(At::Computer) => true,
            None => false,
        };
        match thing {
            // One between two organizations, from before that was refused, is shown at both ends and goes from either.
            Thing::Link(id) => self.row("links", *id).is_ok_and(|link| {
                ["from_task", "to_task"].iter().any(|end| {
                    let task = link[*end].as_i64().unwrap_or(0);
                    here(self.at(&Thing::Task(task)))
                })
            }),
            Thing::Folder(folder) => !self.holds_anothers(folder, open),
            _ => here(self.at(thing)),
        }
    }

    /// Whether an organization is there.
    pub(crate) fn is_org(&self, org: &str) -> bool {
        is_there(org)
    }

    /// Whether a folder is in, or has in it, a project of another organization than the open one.
    fn holds_anothers(&self, folder: &str, open: &str) -> bool {
        // Read as a share reads it. One that cannot be opened is refused there, in the words for what is wrong with it.
        let Ok(asked) = crate::paths::real_folder(folder).map(PathBuf::from) else {
            return false;
        };
        let Ok(projects) = self.db(project_folder::all) else {
            return true;
        };
        projects
            .iter()
            .filter(|p| p["kind"] != chats::CHATS && listed(&self.org_of_project(p)) != open)
            .map(|p| {
                crate::paths::real_folder(p.folder())
                    .map_or_else(|_| p.folder().into(), PathBuf::from)
            })
            .any(|project| asked.starts_with(&project) || project.starts_with(&asked))
    }

    /// The projects in these folders are in another organization now, as the settings file says, whoever changed it
    /// (this page, `workroom config`, a text editor). What a person allowed for good was allowed in the one they left:
    /// their "always allow" answers are taken out, those of their tasks too, and a folder shared between one of them
    /// and what is now in another organization is no longer shared. It takes the database's and the record's lock, no
    /// other ([`Engine::agents`]).
    pub(crate) fn projects_moved(&self, folders: &[String]) -> R<()> {
        folders.iter().try_for_each(|f| self.leave_behind(f))
    }

    fn leave_behind(&self, folder: &str) -> R<()> {
        let Some(project) = self.db(|c| project_folder::at(c, folder))? else {
            return Ok(());
        };
        let id = project["id"].as_i64().unwrap_or(0);
        let shares = self.shares_across(id, folder)?;
        let ties = self.ties_across(id)?;
        // All or nothing: what fails is done again, and the record then says all that went.
        // The project's coordinator talks in a quick chat, which goes where the project goes.
        let (grants, ended) = self.db(|c| {
            let tasks = "DELETE FROM rules WHERE task_id IN (SELECT id FROM tasks WHERE project_id = ?1 OR lead_of = ?1)";
            let all = db::write_tx(c)?;
            let of_tasks = db::exec(c, tasks, params![id])?;
            let own = db::exec(c, "DELETE FROM project_rules WHERE project_id = ?1", params![id])?;
            // Messages between it and another project ask again, in both directions, also once it is back.
            let ended = db::rows(
                c,
                "UPDATE directions SET ended_ts = ?2, ended = 'a project moved to another organization' \
                 WHERE (from_project = ?1 OR to_project = ?1) AND ended_ts = 0 RETURNING id",
                params![id, now()],
            )?;
            for share in &shares {
                let gone = "UPDATE shares SET state = 'removed', decided_ts = ?1 WHERE id = ?2 AND state = 'allowed'";
                db::exec(c, gone, params![now(), share])?;
            }
            for (from, to) in &ties {
                let tie = "DELETE FROM project_links WHERE project_id = ?1 AND also_id = ?2";
                db::exec(c, tie, params![from, to])?;
            }
            all.commit().map_err(|e| e.to_string())?;
            Ok((of_tasks + own, ended))
        })?;
        let still_shown = self.still_shown(folder);
        let ended: Vec<&Value> = ended.iter().map(|d| &d["id"]).collect();
        if grants > 0
            || !ended.is_empty()
            || !shares.is_empty()
            || !still_shown.is_empty()
            || !ties.is_empty()
        {
            self.happened(
                "workroom",
                "project.left_behind",
                &format!("project/{id}"),
                json!({"project": id, "org": self.org_of_project(&project), "grants_dropped": grants, "shares": shares,
                    "still_shown": still_shown, "together_dropped": ties.len(), "directions_ended": ended,
                    "why": "the project is in another organization now"}),
            );
        }
        Ok(())
    }

    /// The folders that the project in `folder` shows its agents by its own settings (`agent.extra_ro`) and that hold a
    /// project of another organization. A setting is not taken back: it is said, for the person to change.
    pub(super) fn still_shown(&self, folder: &str) -> Vec<String> {
        let agents = self.agents();
        let own = |(key, value): &(&str, String)| *key == "agent.extra_ro" && !value.is_empty();
        if !agents.own.get(folder).is_some_and(|v| v.iter().any(own)) {
            return Vec::new();
        }
        let org = listed(agents.org_of(folder));
        let shown = agents.for_dir(folder).extra_ro.iter();
        shown
            .map(|(from, _)| from.to_string())
            .filter(|from| self.holds_anothers(from, &org))
            .collect()
    }

    /// The folders shared now between the project `id`, whose folder is `folder`, and another organization than its
    /// own: another's shared with it or a task of it, and its own shared with another's. By their numbers.
    fn shares_across(&self, id: i64, folder: &str) -> R<Vec<i64>> {
        let at = self.placed()?;
        let rows = self.db(|c| db::rows(c, "SELECT * FROM shares WHERE state = 'allowed'", []))?;
        let real = |folder: &str| {
            crate::paths::real_folder(folder).map_or_else(|_| folder.into(), PathBuf::from)
        };
        let here = real(folder);
        let number = |row: &Value, key: &str| row[key].as_i64().unwrap_or(0);
        let crosses = |share: &Value| {
            let shown = share["folder"].as_str().unwrap_or("");
            let to = match number(share, "task_id") {
                task if share["scope"] == "task" => at.of_task(task),
                _ => at.of_project(number(share, "project_id")),
            };
            let its_own = to.is_some() && to == at.of_project(id);
            let read = real(shown);
            let about_it = read.starts_with(&here) || here.starts_with(&read);
            (its_own || about_it) && to.is_none_or(|org| self.holds_anothers(shown, org))
        };
        let across = rows.iter().filter(|s| crosses(s));
        Ok(across.map(|s| number(s, "id")).collect())
    }

    /// Where one thing is, by the rules of [`Placing`], read for it alone. `None`: it is not there, or cannot be placed.
    fn at(&self, thing: &Thing) -> Option<At> {
        let org = |org: &str| Some(At::Org(listed(org)));
        let of = |table: &str, id: i64, key: &str| {
            let row = self.row(table, id).ok()?;
            row[key].as_i64().filter(|n| *n != 0)
        };
        let task = |id: i64| self.at(&Thing::Task(id));
        match thing {
            Thing::Org(id) => is_there(id).then(|| At::Org(id.clone())),
            Thing::Project(id) => {
                let project = self.row("projects", *id).ok()?;
                // The quick chats' own project holds every organization's.
                if project["kind"] == chats::CHATS {
                    return Some(At::Computer);
                }
                org(&self.org_of_project(&project))
            }
            Thing::Task(id) => {
                let row = self.row("tasks", *id).ok()?;
                // A project's coordinator talks in a quick chat, which is that project's.
                let project = match row["lead_of"].as_i64().unwrap_or(0) {
                    0 => row["project_id"].as_i64()?,
                    led => led,
                };
                match self.at(&Thing::Project(project)) {
                    Some(At::Org(org)) => Some(At::Org(org)),
                    _ => org(row["org"].as_str().unwrap_or("")),
                }
            }
            Thing::Room(id) => org(self.row("rooms", *id).ok()?["org"].as_str().unwrap_or("")),
            // Where the agent is that it is about, wherever the task it came from went since.
            Thing::Suggestion(id) => {
                let row = self.row("suggestions", *id).ok()?;
                org(row["org"].as_str().unwrap_or(""))
            }
            Thing::Proposal(id) => task(of("proposals", *id, "from_task")?),
            Thing::ProposalsProject(id) => {
                match self.row("proposals", *id).ok()?["project_id"].as_i64() {
                    // It names none: what accepts it says so.
                    None | Some(0) => Some(At::Computer),
                    Some(project) => self.at(&Thing::Project(project)),
                }
            }
            Thing::Message(id) => task(of("messages", *id, "to_task")?),
            Thing::Crossing(id) => task(of("crossings", *id, "from_task")?),
            Thing::Permission(id) => task(of("permissions", *id, "task_id")?),
            Thing::Share(id) => match of("shares", *id, "task_id") {
                Some(id) => task(id),
                None => self.at(&Thing::Project(of("shares", *id, "project_id")?)),
            },
            Thing::Notice(id) => {
                let row = self.row("notices", *id).ok()?;
                let about = |key: &str| row[key].as_i64().filter(|n| *n != 0);
                match (about("room_id"), about("task_id")) {
                    (Some(room), _) => self.at(&Thing::Room(room)),
                    (None, Some(id)) => task(id),
                    (None, None) => Some(At::Computer),
                }
            }
            Thing::Hook(id) => {
                let hook = self.agents().hooks.get(id)?.clone();
                if !hook.org.is_empty() {
                    return org(&hook.org);
                }
                let project = self.db(|c| project_folder::at(c, &hook.project)).ok()??;
                self.at(&Thing::Project(project["id"].as_i64()?))
            }
            Thing::Budget(id) => {
                let agents = self.agents();
                let budget = agents.budgets.iter().find(|b| b.id == *id)?;
                Some(org_of_budget(&agents, budget).map_or(At::Computer, At::Org))
            }
            // Where no project is, there is nothing of anybody's: the request itself is refused, in the same words.
            Thing::ProjectIn(folder) => match self.db(|c| project_folder::at(c, folder)).ok()? {
                Some(project) => self.at(&Thing::Project(project["id"].as_i64()?)),
                None => Some(At::Computer),
            },
            // Asked for by [`Engine::is_open_in`]: a link has two ends, a folder may hold several projects.
            Thing::Link(_) | Thing::Folder(_) => None,
        }
    }

    /// [`Placing::only`] alone.
    pub(super) fn only_of_some(&self) -> R<HashMap<String, Vec<String>>> {
        Ok(self.things_of_some(&self.placed()?))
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
        // One with a key is for the organizations of its key, whoever names it. For none, it is no organization's.
        for tool in &here.mcp {
            if let Some(key) = tool.key().filter(|k| !k.orgs.is_empty()) {
                only.insert(format!("tool/{}", tool.id), key.orgs.clone());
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

    /// Whether a task is in this organization now, as the lists have it.
    pub(super) fn task_is_in(&self, task: i64, org: &str) -> R<bool> {
        let placing = self.placed()?;
        Ok(placing.of_task(task) == Some(placing.of_org(org)))
    }

    /// Whether a task is where this project is now. One that is not there any more is not.
    pub(super) fn task_is_with_project(&self, task: i64, project: i64) -> bool {
        self.at(&Thing::Task(task))
            .is_some_and(|at| self.at(&Thing::Project(project)) == Some(at))
    }

    /// Whether two tasks are in one organization, as the lists have it.
    pub(super) fn same_org(&self, a: i64, b: i64) -> R<bool> {
        let placing = self.placed()?;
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
        let of = |key: &str| p.of_notice(&json!({"key": key}), "default");
        assert_eq!(of("project-1-99"), Place::Here);
        assert_eq!(of("project-2-99"), Place::Elsewhere);
        // A task that is not there any more cannot be placed, so it is not shown as this organization's.
        assert_eq!(at(99, 0), Place::Elsewhere);
    }

    #[test]
    fn a_notice_of_an_account_is_where_the_account_may_be_used() {
        let p = placing();
        let key = |account: &str| json!({"key": format!("{OF_ACCOUNT}{account}/day/2027-01-02")});
        let at = |account: &str, org: &str| p.of_notice(&key(account), org);
        assert_eq!(at("press-login", "press"), Place::Computer);
        assert_eq!(at("press-login", "default"), Place::Elsewhere);
        assert_eq!(at("claude", "default"), Place::Computer);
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
        // A budget by what it counts: an organization, a part of one, or a project; an account's is the computer's.
        for (scope, place) in [
            ("org:press", (there, here)),
            ("workspace:press/weekly", (there, here)),
            ("project:/srv/press", (there, here)),
            ("workspace:default/weekly", (here, there)),
            ("account:claude", (computer, computer)),
        ] {
            let e = json!({"action": "settings.budget.add", "subject": "settings", "detail": {"id": "b", "scope": scope}});
            assert_eq!(at(e), place, "{scope}");
        }
        // But the workspace a project was put in is the organization's it was in then, wherever the project is now.
        assert_eq!(
            at(
                json!({"action": "project.workspace", "subject": "project/1", "detail": {"org": "press"}})
            ),
            (there, here)
        );
        // So is the one it was added to together with its organization. Put in an organization alone, it goes along.
        let put = |detail: Value| {
            at(json!({"action": "project.org", "subject": "project/1", "detail": detail}))
        };
        assert_eq!(
            put(json!({"org": "press", "workspace": "marketing"})),
            (there, here)
        );
        assert_eq!(put(json!({"org": "press"})), (here, there));
        // What an agent suggests, and what the person made of it, by the agent it is about; its notes the same.
        for (action, subject) in [
            ("suggestion.make", "task/20"),
            ("suggestion.dismiss", "task/20"),
            ("suggestion.done", "task/20"),
            ("suggestion.approve", "agents"),
            ("agent_note.undo", "agents"),
            ("agent_note.not_done", "agents"),
            ("agent_skill.add", "agents"),
        ] {
            assert_eq!(
                at(json!({"action": action, "subject": subject, "detail": {"org": "default"}})),
                (here, there),
                "{action}"
            );
        }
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
            ("tool.key.set", json!({"tool": "printer"})),
            ("tool.sign_in.set", json!({"tool": "printer"})),
            // Its tool is gone.
            ("tool.key.remove", json!({"tool": "old", "orgs": ["press"]})),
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
