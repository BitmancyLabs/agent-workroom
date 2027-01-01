//! Tools over the API: the MCP servers of this machine (`agent::mcp`), each a table `[mcp.ID]` of the settings
//! file, listed, added, changed and removed.
//!
//! - `GET /api/mcp` lists every tool: what it is (a program in the sandbox, or a remote server and what it offers,
//!   `services/table.rs`), which named agents name it, in which organization, and what is wrong: a program that is
//!   not found, and each named agent's file that names a tool this machine does not have.
//! - `POST /api/mcp`, `/api/mcp/ID` and `/api/mcp/ID/remove` write the table. A change is checked as a start would
//!   check it, written to the file and to the record (`settings.mcp.add`, `.change`, `.remove`, by "person"); one
//!   the record could not take is taken back.
//! - No request here takes a key, a token or a password, and a value that looks like one is refused, so none reaches
//!   the file or the record. The key a service wants is given on its own (`services/key.rs`), for the address the tool
//!   has then: one that gets another address, or is removed, loses its key.
//! - A tool is used by a task only when its named agent's file names it, or when the person gave it to every agent
//!   (`agents = "every"` of its table). `POST /api/mcp/ID/users` says who may use it, and writes both: the table, and
//!   the named agents' files as their own page does. A new tool is for nobody unless the request says for whom.
//! - Adding or changing a tool, and giving it to more agents, shows "Before you start" again. Taking it back and
//!   removing it ask nothing; it is not removed while a named agent still names it.

use std::sync::Arc;

use super::settings_page::SAVING_SETTINGS;
use super::*;
use crate::orgs::ToolUser;
use crate::settings::{self, McpText, Settings, MCP_KEYS};

/// Every named agent file that can be read, of every organization, that names a tool.
fn users() -> Vec<ToolUser> {
    crate::orgs::root().map_or_else(Vec::new, |root| crate::orgs::tool_users(&root))
}

/// A tool's values from the page's JSON. With `was`, a key the body does not hold keeps its value; a body that
/// gives a `url` and no `command` (or an empty one) makes a remote tool of it (and the other way round), since a
/// tool is one of the two.
fn text_of(body: &Value, was: Option<&McpText>) -> R<McpText> {
    let word = |key: &str| match body.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.trim().to_string())),
        Some(_) => Err(no(400, format!("{key} is a string"))),
    };
    let (name, command, url) = (word("name")?, word("command")?, word("url")?);
    let args = match body.get("args") {
        None | Some(Value::Null) => None,
        Some(Value::Array(words)) => Some(
            words
                .iter()
                .map(|w| w.as_str().map(str::to_string))
                .collect::<Option<Vec<String>>>()
                .ok_or_else(|| no(400, "args is a list of strings"))?,
        ),
        Some(_) => return Err(no(400, "args is a list of strings")),
    };
    let env = match body.get("env") {
        None | Some(Value::Null) => None,
        Some(Value::Object(pairs)) => Some(
            pairs
                .iter()
                .map(|(name, v)| v.as_str().map(|v| (name.clone(), v.to_string())))
                .collect::<Option<Vec<(String, String)>>>()
                .ok_or_else(|| no(400, "env is a table of strings, as {\"NAME\": \"value\"}"))?,
        ),
        Some(_) => {
            return Err(no(
                400,
                "env is a table of strings, as {\"NAME\": \"value\"}",
            ))
        }
    };
    let mut text = was.cloned().unwrap_or_default();
    let set = |v: &Option<String>| v.as_ref().is_some_and(|v| !v.is_empty());
    if set(&url) && !set(&command) {
        text = McpText {
            name: text.name,
            every: text.every,
            key_header: text.key_header,
            orgs: text.orgs,
            ..McpText::default()
        };
    }
    if let Some(name) = name {
        text.name = name;
    }
    if set(&command) && url.is_none() {
        text.url = String::new();
    }
    // A program has no key, and no organizations it is for.
    if set(&command) {
        (text.key_header, text.orgs) = Default::default();
    }
    if let Some(command) = command {
        text.command = command;
    }
    if let Some(url) = url {
        text.url = url;
    }
    if let Some(args) = args {
        text.args = args;
    }
    if let Some(env) = env {
        text.env = env;
    }
    Ok(text)
}

impl Engine {
    /// Every tool of the settings file, with the named agents that name it and what is wrong.
    pub fn mcp_view(&self) -> R<Value> {
        let here = self.agents();
        let users = users();
        let mut problems: Vec<Value> = Vec::new();
        let root = crate::orgs::root().unwrap_or_default();
        for user in &users {
            let file = super::org_files::relative(&root, &user.file);
            if let Some(id) = user
                .tools
                .iter()
                .find(|id| !here.mcp.iter().any(|m| m.id == **id))
            {
                problems.push(json!({
                    "file": file.display().to_string(), "org": user.org, "agent": user.agent,
                    "problem": format!("its tool {id:?} is not in the settings file ([mcp.{id}]), so this agent is not used"),
                }));
            }
        }
        let tools: Vec<Value> = here
            .mcp
            .iter()
            .map(|server| {
                let mut v = server.json();
                if let Some(key) = self.tool_key_told(server) {
                    v["key"] = key;
                }
                if let Some(sign_in) = self.sign_in_told(server) {
                    v["sign_in"] = sign_in;
                }
                v["name"] = json!(here.mcp_names.get(&server.id));
                v["every"] = json!(here.mcp_every.contains(&server.id));
                if let agent::mcp::Transport::Http { url, .. } = &server.transport {
                    v["offers"] = self.service_view(&server.id, url).unwrap_or(Value::Null);
                }
                v["agents"] = users
                    .iter()
                    // Those that are used: an agent that also names a tool this machine does not have is not.
                    .filter(|u| {
                        u.tools.contains(&server.id)
                            && u.tools
                                .iter()
                                .all(|id| here.mcp.iter().any(|m| m.id == *id))
                    })
                    .map(|u| json!({"org": u.org, "id": u.agent, "name": u.name}))
                    .collect();
                // As the agent every project runs would be shown it. A project with tool folders of its own may
                // find a program this one does not.
                match here
                    .every
                    .clone()
                    .with_mcp(std::slice::from_ref(server), &self.home)
                {
                    Ok(entry) => {
                        v["ok"] = json!(true);
                        if let Some(shown) = entry.mcp.first().filter(|m| !m.command.is_empty()) {
                            v["in_sandbox"] = json!(shown.command);
                        }
                    }
                    Err(why) => {
                        v["ok"] = json!(false);
                        v["problem"] = json!(why);
                    }
                }
                v
            })
            .collect();
        Ok(json!({
            "tools": tools,
            "problems": problems,
            "file": settings::file_path().map(|p| p.display().to_string()),
            "keys": MCP_KEYS,
            "problem": self.agents_problem(),
            "consent_needed": self.require_consent().is_err(),
        }))
    }

    /// Write the settings file as `after` says, when the program would start with it, and write the change to the
    /// record. A change the record could not take is taken back. With `changed`, the tool of that id was changed or
    /// taken out: every "always allow" answer for one of its tools (`mcp__ID__...`), of a task or of a project, is
    /// taken out with it, since it was given for what the tool was, and the record says how many.
    pub(super) fn save_mcp(
        self: &Arc<Self>,
        before: &Settings,
        after: &Settings,
        action: &str,
        detail: Value,
        changed: Option<&str>,
    ) -> R<PathBuf> {
        // With this Workroom's own data folder, which a flag may have named: a program is not shown from inside it.
        let user_home = crate::paths::user_home();
        settings::accounts_of(after, user_home.as_deref(), &self.home, &[])
            .and_then(|accounts| {
                let kept = settings::kept_places(&accounts, &|name| after.var(name));
                settings::mcp_of(after, user_home.as_deref(), &self.home, &kept)
            })
            .map_err(|why| no(400, format!("not saved: {why}")))?;
        let change = super::settings_page::SettingsChange {
            check_key: None,
            action,
            subject: "settings",
            detail,
        };
        // Before the file: an answer that cannot be taken out keeps the tool as it was. One taken out for a change
        // the file then does not take asks again, which is the safe side.
        self.save_settings_with(before, after, change, |detail| {
            if let Some(id) = changed {
                let every = |s: &Settings| s.mcp_text(id).is_some_and(|t| t.every);
                let every = every(before) || every(after);
                detail["grants_dropped"] = json!(self.drop_tool_grants(id, every)?);
            }
            Ok(())
        })
    }

    /// The tool whose change since `asked` (a time) means a request of the task `task_id` for `tool` is not to be
    /// allowed always: for `mcp__ID__...`, that tool; for an ACP agent's request (`acp:...`), any tool the task has.
    /// The answer given always was for what the tool was when the person read the request.
    pub(crate) fn tool_changed_since(
        &self,
        tool: &str,
        task_id: i64,
        asked: i64,
    ) -> R<Option<String>> {
        // A change of the file that nothing has read yet counts too: it is taken up first.
        self.agents();
        self.taking_back.known()?;
        let server = tool.strip_prefix("mcp__");
        let server = server.map(|rest| rest.split("__").next().unwrap_or(""));
        // A search through an account is kept there by its own name (`taken_up::search_through`).
        let search = Some(tool).filter(|t| t.starts_with(taken_up::SEARCH_THROUGH));
        let row = if let Some(id) = server.or(search) {
            self.db(|c| {
                db::one(
                    c,
                    "SELECT id FROM mcp_changes WHERE id = ?1 AND ts >= ?2",
                    params![id, asked],
                )
            })?
        } else if tool.starts_with("acp:") {
            self.db(|c| {
                db::one(
                    c,
                    "SELECT m.id AS id FROM mcp_changes m JOIN tasks t ON t.id = ?1 WHERE m.ts >= ?2 AND \
                     (m.who = 'every' OR instr(',' || t.agent_tools || ',', ',' || m.id || ',') > 0) LIMIT 1",
                    params![task_id, asked],
                )
            })?
        } else {
            None
        };
        Ok(row.and_then(|r| r["id"].as_str().map(str::to_string)))
    }

    /// The tools changed, taken out or given to every agent in the settings file by something other than this page (a
    /// text editor, `workroom config`), seen when the file is read again or at a start, each with whether it is or was every
    /// agent's: their "always allow" answers go as a change here takes them, and the record says how many. A change
    /// made here has taken them already, and is not said twice.
    pub(crate) fn tools_changed_by_hand(&self, changed: &[(String, bool)], why: &str) -> R<()> {
        for (id, every) in changed {
            match self.drop_tool_grants(id, *every)? {
                0 => {}
                n => {
                    self.happened(
                        "workroom",
                        "settings.mcp.grants_dropped",
                        "settings",
                        json!({"id": id, "grants_dropped": n, "why": why}),
                    );
                }
            }
        }
        Ok(())
    }

    /// The tool `id` as the file `s` has it, read and checked: what the record and the answer show.
    pub(super) fn mcp_in(&self, s: &Settings, id: &str) -> R<Value> {
        let text = s.mcp_text(id).unwrap_or_default();
        let server = text
            .server(id)
            .map_err(|why| no(400, format!("not saved: [mcp.{id}]: {why}")))?;
        let mut shown = server.json();
        if !text.name.is_empty() {
            shown["name"] = json!(text.name);
        }
        if text.every {
            shown["every"] = json!(true);
        }
        Ok(shown)
    }

    /// A new tool: `{"name", "command", "args", "env"}` or `{"name", "url"}`, with its `id` or one made from the name,
    /// and `users` as [`Engine::set_mcp_users`] takes them. Without `users` it is for nobody yet.
    pub fn add_mcp(self: &Arc<Self>, body: &Value, open: Option<&str>) -> R<Value> {
        let mut text = text_of(body, None)?;
        let users = match body.get("users") {
            None | Some(Value::Null) => None,
            Some(users) => Some(Wanted::of(users)?),
        };
        let _one = lock(&SAVING_SETTINGS);
        let before = Settings::load().map_err(unusable)?;
        let id = match body["id"].as_str().unwrap_or("").trim() {
            "" => free_id(&text, |id| before.mcp_text(id).is_some()),
            id => id.to_string(),
        };
        agent::mcp::id_ok(&id).map_err(|why| no(400, why))?;
        if before.mcp_text(&id).is_some() {
            return Err(no(409, format!("there is a tool {id} already")));
        }
        // Every agent asked for is looked at before anything is written.
        let changes = match &users {
            Some(wanted) => {
                text.every = wanted.every;
                self.agents_to_change(&id, wanted, open)?
            }
            None => Vec::new(),
        };
        let mut after = before.clone();
        after.put_mcp(&id, Some(&text));
        let shown = self.mcp_in(&after, &id)?;
        let given_to_all = text.every.then_some(id.as_str());
        let file = self.save_mcp(
            &before,
            &after,
            "settings.mcp.add",
            shown.clone(),
            given_to_all,
        )?;
        self.change_agents(&id, &changes)?;
        let consent_needed = self.require_consent().is_err();
        let mut said = format!("{} saved to {}.", called(&text, &id), file.display());
        // An agent of another organization whose file named it before it was there: left as it is, and said.
        let named = users_of(&id).filter(|u| open.is_some_and(|open| u.org != open));
        let away = if text.every { 0 } else { named.count() };
        if !text.every && changes.is_empty() && away == 0 {
            said.push_str(" No agent may use it yet: say who may, under Tools.");
        }
        match away {
            0 => {}
            1 => said.push_str(
                " An agent of another organization has it too: its file named it before it was there.",
            ),
            n => said.push_str(&format!(
                " {n} agents of other organizations have it too: their files named it before it was there."
            )),
        }
        if consent_needed {
            said.push_str(" \"Before you start\" asks you again before the next agent starts.");
        }
        Ok(json!({"ok": true, "tool": shown, "said": said, "consent_needed": consent_needed}))
    }

    /// A tool changed in place. A key the body leaves out stays as it is. Who may use it is not changed here
    /// ([`Engine::set_mcp_users`]).
    pub fn change_mcp(self: &Arc<Self>, id: &str, body: &Value) -> R<Value> {
        let _one = lock(&SAVING_SETTINGS);
        let before = Settings::load().map_err(unusable)?;
        let was = before.mcp_text(id).ok_or_else(|| not_found("tool", id))?;
        let text = text_of(body, Some(&was))?;
        if text == was {
            return Ok(json!({"ok": true, "same": true, "tool": self.mcp_in(&before, id)?}));
        }
        // Another name is the same tool: what was allowed always for it stays.
        let same_tool = McpText {
            name: was.name.clone(),
            ..text.clone()
        } == was;
        let mut after = before.clone();
        after.put_mcp(id, Some(&text));
        let shown = self.mcp_in(&after, id)?;
        let file = self.save_mcp(
            &before,
            &after,
            "settings.mcp.change",
            shown.clone(),
            (!same_tool).then_some(id),
        )?;
        let consent_needed = self.require_consent().is_err();
        let mut said = format!(
            "{} saved to {}. Tasks that use it get it as it is now, from their next turn.",
            called(&text, id),
            file.display()
        );
        // A key is for the address it was given for.
        if was.url != text.url
            && self.drop_key_of(id, &was, &mut said)
            && !text.key_header.is_empty()
        {
            said.push_str(" Give it one for the new address.");
        }
        if consent_needed {
            said.push_str(" \"Before you start\" asks you again before the next agent starts.");
        }
        Ok(json!({"ok": true, "tool": shown, "said": said, "consent_needed": consent_needed}))
    }

    /// Who may use a tool: `{"every": true}` for every agent, else `{"agents": [{"org", "id"}, ...]}`, exactly these
    /// named agents (none: nobody). With `every` and no `agents`, the named agents' files stay as they are, so what was
    /// picked is there again when it is not for every agent any more. The same is written as an agent's own page
    /// writes: each agent's file, by [`Engine::change_named_agent`], with its entry in the record. Asked from one
    /// organization (`open`), which is shown its own agents only, those of the others keep it or not as they did.
    pub fn set_mcp_users(self: &Arc<Self>, id: &str, body: &Value, open: Option<&str>) -> R<Value> {
        let wanted = Wanted::of(body)?;
        let _one = lock(&SAVING_SETTINGS);
        let before = Settings::load().map_err(unusable)?;
        let was = before.mcp_text(id).ok_or_else(|| not_found("tool", id))?;
        let changes = self.agents_to_change(id, &wanted, open)?;
        if was.every != wanted.every {
            let mut after = before.clone();
            let text = McpText {
                every: wanted.every,
                ..was
            };
            after.put_mcp(id, Some(&text));
            let detail = json!({"id": id, "every": wanted.every});
            // Given to every agent: what an ACP agent was allowed always was answered when it had no such tool.
            // Taken back from every agent: an "always allow" goes with it, as it does when an agent's file loses
            // the tool (`change_named_agent`), so that one given the tool again later asks first.
            self.save_mcp(&before, &after, "settings.mcp.users", detail, Some(id))?;
        }
        self.change_agents(id, &changes)?;
        Ok(json!({"ok": true, "consent_needed": self.require_consent().is_err()}))
    }

    /// The named agents whose files are to change so that exactly the wanted ones name the tool `id`, each as its
    /// organization, its id and its file's new values. All are read here, before anything is written; one that
    /// cannot be read refuses the whole change.
    fn agents_to_change(
        &self,
        id: &str,
        wanted: &Wanted,
        open: Option<&str>,
    ) -> R<Vec<(String, String, Value)>> {
        let Some(agents) = &wanted.agents else {
            return Ok(Vec::new());
        };
        let has: Vec<(String, String)> = users_of(id).map(|u| (u.org, u.agent)).collect();
        let gives = agents.iter().filter(|a| !has.contains(a));
        let takes = has.iter().filter(|a| !agents.contains(a));
        takes
            .chain(gives)
            .filter(|(org, _)| open.is_none_or(|open| org == open))
            .map(|(org, agent)| {
                let mut a = super::agents_page::named_agent(org, agent)?;
                if a.tools.iter().any(|t| t == id) {
                    a.tools.retain(|t| t != id);
                } else {
                    a.tools.push(id.to_string());
                }
                a.check()
                    .map_err(|why| no(400, format!("{}: {why}", a.name)))?;
                Ok((org.clone(), agent.clone(), a.json()))
            })
            .collect()
    }

    fn change_agents(&self, id: &str, changes: &[(String, String, Value)]) -> R<()> {
        for (n, (org, agent, file)) in changes.iter().enumerate() {
            self.change_named_agent(org, agent, file).map_err(|e| {
                no(
                    e.status,
                    format!(
                        "the agent {agent} could not be changed: {}. Of {} agents to change for the tool {id}, {n} \
                         are changed",
                        e.text,
                        changes.len()
                    ),
                )
            })?;
        }
        Ok(())
    }

    /// A tool taken out of the file. Refused while a named agent's file names it: that agent would be left out, and
    /// its tasks would not start. Asked from one organization (`open`), those of the others are counted, not named.
    pub fn remove_mcp(self: &Arc<Self>, id: &str, open: Option<&str>) -> R<Value> {
        let _one = lock(&SAVING_SETTINGS);
        let before = Settings::load().map_err(unusable)?;
        let was = before.mcp_text(id).ok_or_else(|| not_found("tool", id))?;
        let (here, away): (Vec<ToolUser>, Vec<ToolUser>) =
            users_of(id).partition(|u| open.is_none_or(|open| u.org == open));
        let mut named: Vec<String> = here
            .into_iter()
            .map(|u| {
                if u.org == crate::orgs::DEFAULT {
                    u.agent
                } else {
                    format!("{}/{}", u.org, u.agent)
                }
            })
            .collect();
        let agents = match named.len() {
            0 => "",
            1 => "the named agent ",
            _ => "the named agents ",
        };
        match away.len() {
            0 => {}
            1 => named.push("an agent of another organization".into()),
            n => named.push(format!("{n} agents of other organizations")),
        }
        if !named.is_empty() {
            return Err(no(
                409,
                format!(
                    "the tool {id} is named by {agents}{}: take it back first, under \"Who may use it\" on the Tools page",
                    named.join(", "),
                ),
            ));
        }
        let shown = self
            .mcp_in(&before, id)
            .unwrap_or_else(|_| json!({"id": id}));
        let mut after = before.clone();
        after.put_mcp(id, None);
        let file = self.save_mcp(&before, &after, "settings.mcp.remove", shown, Some(id))?;
        let mut said = format!("{} taken out of {}.", called(&was, id), file.display());
        self.drop_key_of(id, &was, &mut said);
        Ok(json!({"ok": true, "said": said}))
    }

    /// Delete the key or the sign-in of a tool that is gone, or is another now, and say so. Whether there was one.
    fn drop_key_of(&self, id: &str, was: &McpText, said: &mut String) -> bool {
        match self.drop_sign_in(id, was) {
            Ok(None) => {}
            Ok(Some(one)) => {
                said.push_str(" The sign-in to it is deleted from this computer.");
                if let Some(one) = one {
                    super::services::tell(one);
                }
                return true;
            }
            Err(why) => {
                said.push_str(&format!(" But the sign-in to it is still there: {why}."));
                return true;
            }
        }
        match self.drop_tool_key(id, was) {
            Ok(false) => false,
            Ok(true) => {
                said.push_str(" Its key is deleted from this computer.");
                true
            }
            Err(why) => {
                said.push_str(&format!(" But its key is still there: {why}."));
                true
            }
        }
    }
}

/// The named agents whose files name a tool.
fn users_of(id: &str) -> impl Iterator<Item = ToolUser> + '_ {
    let all = users().into_iter();
    all.filter(move |u| u.tools.iter().any(|t| t == id))
}

/// What a person calls a tool: its name, else its id.
fn called(text: &McpText, id: &str) -> String {
    match text.name.trim() {
        "" => format!("Tool {id}"),
        name => name.to_string(),
    }
}

/// Who may use a tool, as a request says it.
struct Wanted {
    every: bool,
    /// Exactly these named agents, by organization and id; none said: their files stay as they are.
    agents: Option<Vec<(String, String)>>,
}

impl Wanted {
    fn of(body: &Value) -> R<Wanted> {
        const SHAPE: &str =
            "who may use it is {\"every\": true}, or {\"agents\": [{\"org\", \"id\"}, ...]}";
        let every = match body.get("every") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(every)) => *every,
            Some(_) => return Err(no(400, SHAPE)),
        };
        let agents = match body.get("agents") {
            None | Some(Value::Null) => None,
            Some(Value::Array(list)) => {
                let one = |a: &Value| {
                    Some((
                        a["org"].as_str()?.to_string(),
                        a["id"].as_str()?.to_string(),
                    ))
                };
                let mut agents: Vec<(String, String)> = list
                    .iter()
                    .map(one)
                    .collect::<Option<_>>()
                    .ok_or_else(|| no(400, SHAPE))?;
                agents.sort();
                agents.dedup();
                Some(agents)
            }
            Some(_) => return Err(no(400, SHAPE)),
        };
        // A request that says neither would take the tool from nobody and give it to nobody: a slip, not a wish.
        if !every && agents.is_none() {
            return Err(no(400, SHAPE));
        }
        Ok(Wanted { every, agents })
    }
}

/// An id for a new tool that has none: made from its name, else from its address or program, with a number when it is
/// `taken` or one Workroom keeps.
fn free_id(text: &McpText, taken: impl Fn(&str) -> bool) -> String {
    let from = [&text.name, &text.url, &text.command]
        .into_iter()
        .find(|t| crate::agent_files::plain_id(t).is_some())
        .map_or("", |t| t.trim_start_matches("https://"));
    let id = crate::agent_files::id_from(from);
    let base = if agent::mcp::id_ok(&id).is_ok() {
        id
    } else {
        let short: String = id.chars().take(24).collect();
        format!("tool-{}", short.trim_matches('-'))
    };
    if !taken(&base) {
        return base;
    }
    (2..)
        .map(|n| {
            let front: String = base.chars().take(28).collect();
            format!("{}-{n}", front.trim_end_matches('-'))
        })
        .find(|id| !taken(id))
        .unwrap_or(base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_keeps_what_the_body_leaves_out_and_a_tool_stays_one_of_the_two() {
        let was = McpText {
            command: "/opt/mcp/docs-server".into(),
            args: vec!["--root".into(), "/srv/docs".into()],
            env: vec![("DOCS_LANG".into(), "en".into())],
            name: "Our papers".into(),
            every: true,
            ..McpText::default()
        };
        let more = text_of(&json!({"args": ["--root", "/srv/other"]}), Some(&was)).unwrap();
        assert_eq!(more.args, ["--root", "/srv/other"]);
        assert_eq!(
            (more.command.as_str(), &more.env),
            ("/opt/mcp/docs-server", &was.env)
        );
        let cleared = text_of(&json!({"env": {}, "args": []}), Some(&was)).unwrap();
        assert!(cleared.env.is_empty() && cleared.args.is_empty());
        // Made remote: the program and its words go with it; its name, and whom it is for, stay.
        let remote = text_of(&json!({"url": "https://mcp.example.com/mcp"}), Some(&was)).unwrap();
        assert_eq!(
            remote,
            McpText {
                url: "https://mcp.example.com/mcp".into(),
                name: "Our papers".into(),
                every: true,
                ..McpText::default()
            }
        );
        // The page sends both keys, the program's empty: the same.
        let emptied = text_of(
            &json!({"command": "", "url": "https://mcp.example.com/mcp"}),
            Some(&was),
        )
        .unwrap();
        assert_eq!(emptied, remote);
        let back = text_of(&json!({"command": "docs-server"}), Some(&remote)).unwrap();
        assert_eq!(
            (back.command.as_str(), back.url.as_str()),
            ("docs-server", "")
        );
        // A service keeps how it takes its key, at another address too: the key itself is for the old one. A program has none.
        let keyed = McpText {
            key_header: "x-api-key".into(),
            orgs: "default".into(),
            ..remote.clone()
        };
        let moved = text_of(&json!({"url": "https://other.example/mcp"}), Some(&keyed)).unwrap();
        assert_eq!(
            (moved.key_header.as_str(), moved.orgs.as_str()),
            ("x-api-key", "default")
        );
        assert_eq!(
            text_of(&json!({"command": "docs-server"}), Some(&keyed)).unwrap(),
            back
        );
        // Both given is kept as given, and refused where a tool is checked.
        let both = text_of(
            &json!({"command": "/opt/x", "url": "https://mcp.example.com"}),
            None,
        )
        .unwrap();
        assert!(!both.command.is_empty() && !both.url.is_empty());
        for bad in [
            json!({"command": 7}),
            json!({"args": "--root /srv"}),
            json!({"args": [1]}),
            json!({"env": ["A"]}),
            json!({"env": {"A": 1}}),
        ] {
            assert_eq!(text_of(&bad, None).unwrap_err().status, 400, "{bad}");
        }
    }

    #[test]
    fn who_may_use_a_tool_is_said_in_full_or_refused() {
        let every = Wanted::of(&json!({"every": true})).unwrap();
        assert!(every.every && every.agents.is_none());
        let nobody = Wanted::of(&json!({"agents": []})).unwrap();
        assert_eq!((nobody.every, nobody.agents), (false, Some(vec![])));
        let twice =
            json!({"agents": [{"org": "default", "id": "bo"}, {"org": "default", "id": "bo"}]});
        assert_eq!(Wanted::of(&twice).unwrap().agents.unwrap().len(), 1);
        for bad in [
            json!({}),
            json!({"every": false}),
            json!({"every": "yes"}),
            json!({"agents": "every"}),
            json!({"agents": ["bo"]}),
        ] {
            assert_eq!(Wanted::of(&bad).err().map(|e| e.status), Some(400), "{bad}");
        }
    }

    #[test]
    fn a_tool_without_an_id_gets_one_from_its_name() {
        let named = |name: &str, url: &str| McpText {
            name: name.into(),
            url: url.into(),
            ..McpText::default()
        };
        let free = |text: &McpText, taken: &[&str]| free_id(text, |id| taken.contains(&id));
        let papers = named("Our papers", "");
        assert_eq!(free(&papers, &[]), "our-papers");
        assert_eq!(
            free(&papers, &["our-papers", "our-papers-2"]),
            "our-papers-3"
        );
        assert_eq!(
            free(&named("", "https://a.example/mcp"), &[]),
            "a-example-mcp"
        );
        assert_eq!(
            free(&named("文書", "https://a.example/mcp"), &[]),
            "a-example-mcp"
        );
        // Names Workroom or an agent program keeps, and one that is too long, still make an id that may be used.
        let long = "A very long name for a tool that goes on and on";
        for name in ["Workroom", "workspace", long] {
            let id = free(&named(name, ""), &[]);
            assert!(agent::mcp::id_ok(&id).is_ok(), "{name}: {id}");
            let next = free(&named(name, ""), &[&id]);
            assert!(agent::mcp::id_ok(&next).is_ok() && next != id, "{next}");
        }
    }
}
