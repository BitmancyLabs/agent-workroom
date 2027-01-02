//! What an answer holds of an organization that is not open.
//!
//! A request about one thing is refused where that is another organization's ([`super::place`]). A list is answered with
//! what the open organization holds and what is no organization's, as it is; of the rest it says how much there is
//! (`elsewhere`), never a name, a title, a path or a word of it. Where the page has to count what waits in the others,
//! or to find the organization a bookmark leads to, a thing of another one stays as a row with `elsewhere: true` and
//! only the fields named here: a field added to a task or a project is not in it until it is named here too.
//!
//! What cannot be placed is not taken for the open organization's, and is left out.

use super::*;
use crate::engine::{Placing, Thing};

/// What stays of a project of another organization.
const PROJECT: &[&str] = &["id", "org"];
/// What stays of a task of another organization: where it is, and what says whether it waits on the person (whose move
/// it is, beside this in [`bare_task`]: `isYours` in the page's lib/move.ts). None of it is anyone's words.
const TASK: &[&str] = &[
    "id",
    "project_id",
    "org",
    "lead_of",
    "state",
    "state_ts",
    "created_ts",
    "archived_ts",
    "chat",
    "pending",
];

/// The fields of a row that are named, with what they hold.
fn of_it(row: &Value, fields: &[&str]) -> Value {
    let kept = fields
        .iter()
        .filter(|f| !row[**f].is_null())
        .map(|f| (f.to_string(), row[*f].clone()));
    Value::Object(kept.collect())
}

/// A row of another organization, with the fields it keeps.
fn bare(row: &Value, fields: &[&str]) -> Value {
    let mut kept = of_it(row, fields);
    kept["elsewhere"] = json!(true);
    kept
}

fn bare_task(task: &Value) -> Value {
    let mut kept = bare(task, TASK);
    for (part, fields) in [
        ("line", &["for", "ahead"][..]),
        ("waits", &["for"]),
        ("last_turn", &["state"]),
        ("finish_line", &["state", "still", "kind"]),
        ("ended_in", &["category", "changed"]),
        // Not its words, nor who drives the task: a script's name is somebody's.
        ("move", &["who", "why", "level"]),
    ] {
        if task[part].is_object() {
            kept[part] = of_it(&task[part], fields);
        }
    }
    // Kept as text in the table, as its workflow last wrote it.
    let flow = match &task["flow"] {
        Value::String(text) => serde_json::from_str(text).unwrap_or(Value::Null),
        flow => flow.clone(),
    };
    if flow.is_object() {
        kept["flow"] = of_it(&flow, &["waiting"]);
        if flow["running"].is_object() {
            kept["flow"]["running"] = of_it(&flow["running"], &["action"]);
        }
    }
    kept
}

/// The rows of a list of an answer, taken out of it.
fn rows_of(answer: &mut Value, list: &str) -> Vec<Value> {
    match answer.get_mut(list).map(Value::take) {
        Some(Value::Array(rows)) => rows,
        _ => Vec::new(),
    }
}

/// Keep the rows of a list that are here, and say how many are not.
fn keep(answer: &mut Value, list: &str, here: impl Fn(&Value) -> bool) {
    let (here, away): (Vec<_>, Vec<_>) = rows_of(answer, list).into_iter().partition(here);
    let more = answer["elsewhere"].as_u64().unwrap_or(0) + away.len() as u64;
    answer[list] = Value::Array(here);
    answer["elsewhere"] = json!(more);
}

/// Whether an account may be used in an organization, by the organizations it is limited to (none: every one).
fn usable(orgs: &Value, open: &str) -> bool {
    orgs.as_array()
        .is_none_or(|orgs| orgs.is_empty() || orgs.iter().any(|o| o == open))
}

/// One reading of where everything is, seen from the open organization.
struct Seen<'a> {
    at: Placing,
    open: &'a str,
}

impl Seen<'_> {
    fn number(row: &Value, key: &str) -> Option<i64> {
        row[key].as_i64().filter(|n| *n != 0)
    }

    /// The organization of the task a row names, else of its project.
    fn org_of(&self, row: &Value, task: &str, project: &str) -> Option<&str> {
        Self::number(row, task)
            .and_then(|t| self.at.of_task(t))
            .or_else(|| Self::number(row, project).and_then(|p| self.at.of_project(p)))
    }

    fn holds_task(&self, row: &Value, key: &str) -> bool {
        self.org_of(row, key, "") == Some(self.open)
    }

    /// The rows of a list: those here as they are, those of another organization by `short`, the rest left out.
    fn rows<'a>(
        &'a self,
        answer: &mut Value,
        list: &str,
        org_of: impl Fn(&Value) -> Option<&'a str>,
        short: impl Fn(&Value) -> Value,
    ) {
        let rows = rows_of(answer, list).into_iter();
        let seen = rows.filter_map(|row| match org_of(&row) {
            Some(org) if org == self.open => Some(row),
            Some(_) => Some(short(&row)),
            None => None,
        });
        answer[list] = Value::Array(seen.collect());
    }

    /// The state the page is drawn from (`GET /api/state`).
    fn state(&self, state: &mut Value) {
        self.rows(
            state,
            "projects",
            |p| self.at.of_project(p["id"].as_i64()?),
            |p| bare(p, PROJECT),
        );
        self.rows(
            state,
            "tasks",
            |t| self.at.of_task(t["id"].as_i64()?),
            bare_task,
        );
        // The attempts at pieces of work, whole beside the one row of each: there only while there are any.
        if state["attempts"].is_array() {
            self.rows(
                state,
                "attempts",
                |t| self.at.of_task(t["id"].as_i64()?),
                bare_task,
            );
        }
        for (list, task, project) in [
            ("waiting", "task_id", ""),
            ("held_messages", "to_task", ""),
            ("crossings", "from_task", ""),
            ("proposals", "from_task", "project_id"),
            ("shares", "task_id", "project_id"),
        ] {
            let kept = [
                "id",
                "permission_id",
                "task_id",
                "to_task",
                "from_task",
                "project_id",
                "put_aside",
            ];
            self.rows(
                state,
                list,
                |row| self.org_of(row, task, project),
                |row| bare(row, &kept),
            );
        }
        self.suggestions(state);
        // A link from before links between two organizations were refused shows at both its ends, by numbers alone.
        let links = rows_of(state, "links").into_iter();
        let ours = links.filter(|l| self.holds_task(l, "from") || self.holds_task(l, "to"));
        state["links"] = Value::Array(ours.collect());
        self.requests(state);
        for list in ["kinds", "chat_kinds"] {
            let all = rows_of(state, list).into_iter();
            state[list] = all.filter(|k| usable(&k["orgs"], self.open)).collect();
        }
        self.at_work(state, "/restart/waiting/at_work");
    }

    /// What agents suggest for an agent's notes and skills: it is where that agent is. A task it came from, or goes by, may be in
    /// another organization by now, with its project: then its title stays there.
    fn suggestions(&self, state: &mut Value) {
        self.rows(
            state,
            "suggestions",
            |s| Some(self.at.of_org(s["org"].as_str().unwrap_or(""))),
            |s| bare(s, &["id", "org"]),
        );
        for s in state["suggestions"].as_array_mut().into_iter().flatten() {
            self.hide_end(s, "from_task", &["from_title"]);
            let based_on = s.get_mut("tasks").and_then(Value::as_array_mut);
            for task in based_on.into_iter().flatten() {
                self.hide_end(task, "id", &["title"]);
            }
        }
    }

    /// The requests between goals that this organization's work was asked for, or asks.
    fn requests(&self, answer: &mut Value) {
        let all = rows_of(answer, "requests").into_iter();
        let ours = all.filter_map(|mut r| {
            let (asks, asked) = (
                self.holds_task(&r, "from_task"),
                self.holds_task(&r, "to_task"),
            );
            if !asks && !asked {
                return None;
            }
            self.hide_end(
                &mut r,
                "from_task",
                &["from_title", "from_goal", "from_goal_name"],
            );
            self.hide_end(&mut r, "to_task", &["to_title", "to_goal", "to_goal_name"]);
            Some(r)
        });
        answer["requests"] = Value::Array(ours.collect());
    }

    /// Take the words of one end out of a row, where that end is in another organization.
    fn hide_end(&self, row: &mut Value, end: &str, words: &[&str]) {
        if Self::number(row, end).is_none() || self.holds_task(row, end) {
            return;
        }
        if let Some(row) = row.as_object_mut() {
            for word in words {
                row.remove(*word);
            }
        }
    }

    /// What a restart waits for: work elsewhere is counted by the page, and has no title here.
    fn at_work(&self, answer: &mut Value, list: &str) {
        let rows = answer.pointer_mut(list).and_then(Value::as_array_mut);
        for work in rows.into_iter().flatten() {
            if !self.holds_task(work, "task") {
                work["title"] = json!("");
                work["elsewhere"] = json!(true);
            }
        }
    }
}

/// An answer cut to the open organization. `parts` are the path's, from `api` on.
pub(super) fn cut(
    engine: &Engine,
    method: &str,
    parts: &[&str],
    open: &str,
    mut answer: Value,
) -> R<Value> {
    let ["api", ask @ ..] = parts else {
        return Ok(answer);
    };
    // A change answers with the thing it changed, which is here. These answer with a whole view.
    let view = matches!(
        ask,
        ["restart", ..] | ["settings"] | ["accounts", _, "offer"]
    );
    if method != "GET" && !view {
        return Ok(answer);
    }
    let seen = || engine.placed().map(|at| Seen { at, open });
    match ask {
        ["state"] => {
            seen()?.state(&mut answer);
            // By the account it is from: one that only others may use is theirs.
            let limited = engine.orgs_of_accounts();
            if let Some(reports) = answer["agent_reports"].as_object_mut() {
                reports.retain(|id, _| {
                    limited
                        .get(id)
                        .is_none_or(|orgs| usable(&json!(orgs), open))
                });
            }
        }
        // The page opens a team chat's own organization where its address is followed, so it knows which that is.
        ["rooms"] => {
            let seen = seen()?;
            seen.rows(
                &mut answer,
                "rooms",
                |r| seen.at.of_room(r["id"].as_i64()?),
                |r| bare(r, &["id", "org"]),
            );
        }
        ["tasks"] => {
            let seen = seen()?;
            keep(&mut answer, "tasks", |t| seen.holds_task(t, "id"));
        }
        ["goals"] | ["schedules"] => keep(&mut answer, ask[0], |row| row["org"] == open),
        ["requests"] => seen()?.requests(&mut answer),
        ["hooks"] => keep(&mut answer, "hooks", |h| {
            let id = h["id"].as_str().unwrap_or("").to_string();
            engine.is_open_in(&Thing::Hook(id), open)
        }),
        ["accounts"] => {
            keep(&mut answer, "accounts", |a| usable(&a["orgs"], open));
            used_elsewhere(&mut answer, open);
        }
        // By the account whose program it is.
        ["program-runs"] => {
            let limited = engine.orgs_of_accounts();
            keep(&mut answer, "runs", |r| {
                let orgs = limited.get(r["account"].as_str().unwrap_or(""));
                orgs.is_none_or(|orgs| usable(&json!(orgs), open))
            });
        }
        ["mcp"] => tools(&mut answer, open),
        ["orgs"] => orgs(&mut answer, open),
        ["orgs", _, "workflows"] => answer["elsewhere"] = json!(workflows_elsewhere(open)),
        // What `agent.kinds` and `web.account` can name: the settings are the computer's and hold the words of all.
        ["settings"] | ["accounts", _, "offer"] => {
            settings_accounts(&mut answer, open, &engine.orgs_of_accounts());
        }
        ["restart", ..] => {
            let seen = seen()?;
            seen.at_work(&mut answer, "/waiting/at_work");
            seen.at_work(&mut answer, "/restart/waiting/at_work");
        }
        // What one task has with another, from before it was refused across two organizations.
        ["tasks", _, "links"] => {
            let seen = seen()?;
            for link in answer["links"].as_array_mut().into_iter().flatten() {
                if !seen.holds_task(&link["task"], "id") {
                    link["task"] = bare(&link["task"], &["id", "state", "ended"]);
                }
            }
        }
        ["tasks", _, "requests"] => {
            let seen = seen()?;
            for r in answer["requests"].as_array_mut().into_iter().flatten() {
                seen.hide_end(r, "from_task", &["from_goal"]);
                seen.hide_end(r, "to_task", &["to_goal", "answer"]);
            }
        }
        _ => {}
    }
    Ok(answer)
}

/// The organizations, for the menu that switches: of the others their names, and how much is in them.
fn orgs(answer: &mut Value, open: &str) {
    for org in answer["orgs"].as_array_mut().into_iter().flatten() {
        if org["id"] == open {
            continue;
        }
        let agents = org["agents"].as_array().map_or(0, Vec::len);
        *org = bare(org, &["id", "name", "ok", "builtin", "projects"]);
        org["agents"] = json!(vec![json!({"elsewhere": true}); agents]);
        org["problems"] = json!([]);
    }
}

/// The organizations that are not open, as their files are now.
fn others(open: &str) -> (PathBuf, Vec<crate::orgs::Listed>) {
    let root = crate::orgs::root().unwrap_or_default();
    let others = crate::orgs::list(&root);
    (root, others.into_iter().filter(|o| o.id != open).collect())
}

/// How many workflows of their own the others have.
fn workflows_elsewhere(open: &str) -> usize {
    let (root, others) = others(open);
    others
        .iter()
        .flat_map(|o| crate::workflows::list(&root, &o.id))
        .filter(|w| !w.builtin())
        .count()
}

/// How many named agents of the others run as each account.
fn used_elsewhere(answer: &mut Value, open: &str) {
    let agents: Vec<_> = others(open)
        .1
        .into_iter()
        .flat_map(|o| o.agents)
        .filter_map(|a| a.agent.ok())
        .collect();
    for account in answer["accounts"].as_array_mut().into_iter().flatten() {
        let own_login = account["default"] == true;
        let used = agents.iter().filter(|a| {
            account["id"] == a.account.as_str()
                || own_login && a.account.is_empty() && account["kind"] == a.kind.as_str()
        });
        account["used_elsewhere"] = json!(used.count());
    }
}

/// The live stream as the open organization is told it. Every event is sent, so a page that misses a number knows it
/// missed one; of one about another organization's thing only which task moved and how, so the page counts anew.
pub(super) struct Feed<'a> {
    engine: &'a Engine,
    open: Option<String>,
    /// Whether each task is here, as last read. Read anew once a project may have moved.
    tasks: std::cell::RefCell<HashMap<i64, bool>>,
}

impl<'a> Feed<'a> {
    pub(super) fn new(engine: &'a Engine, open: Option<String>) -> Self {
        Feed {
            engine,
            open,
            tasks: Default::default(),
        }
    }

    /// An event as it is sent. `None`: what is under way elsewhere now, which is not kept and has no number.
    pub(super) fn told(&self, text: String) -> Option<String> {
        let Some(open) = &self.open else {
            return Some(text);
        };
        let event: Value = serde_json::from_str(&text).ok()?;
        if self.is_here(&event, open) {
            return Some(text);
        }
        let numbered = event["id"].as_i64().unwrap_or(0) != 0;
        numbered.then(|| bare(&event, &["id", "ts", "task_id", "kind"]).to_string())
    }

    fn is_here(&self, event: &Value, open: &str) -> bool {
        let data = &event["data"];
        let task = event["task_id"].as_i64().unwrap_or(0);
        if task != 0 {
            let read = || self.engine.is_open_in(&Thing::Task(task), open);
            return *self.tasks.borrow_mut().entry(task).or_insert_with(read);
        }
        self.tasks.borrow_mut().clear();
        // About no task: what names an organization, or something that is in one. The rest is by numbers alone.
        if let Some(org) = data["org"].as_str().or(data["goals"].as_str()) {
            return self.engine.is_open_in(&Thing::Org(org.into()), open);
        }
        if let Some(hook) = data["hook"].as_str() {
            return self.engine.is_open_in(&Thing::Hook(hook.into()), open);
        }
        if let Some(account) = data["agent"].as_str() {
            let limited = self.engine.orgs_of_accounts();
            return limited
                .get(account)
                .is_none_or(|orgs| usable(&json!(orgs), open));
        }
        true
    }
}

/// Refuses setting `web.account` or `web.search = "account"` to an account of another organization, without naming it.
pub(super) fn search_account_refused(
    engine: &Engine,
    open: Option<&str>,
    key: &str,
    value: Option<&str>,
) -> R<()> {
    let Some(open) = open else { return Ok(()) };
    let id = if key == crate::settings::WEB_ACCOUNT {
        value
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
    } else if key == crate::settings::WEB_SEARCH && value == Some("account") {
        crate::settings::Settings::load()
            .ok()
            .and_then(|s| s.get(crate::settings::WEB_ACCOUNT).map(|(v, _)| v))
    } else {
        None
    };
    let Some(id) = id else { return Ok(()) };
    if engine
        .orgs_of_accounts()
        .get(id.trim())
        .is_some_and(|o| !usable(&json!(o), open))
    {
        return Err(no(
            400,
            "not saved: that account is not allowed for this organization. Choose another one",
        ));
    }
    Ok(())
}

/// Hides accounts of other organizations in settings answers, and clears a cross-org `web.account` choice and error.
fn settings_accounts(
    answer: &mut Value,
    open: &str,
    limited: &std::collections::HashMap<String, Vec<String>>,
) {
    for (list, keep) in [
        ("agent_choices", &["word", "account", "orgs"][..]),
        ("search_accounts", &["orgs"][..]),
    ] {
        for row in answer
            .get_mut(list)
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            if !usable(&row["orgs"], open) {
                *row = bare(row, keep);
            }
        }
    }
    let Some(row) = answer["settings"].as_array_mut().and_then(|rs| {
        rs.iter_mut()
            .find(|r| r["key"] == crate::settings::WEB_ACCOUNT)
    }) else {
        return;
    };
    if ["value", "file_value"].iter().any(|k| {
        row[*k]
            .as_str()
            .and_then(|id| limited.get(id.trim()))
            .is_some_and(|o| !usable(&json!(o), open))
    }) {
        row["elsewhere"] = json!(true);
        for k in ["value", "file_value", "file_text"] {
            row[k] = Value::Null;
        }
        answer["search_account_error"] = Value::Null;
    }
}

/// The tools of this computer: whose agents of the open organization have each, and how many others do.
fn tools(answer: &mut Value, open: &str) {
    for tool in answer["tools"].as_array_mut().into_iter().flatten() {
        keep(tool, "agents", |a| a["org"] == open);
    }
    // One that only agents of others have is theirs. Which organizations a key is for is said as an account's are.
    keep(answer, "tools", |t| {
        // One with a key is for the organizations of its key, whoever names it.
        if t["orgs"].as_array().is_some_and(|orgs| !orgs.is_empty()) {
            return usable(&t["orgs"], open);
        }
        let no_one_here = t["agents"].as_array().is_none_or(Vec::is_empty);
        t["every"] == true || !no_one_here || t["elsewhere"] == 0
    });
    let (here, away): (Vec<_>, Vec<_>) = rows_of(answer, "problems")
        .into_iter()
        .partition(|p| p["org"] == open);
    answer["problems"] = Value::Array(here);
    answer["problems_elsewhere"] = json!(away.len());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_of_another_organization_keeps_where_it_is_and_whether_it_waits() {
        let task = json!({"id": 7, "project_id": 2, "state": "idle", "title": "Quokka", "branch": "quokka", "lead_of": 0,
            "last_turn": {"state": "failed", "reason": "quokka"}, "line": null,
            "move": {"who": "maker", "why": "failed", "level": "", "maker": {"kind": "command", "id": 0, "name": "quokka"}, "words": "waiting for quokka"}, "a_field_added_later": "quokka",
            "flow": "{\"waiting\": true, \"step\": \"quokka\", \"running\": {\"action\": \"command\", \"said\": \"quokka\"}}"});
        let kept = bare_task(&task);
        assert!(!kept.to_string().contains("quokka") && !kept.to_string().contains("Quokka"));
        assert_eq!(
            kept,
            json!({"id": 7, "project_id": 2, "state": "idle", "lead_of": 0, "elsewhere": true,
                "last_turn": {"state": "failed"}, "move": {"who": "maker", "why": "failed", "level": ""}, "flow": {"waiting": true, "running": {"action": "command"}}})
        );
        // What its workflow wrote cannot be read: nothing of it is passed on.
        let broken = bare_task(&json!({"id": 7, "flow": "quokka {"}));
        assert_eq!(broken, json!({"id": 7, "elsewhere": true}));
    }

    #[test]
    fn a_list_keeps_what_is_here_and_counts_the_rest() {
        let mut answer =
            json!({"goals": [{"org": "a", "id": 1}, {"org": "b", "id": 2}, {"id": 3}]});
        keep(&mut answer, "goals", |g| g["org"] == "a");
        assert_eq!(
            answer,
            json!({"goals": [{"org": "a", "id": 1}], "elsewhere": 2})
        );
        // An answer that has no such list gets an empty one, not everything.
        let mut none = json!({});
        keep(&mut none, "goals", |_| true);
        assert_eq!(none, json!({"goals": [], "elsewhere": 0}));
    }

    #[test]
    fn a_tool_is_named_where_its_agents_are_and_where_nobody_has_it() {
        let agent = |org: &str| json!({"org": org, "id": "x", "name": org});
        let tool = |id: &str, every: bool, agents: Value| json!({"id": id, "every": every, "agents": agents});
        let mut answer = json!({
            "tools": [
                tool("ours", false, json!([agent("a"), agent("b")])),
                tool("theirs", false, json!([agent("b")])),
                tool("all", true, json!([agent("b")])),
                tool("nobody", false, json!([])),
                {"id": "our key", "every": false, "agents": [], "orgs": ["a", "c"]},
                {"id": "their key", "every": true, "agents": [agent("a")], "orgs": ["c"]},
                {"id": "nobody's key", "every": true, "agents": [], "orgs": []},
            ],
            "problems": [{"org": "a", "problem": "x"}, {"org": "b", "problem": "y"}],
        });
        tools(&mut answer, "a");
        let named = answer["tools"].as_array().unwrap().iter();
        let ids: Vec<_> = named
            .map(|t| (t["id"].as_str().unwrap(), t["elsewhere"].as_u64().unwrap()))
            .collect();
        assert_eq!(
            ids,
            [
                ("ours", 1),
                ("all", 1),
                ("nobody", 0),
                ("our key", 0),
                ("nobody's key", 0)
            ]
        );
        assert_eq!(answer["elsewhere"], 2);
        assert_eq!(answer["problems"], json!([{"org": "a", "problem": "x"}]));
        assert_eq!(answer["problems_elsewhere"], 1);
        assert!(!answer.to_string().contains("\"b\""));
    }

    #[test]
    fn settings_hides_another_orgs_search_account_value_and_error() {
        let limited = std::collections::HashMap::from([("other-acct".into(), vec!["b".into()])]);
        let mut answer = json!({
            "settings": [{"key": "web.account", "value": "other-acct", "file_value": "other-acct", "file_text": "other-acct"}],
            "search_accounts": [{"id": "other-acct", "name": "Secret", "orgs": ["b"], "why": "Secret is signed out"}],
            "search_account_error": "Secret is signed out",
        });
        settings_accounts(&mut answer, "a", &limited);
        let text = answer.to_string();
        assert!(!text.contains("other-acct") && !text.contains("Secret"));
        assert_eq!(answer["settings"][0]["elsewhere"], json!(true));
        assert!(answer["search_account_error"].is_null());
    }

    #[test]
    fn an_account_with_no_organization_named_is_everyones() {
        assert!(
            usable(&Value::Null, "a") && usable(&json!([]), "a") && usable(&json!(["b", "a"]), "a")
        );
        assert!(!usable(&json!(["b"]), "a"));
    }
}
