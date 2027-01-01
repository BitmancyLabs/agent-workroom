//! Which agent a task runs as, as the settings say now, and what its rules and grants allow it.

use super::taken_up::Picture;
use super::*;
use crate::settings::sandbox_off::{Began, Runs};

impl Engine {
    /// A quick chat is in no project, so what its project is offered does not say whose organization's logins it may
    /// use: an account that only other organizations may use is refused by the organization of the chat.
    pub(super) fn login_in_org(&self, account: &str, org: &str) -> R<()> {
        let org = if org.is_empty() {
            crate::orgs::DEFAULT
        } else {
            org
        };
        if self.agents().may_use(account, org) {
            return Ok(());
        }
        Err(no(
            409,
            format!(
                "{} is an account that only other organizations may use: choose another, or change which organizations may use it on the Accounts page",
                self.account_name(account)
            ),
        ))
    }

    /// [`Engine::login_in_org`] for a quick chat; any other task goes by what its project is offered. The chats' folder
    /// is offered every account there is, so nothing runs in a chat, or moves to another account, without this. A
    /// project's coordinator speaks in a chat too, which is the project's, wherever that is now.
    pub(super) fn chat_may_use(&self, task: &rows::Task, account: &str) -> R<()> {
        if !self.is_chats_project(task.project_id) {
            return Ok(());
        }
        if task.lead_of == 0 {
            return self.login_in_org(account, &task.org);
        }
        let project = self.row("projects", task.lead_of)?;
        self.login_in_org(account, &self.org_of_project(&project))
    }

    /// The agents as good settings have them, and which of their words are none of the setting's.
    fn agents_of(
        &self,
        settings: &crate::settings::Settings,
        projects: &[PathBuf],
    ) -> Result<(crate::settings::Agents, Option<String>), String> {
        crate::settings::check_all(settings, None)?;
        let user_home = crate::paths::user_home();
        let agents = crate::settings::Agents::of(settings, user_home.as_deref(), &self.home)?;
        // The projects this Workroom knows, besides the file's own: no login folder is in one.
        crate::settings::logins_outside(&agents, projects)?;
        Ok((agents, crate::settings::word_warnings(settings)))
    }

    /// Every agent as the settings file says now. The file is read again when it has changed since the last read,
    /// whoever changed it (this page, `workroom config`, a text editor), so a change needs no restart: a turn that
    /// starts after it runs with it. A file that cannot be used leaves the agents as they were, and says why
    /// (`agents_problem`).
    ///
    /// This is called from everywhere, also with locks held (the line's, the offers', the one for saving the
    /// settings), and any call may be the first to see a change. So it takes no lock but the agents', the database's
    /// and the record's, which nobody holds while calling it. What else a change sets off goes to a thread of its own
    /// (`settle_soon`), never here.
    ///
    /// What a change takes back (`tools_changed_by_hand`, `projects_moved`) is gone before anyone has the changed
    /// agents: whoever asks meanwhile waits for the one that does it ([`taking_back`]), who needs no other locks than
    /// those named here.
    pub(crate) fn agents(&self) -> Arc<crate::settings::Agents> {
        let seen = Seen::of_settings();
        {
            let now = lock(&self.agents);
            if now.0 == seen {
                let agents = now.1.clone();
                self.half_saved.in_force(&now.1);
                // The agents' lock first: the one that takes back asks for the agents too.
                drop(now);
                self.taking_back.wait();
                return agents;
            }
        }
        // Read before the agents are locked: the database has a lock of its own. When it cannot be read, the file is
        // not taken yet (the projects' rule could not be asked): the agents stay as they were, and it is read again
        // on the next call.
        let projects = match self.project_folders() {
            Ok(projects) => projects,
            Err(e) => {
                eprintln!(
                    "workroom: the settings file changed, but the projects could not be read to check it, so agents \
                     keep the settings from before for now: {}",
                    e.text
                );
                let agents = lock(&self.agents).1.clone();
                self.taking_back.wait();
                return agents;
            }
        };
        let (mut now, taking) = loop {
            self.taking_back.wait();
            let now = lock(&self.agents);
            if let Some(taking) = self.taking_back.begin() {
                break (now, taking);
            }
        };
        let seen = Seen::of_settings();
        if now.0 == seen {
            self.half_saved.in_force(&now.1);
            return now.1.clone();
        }
        let Some(read) = self.half_saved.read_whole(&seen) else {
            return now.1.clone();
        };
        let read = read.and_then(|s| self.agents_of(&s, &projects));
        now.0 = seen;
        let read_anew = read.is_ok();
        match read {
            Ok((agents, words)) => {
                self.taking_back.set(false);
                now.1 = Arc::new(agents);
                // A word that is none of its setting's is used as its narrowest, and said.
                now.2 = words;
            }
            Err(why) => {
                let said = format!("The settings file changed but cannot be used, so agents keep the settings from before: {why}");
                eprintln!("workroom: {said}");
                now.2 = Some(said);
            }
        }
        let agents = now.1.clone();
        // After the agents' lock: the database has a lock of its own.
        drop(now);
        // Done before anyone runs with the changed tool; it takes the database's and the record's lock, no other.
        self.take_back_rest();
        drop(taking);
        if read_anew {
            self.settle_soon();
        }
        agents
    }

    /// Take back what was allowed for a tool, or in an organization, that is not what it was in the settings of now: when
    /// they change, and at the start, before anything runs, for a change made before it. What fails is done again at the
    /// clock's next look, and no answer kept is used until then.
    pub(super) fn take_back_rest(&self) {
        // Another thread that does it now leaves nothing, or what the next look finds.
        let taking = self.taking_back.begin();
        if taking.is_none() || self.taking_back.holds() {
            return;
        }
        if let Err(e) = page_reads::writing(|| self.take_back_now()) {
            eprintln!("workroom: a change of the settings file could not be taken up, so nothing always allowed holds until it is: {}", e.text);
        }
    }

    fn take_back_now(&self) -> R<()> {
        let agents = lock(&self.agents).1.clone();
        let now = Picture::of(&agents, &self.home).map_err(|e| no(500, e))?;
        if let Some(was) = self.db(Picture::kept)?.filter(|was| *was != now) {
            // Workroom started on a blank file: it may have been caught while it was being saved.
            if agents.of_blank && self.half_saved.may_be_full_yet() {
                return Ok(());
            }
            let why = if was.key != now.key {
                "what tells whether the tool was changed is lost (answers.key in the data folder), so it counts as changed"
            } else {
                "the tool, or whether every agent has it, was changed in the settings file outside this page, or the \
                 account that searches was removed or signs in from another place"
            };
            self.tools_changed_by_hand(&was.changed_tools(&now), why)?;
            self.projects_moved(&was.moved(&now))?;
        }
        // What is called here asks for the agents, and may have taken back for a newer file: that one's picture stays.
        if Arc::ptr_eq(&agents, &lock(&self.agents).1) {
            self.db(|c| now.keep(c))?;
            self.taking_back.set(true);
        }
        Ok(())
    }

    /// Whether `host:port` is this program's own page: its port, on a name or address of this machine that the page
    /// may listen on (loopback, `localhost`, every address, the host it was started with, any address of this
    /// machine when that is every address, or a name whose addresses are among these). A model server's address must never be this page, which answers an agent's requests and
    /// takes no password from this machine.
    pub(crate) fn is_this_page(&self, host: &str, port: u16) -> bool {
        let started = |key: &str| {
            self.cfg
                .settings_at_start
                .iter()
                .find(|r| r.key == key)
                .and_then(|r| r.value.clone())
                .filter(|v| !v.is_empty())
        };
        let page_port = self
            .cfg
            .page_port
            .or_else(|| started("port").and_then(|p| p.parse::<u16>().ok()))
            .unwrap_or(crate::settings::DEFAULT_PORT);
        port == page_port && names_the_page(host, port, started("host").as_deref())
    }

    /// Why the settings file as it is now is not what agents run with, when it is not: a whole sentence, which the
    /// page shows as it is.
    pub(crate) fn agents_problem(&self) -> Option<String> {
        self.agents();
        lock(&self.agents).2.clone()
    }

    /// The agent for work on the project in `dir`: with the project's own settings, when it has some, else with the
    /// settings of every project.
    pub(crate) fn agent_for(&self, dir: &str) -> AgentEntry {
        self.agents().for_dir(dir).clone()
    }

    /// The agents a person may choose for a task on the project in `dir`: the one the project runs first, then the
    /// others `agent.kinds` names, each built with the project's settings.
    pub(crate) fn agents_offered(&self, dir: &str) -> Vec<AgentEntry> {
        self.agents().offered(dir).into_iter().cloned().collect()
    }

    /// The agent of the kind named by its word, as offered for a task on the project in `dir`. The empty word is the
    /// project's own.
    pub(crate) fn agent_of_kind(&self, dir: &str, kind: &str) -> Option<AgentEntry> {
        self.agents().of_kind(dir, kind).cloned()
    }

    /// The agent of a task, as who it is and what its settings say: the kind chosen for the task, with its
    /// project's settings, without its tools. A task whose project cannot be read gets no agent: a project's rules
    /// may be narrower than the others', so none are guessed. Nor does a task whose kind is no longer offered: it
    /// does not run with another's sign-in and network list instead. Whatever builds a sandbox or a turn takes
    /// [`Engine::task_agent`], which adds the tools; a tool that is gone does not change who the agent is, the
    /// record's actor, or its rules.
    /// Refused, before anything is set up, when the task runs as the default login of a machine with no agent
    /// program: the person reads at once what to install or add. A fault in the task's agent is said by the turn.
    pub(crate) fn has_a_program(&self, task_id: i64) -> R<()> {
        match self.agent_of_task(task_id) {
            Ok(agent) if !agent.program_found() => Err(no(409, no_program_said())),
            _ => Ok(()),
        }
    }

    pub(crate) fn agent_of_task(&self, task_id: i64) -> R<AgentEntry> {
        self.agent_of_task_as(task_id, None)
    }

    /// The same, were it to run as `kind`: the agent it was made to run as, while a step has put another on it.
    pub(super) fn agent_of_task_as(&self, task_id: i64, kind: Option<&str>) -> R<AgentEntry> {
        let task = self.task(task_id)?;
        let project = self.project(task.project_id)?;
        let kind = kind.unwrap_or(task.kind.as_str());
        let mut agent = self
            .agent_of_kind(project.folder(), kind)
            .ok_or_else(|| no(409, self.turned_off_words(kind)))?;
        self.chat_may_use(&task, &agent.id)?;
        // Its organization and its workspace, and those of the other projects it changes, may hold its rules stricter than
        // the settings, never looser.
        agent.rules = self.holds_task(&task)?.rules(&agent.rules);
        // The settings of the other projects that the task changes too hold it as well, and with it a side question about it.
        self.held_to_parts(together::whose_parts(&task), agent)
    }

    /// What a task's page shows when the settings no longer offer what it runs as, so it cannot take a turn: what it
    /// runs as, and who took it out of the agents a person may choose and when, as the record has it
    /// ([`Engine::agent_turned_off`]). For a quick chat on an account that only other organizations may use now, that
    /// (`elsewhere`). None while the task can run.
    pub(crate) fn agent_off(&self, task_id: i64) -> Option<Value> {
        let task = self.task(task_id).ok()?;
        let project = self.project(task.project_id).ok()?;
        let mut off = match self.agent_of_kind(project.folder(), &task.kind) {
            Some(agent) if self.chat_may_use(&task, &agent.id).is_ok() => return None,
            Some(agent) => {
                json!({"kind": agent.id, "name": self.account_name(&agent.id), "elsewhere": true})
            }
            None => self.agent_turned_off(&task.kind),
        };
        // The person can move it to another agent in place (`set_runs_as`), unless a step of its workflow put a named
        // agent of its own on it: that agent's file says what it runs as.
        let row = self.row("tasks", task_id).ok()?;
        let step = super::runs_as::step_agent(&row);
        off["movable"] = json!(step.is_none());
        if let Some(step) = step {
            off["step_agent"] = step;
        }
        Some(off)
    }

    /// The last change in the record that took `kind` out of the agents a person may choose for a task: a change of
    /// `agent.kinds` that no longer names it (made on the page or with `workroom config`), or the removal of the
    /// account of that id. Gives `kind`, its name as a person reads it, the setting it is turned on with, and, when
    /// the record has such a change and nothing after it named the word again, the entry's time, actor, action and
    /// `via`. No time means the record has no such change: the settings file was edited by hand, say.
    pub(crate) fn agent_turned_off(&self, kind: &str) -> Value {
        let mut off: Option<Value> = None;
        let mut had: Option<bool> = None;
        // Read a line at a time. A record that cannot be read says no more than one without such a change, also
        // when the reading ended part of the way through.
        let read = self.record_each(&mut |e| {
            let d = &e["detail"];
            let names = match e["action"].as_str().unwrap_or("") {
                "settings.set" if d["key"] == "agent.kinds" => d["value"]
                    .as_str()
                    .map(|v| v.split(',').any(|w| w.trim() == kind)),
                "settings.unset" if d["key"] == "agent.kinds" => Some(false),
                "settings.account.remove" if d["id"] == kind => {
                    off = Some(e.clone());
                    had = Some(false);
                    return;
                }
                _ => None,
            };
            match names {
                Some(true) => off = None,
                // Only a change that took the word out: one that never named it, after another that did not either,
                // says nothing of when it went.
                Some(false) if had != Some(false) => off = Some(e.clone()),
                _ => {}
            }
            if names.is_some() {
                had = names;
            }
        });
        if read.is_err() {
            off = None;
        }
        let mut said = json!({
            "kind": kind,
            "name": self.account_name(kind),
            "setting": "agent.kinds",
            "setting_label": crate::settings::setting("agent.kinds").map_or("agent.kinds", |s| s.label),
        });
        if let Some(e) = off {
            said["at"] = e["ts"].clone();
            said["actor"] = e["actor"].clone();
            said["action"] = e["action"].clone();
            said["via"] = e["detail"]["via"].clone();
        }
        said
    }

    /// Why a task whose agent the settings no longer offer cannot take a turn, in words for the person.
    fn turned_off_words(&self, kind: &str) -> String {
        let off = self.agent_turned_off(kind);
        let name = off["name"].as_str().unwrap_or(kind);
        let label = off["setting_label"].as_str().unwrap_or("agent.kinds");
        let how = match (off["action"].as_str(), off["via"].as_str()) {
            (Some("settings.account.remove"), _) => " Its account was removed in Settings.".to_string(),
            (Some(_), Some("page")) => " It was turned off in Settings; the task's page says when.".to_string(),
            (Some(_), _) => " It was turned off with workroom config; the task's page says when.".to_string(),
            (None, _) => " The record has no change that turned it off: the settings file may have been edited by hand.".to_string(),
        };
        format!(
            "This task runs {name}, which is turned off, so it cannot take a turn.{how} Choose another agent for it on \
             its page (Run it as), or turn {name} back on in Settings, under {label}: a task is never moved to another \
             agent without you."
        )
    }

    /// The agent a task's sandbox and turns run, in the step the task is in now: [`Engine::task_agent_for`].
    pub(crate) fn task_agent(&self, task_id: i64) -> R<AgentEntry> {
        // A step that cannot be read starts no turn; asked about for the page, it counts as one that only reads.
        let step = self.step_access(&self.row("tasks", task_id)?);
        self.task_agent_for(task_id, step.unwrap_or(Access::Reads).keeps_nothing())
    }

    /// The agent of a task's turn: [`Engine::agent_of_task`] with the tools (MCP servers) the task is given now
    /// ([`Engine::tools_of_task`]), as [`Engine::with_tools`] gives them. A tool that is gone, or a program that is
    /// not there, refuses it.
    pub(crate) fn task_agent_for(&self, task_id: i64, keeps_nothing: bool) -> R<AgentEntry> {
        let tools = self.tools_of_task(task_id, keeps_nothing)?;
        self.task_agent_with(task_id, &tools)
    }

    /// The agent of a turn that runs: with the tools its sandbox was made with (`given`), whatever the settings give
    /// to whom by now. One of them that is gone from the settings refuses it.
    pub(super) fn agent_in_turn(&self, task_id: i64, live: &Live) -> R<AgentEntry> {
        let given: Vec<String> = live.given.iter().map(|m| m.id.clone()).collect();
        self.task_agent_with(task_id, &given)
    }

    /// The tools (MCP servers) a task is given when a turn of it starts now, by their ids: its named agent's, as the
    /// task holds them, and those the person gave every agent (`agents = "every"`), each once.
    ///
    /// One the person took back from the named agent since (its file is there and no longer names the tool) is not
    /// among them. A turn of which nothing is kept (its step reads the work, or tries things) is not given a tool for
    /// every agent: nobody chose it for that step, and what the tool changes is not in Workroom's hands. Nor is one
    /// whose key is for other organizations. A side question has none at all (`aside.rs`).
    fn tools_of_task(&self, task_id: i64, keeps_nothing: bool) -> R<Vec<String>> {
        let task = self.task(task_id)?;
        if task.side_of != 0 {
            return Ok(Vec::new());
        }
        let mut tools: Vec<String> = task
            .agent_tools
            .split(',')
            .filter(|id| !id.is_empty())
            .map(str::to_string)
            .collect();
        if !tools.is_empty() && !task.named_agent.is_empty() {
            let folder = crate::orgs::root()
                .map(|root| crate::orgs::agents_of(&root, &self.org_of_task(task_id)));
            let file = folder.and_then(|f| crate::agent_files::load(&f, &task.named_agent).ok());
            if let Some(now) = file {
                tools.retain(|id| now.tools.contains(id));
            }
        }
        if !keeps_nothing {
            let every = &self.agents().mcp_every;
            let away = self.tools_of_others(task_id, every)?;
            for id in every.iter().filter(|id| !away.contains(id)) {
                if !tools.contains(id) {
                    tools.push(id.clone());
                }
            }
        }
        Ok(tools)
    }

    fn task_agent_with(&self, task_id: i64, tools: &[String]) -> R<AgentEntry> {
        let agent = self.agent_of_task(task_id)?;
        let task = self.task(task_id)?;
        // At a start and before each call: a task may have moved to another organization, or a key been taken from it.
        self.may_have_tools(task_id, tools)?;
        let mut agent = self.with_tools(agent, tools)?;
        // The folders the person shared with the task or its project, read-only, as `agent.extra_ro` binds are.
        let shared = self.shared_binds(task_id, &agent);
        agent.extra_ro.extend(shared);
        // The project's Python packages, when the person had them downloaded (`packages.rs`), read-only.
        agent.extra_ro.extend(self.packages_bind(task.project_id));
        // Each version of the files both sides changed, while they wait to be made one (`versions.rs`), read-only.
        agent.extra_ro.extend(self.versions_bind(task_id));
        Ok(agent)
    }

    /// An agent as a task with these tools (MCP servers, by their ids) runs it: each tool as the settings file
    /// has it now, its program where the sandbox shows it (`AgentEntry::with_mcp`). A tool that is gone from the settings, or whose program is not
    /// there, refuses the agent: a task is not run with fewer tools than its agent names, as it is not run with
    /// another login. With no tools the agent is as the settings give it, with no MCP server at all.
    pub(crate) fn with_tools(&self, agent: AgentEntry, tools: &[String]) -> R<AgentEntry> {
        if tools.is_empty() {
            return Ok(agent);
        }
        let here = self.agents();
        let mut servers = Vec::new();
        for id in tools {
            let server = here.mcp.iter().find(|m| m.id == *id).ok_or_else(|| {
                no(
                    409,
                    format!(
                        "this task's agent uses the tool {id}, which the settings file no longer has ([mcp.{id}]), \
                         and it is not run with fewer tools instead: put the tool back, or start a new task as an \
                         agent that does not name it"
                    ),
                )
            })?;
            servers.push(server.clone());
        }
        // A remote tool's address that is this page: the page answers the agent's own requests, so it is never one.
        if let Some((host, port)) = servers
            .iter()
            .filter_map(|s| s.place())
            .find(|(host, port)| self.is_this_page(host, *port))
        {
            return Err(no(
                409,
                format!(
                    "a tool's url names Workroom's own page ({host}:{port}): an agent must not reach the page that \
                     answers its requests"
                ),
            ));
        }
        agent.with_mcp(&servers, &self.home).map_err(|why| {
            no(
                409,
                format!(
                    "{why}. The task is not run with fewer tools than its agent is given: put the tool right, or \
                     take it back from the agent, under Tools"
                ),
            )
        })
    }

    /// Take out every "always allow" answer for a tool of the server `id`, of every task and every project. Its
    /// tools are named `mcp__ID__TOOL`; the name is compared as text, so the `_` of the name is no pattern. An ACP
    /// agent's answers name the kind of a call (`acp:other`), not its tool, so those of every task that has the tool
    /// (`tasks.agent_tools`), and of the projects of such tasks, go too; with `every`, the tool is or was every
    /// agent's, and those of every task and project go. When it happened is kept (`mcp_changes`): a request asked
    /// before it is not allowed always for what the tool is now ([`Engine::tool_changed_since`]).
    pub(super) fn drop_tool_grants(&self, id: &str, every: bool) -> R<usize> {
        let prefix = format!("mcp__{id}__");
        // A search through an account is a tool by itself.
        let whole = Some(id).filter(|id| id.starts_with(taken_up::SEARCH_THROUGH));
        self.db(|c| {
            // All or nothing: what fails is done again, and the record then says all that went.
            let all = db::write_tx(c)?;
            // Once a change was every task's it stays so: a request may wait since before that one.
            db::exec(
                c,
                "INSERT INTO mcp_changes (id, ts, who) VALUES (?1, ?2, ?3) ON CONFLICT (id) DO UPDATE SET \
                 ts = excluded.ts, who = CASE WHEN who = 'every' THEN who ELSE excluded.who END",
                params![id, now(), if every { "every" } else { "" }],
            )?;
            // What the person let go ahead under Tools was for what the tool was, too.
            db::exec(
                c,
                "UPDATE service_tools SET choice = 'ask' WHERE server = ?1 AND choice = 'allow'",
                params![id],
            )?;
            let tasks = db::exec(
                c,
                "DELETE FROM rules WHERE tool = ?4 OR substr(tool, 1, length(?1)) = ?1 OR (substr(tool, 1, 4) = 'acp:' AND \
                 (?3 OR task_id IN (SELECT id FROM tasks WHERE \
                 instr(',' || agent_tools || ',', ',' || ?2 || ',') > 0)))",
                params![prefix, id, every, whole],
            )?;
            let projects = db::exec(
                c,
                "DELETE FROM project_rules WHERE tool = ?4 OR substr(tool, 1, length(?1)) = ?1 OR (substr(tool, 1, 4) = 'acp:' \
                 AND (?3 OR project_id IN (SELECT project_id FROM tasks WHERE \
                 instr(',' || agent_tools || ',', ',' || ?2 || ',') > 0)))",
                params![prefix, id, every, whole],
            )?;
            all.commit().map_err(|e| e.to_string())?;
            Ok(tasks + projects)
        })
        .map_err(|e| {
            no(
                500,
                format!(
                    "the tool's \"always allow\" answers could not be taken out: {}",
                    e.text
                ),
            )
        })
    }

    /// The record's actor for the agent that works on a task: `agent:ID`, and `agent:ORG/ID` for a task of an
    /// organization other than the built-in one.
    pub(crate) fn agent_actor(&self, task_id: i64) -> String {
        crate::orgs::agent_actor(&self.org_of_task(task_id), &self.agent_id(task_id))
    }

    /// The name of the agent that works on a task, as sessions, the record and commits name it.
    pub(crate) fn agent_id(&self, task_id: i64) -> String {
        self.agent_of_task(task_id)
            .map(|a| a.id.clone())
            .unwrap_or_else(|_| self.agents().every.id.clone())
    }

    /// Put on a task's row what it runs as: `runs_as`, the word of the agent program or the account's id, and
    /// `runs_as_name`, the same as a person reads it. The row's own `kind` is empty for a task that runs whatever its
    /// project runs. A task whose agent was turned off still runs as that agent (it never runs as another): named as it.
    pub(super) fn say_runs_as(&self, task: &mut Value) {
        let task_id = task["id"].as_i64().unwrap_or(0);
        let runs_as = match self.agent_of_task(task_id) {
            Ok(a) => a.id,
            Err(_) => match task["kind"].as_str().filter(|k| !k.is_empty()) {
                Some(kind) => kind.to_string(),
                None => self.agent_id(task_id),
            },
        };
        task["runs_as_name"] = json!(self.account_name(&runs_as));
        task["runs_as"] = json!(runs_as);
    }

    /// An account or an agent program by the word a task or the record names it with, as a person reads it: the
    /// account's label, else the program's name. The word itself only when it is neither.
    pub(crate) fn account_name(&self, id: &str) -> String {
        let agents = self.agents();
        if let Some(a) = agents.account(id) {
            return a.name();
        }
        if agents.every.id == id {
            return agents.name_of(&agents.every);
        }
        match AgentKind::ALL.iter().find(|k| k.word() == id) {
            Some(k) => k.name().to_string(),
            None => id.to_string(),
        }
    }

    /// What a commit made for the project calls each account's agent: its program's name, never the id or the label, which
    /// are the person's own words. So is the program of an open ACP agent, which is left out as an account that is gone
    /// is: `worktree::Message` calls both "Agent".
    pub(super) fn programs(&self) -> worktree::Programs {
        let agents = self.agents();
        let logins = AgentKind::ALL
            .iter()
            .filter_map(|k| Some((k.word(), AgentKind::of_default_login(k.word())?)));
        logins
            .chain(agents.accounts.iter().map(|a| (a.id.as_str(), a.kind)))
            .filter(|(_, kind)| *kind != AgentKind::Acp)
            .map(|(id, kind)| (id.to_string(), kind.name().to_string()))
            .collect()
    }

    /// Who speaks in a task, as a person reads it: the named agent on it now, else what it runs as (its account's
    /// label or its program's name). Never a name of Workroom's choosing: a turn on a local model is not "Claude".
    pub(crate) fn speaker(&self, task_id: i64) -> String {
        let named = self
            .task(task_id)
            .map(|t| t.agent_name.trim().to_string())
            .unwrap_or_default();
        if named.is_empty() {
            self.account_name(&self.agent_id(task_id))
        } else {
            named
        }
    }

    /// What a person allowed for every task of a project, in answer to a request.
    pub(crate) fn project_allowed(&self, project_id: i64) -> R<Value> {
        Ok(allowed_rows(self.db(|c| {
            db::rows(
                c,
                "SELECT * FROM project_rules WHERE project_id = ?1 ORDER BY id",
                params![project_id],
            )
        })?))
    }

    /// What a person allowed for one task alone, in answer to a request, oldest first and each once.
    pub(crate) fn task_allowed(&self, task_id: i64) -> Value {
        allowed_rows(
            self.db(|c| {
                db::rows(
                    c,
                    "SELECT MIN(id) AS id, tool, prefix, MIN(created_ts) AS created_ts, 0 AS until_ts FROM rules \
                     WHERE task_id = ?1 GROUP BY tool, prefix ORDER BY 1",
                    params![task_id],
                )
            })
            .unwrap_or_default(),
        )
    }

    /// The "always allow" answers that hold in a task: those given in it, and those given for its project.
    pub(crate) fn grants(&self, task_id: i64) -> Vec<rules::Grant> {
        // A change of the settings file that takes some back is taken up first ([`Engine::projects_moved`]).
        self.agents();
        if !self.taking_back.holds() {
            return Vec::new();
        }
        self.db(|c| {
            db::rows(
                c,
                "SELECT tool, prefix, 0 AS project FROM rules WHERE task_id = ?1 \
                 UNION ALL SELECT tool, prefix, 1 AS project FROM project_rules \
                 WHERE project_id = (SELECT project_id FROM tasks WHERE id = ?1) AND (until_ts = 0 OR until_ts > ?2)",
                params![task_id, now()],
            )
        })
        .unwrap_or_default()
        .iter()
        .filter_map(|r| {
            Some(rules::Grant {
                tool: r["tool"].as_str()?.to_string(),
                prefix: r["prefix"].as_str().unwrap_or("").to_string(),
                project: r["project"] == 1,
            })
        })
        // Words that let any code through are no grant (`drop_open_grants`); they would cover nothing anyway.
        .filter(|g| g.prefix.is_empty() || !rules::runs_whatever(&g.prefix))
        .collect()
    }

    /// Take out the "always allow" answers an earlier version took whose words let any code through
    /// (`rules::runs_whatever`): `python3`, `bash -lc`, `sudo bash` and the like. They cover nothing now; at the start
    /// each is taken out, with an entry in the record (`permission.rule_dropped`), and one given in a task says so in
    /// it, so the person knows to allow the script or module the agent runs instead.
    pub(super) fn drop_open_grants(&self) {
        for (table, scope) in [("rules", "task"), ("project_rules", "project")] {
            let rows = self
                .db(|c| {
                    db::rows(
                        c,
                        &format!("SELECT * FROM {table} WHERE prefix != '' ORDER BY id"),
                        [],
                    )
                })
                .unwrap_or_default();
            for r in rows {
                let prefix = r["prefix"].as_str().unwrap_or("");
                if !rules::runs_whatever(prefix) {
                    continue;
                }
                let id = r["id"].as_i64().unwrap_or(0);
                if self
                    .db(|c| {
                        db::exec(
                            c,
                            &format!("DELETE FROM {table} WHERE id = ?1"),
                            params![id],
                        )
                    })
                    .is_err()
                {
                    continue;
                }
                let why = "its words let any code through: a program that runs the code it is handed, without the \
                           script or module it runs";
                let tool = r["tool"].as_str().unwrap_or("");
                let (owner, subject_of) = if scope == "task" {
                    let task = r["task_id"].as_i64().unwrap_or(0);
                    let said = format!(
                        "The \"always allow\" for commands that start with \"{prefix}\" was taken out: those words let \
                         any code through. Allow the script or module the agent runs instead (\"python3 -m unittest\", \
                         \"bash scripts/check.sh\"), or answer each request."
                    );
                    self.tell_failed(task, 0, &said);
                    (json!({"task": task}), subject(task))
                } else {
                    let project = r["project_id"].as_i64().unwrap_or(0);
                    self.emit(0, 0, "state", json!({"project": project}));
                    (json!({"project": project}), format!("project/{project}"))
                };
                let mut detail =
                    json!({"tool": tool, "prefix": prefix, "scope": scope, "why": why});
                if let (Some(d), Some(o)) = (detail.as_object_mut(), owner.as_object()) {
                    d.extend(o.clone());
                }
                self.happened("workroom", "permission.rule_dropped", &subject_of, detail);
            }
        }
    }

    /// What a task allows now: its grants and those of its project, and its agent's rules (the defaults when the
    /// settings cannot be read, as then the task's requests are refused anyway).
    pub(super) fn allowed_now(&self, task_id: i64) -> (Vec<rules::Grant>, rules::Rules) {
        let rules = self
            .agent_of_task(task_id)
            .map(|a| a.rules)
            .unwrap_or_default();
        (self.grants(task_id), rules)
    }
}

/// What a task on the project in `dir` can run, for a form: what it runs when nobody chooses first (`default`,
/// `agent.default` where it is offered there, else the project's own), then the others. `word` is what a task names
/// (a kind's word or an account's id); `own` marks the project's own agent and `server` an account on a model server
/// of the person's own, which has no sign-in. For the quick chats' folder the accounts only some organizations may use
/// are there too, each with those (`orgs`): an answer for one of the others leaves them out.
pub(crate) fn kinds_offered(agents: &crate::settings::Agents, dir: &str) -> Vec<Value> {
    let default = agents.default_for(dir);
    let own_id = agents.for_dir(dir).id.clone();
    // As the work a person starts runs there (`how_runs.rs`).
    let open = crate::orgs::sandbox_off_here(agents.sandbox_off.clone()).answer(dir, Began::Person)
        == Runs::Open;
    let mut all: Vec<Value> = agents
        .offered(dir)
        .iter()
        .map(|o| {
            // None is, where what new work runs as is not offered: such work is refused until the person chooses.
            let first = match &default {
                Ok(word) if word.is_empty() => o.id == own_id,
                Ok(word) => o.id == *word,
                Err(_) => false,
            };
            // How it reaches its model, for the words of a choice: a model server of the person's own (no sign-in),
            // an API key, or the program's own sign-in.
            let way = match o.server.as_ref() {
                Some(s) if s.key.is_some() => "key",
                Some(_) => "server",
                None => "signin",
            };
            // Where its tasks reach, and the one model of an account that fixes it (a model server, or a key with
            // a model named): a menu of other models would change nothing.
            json!({"word": o.id, "name": agents.name_of(o), "kind": o.kind.word(), "default": first, "own": o.id == own_id,
                "orgs": agents.account_orgs.get(&o.id), "server": o.server.is_some(), "way": way, "network": o.reaches(), "model": offers::fixed_model(o),
                "no_sandbox": open && o.server.as_ref().and_then(|s| s.secret_header()).is_none()})
        })
        .collect();
    all.sort_by_key(|k| k["default"] != json!(true));
    all
}

/// Whether `host`, on the page's port, is the page: `localhost` or a name under it, a loopback address or "every
/// address", the host the page was started with (`started`, read as the start reads it), or a name whose addresses,
/// looked up as the proxy looks them up, include one of these. A page started on every address (`0.0.0.0`, `[::]`)
/// is reached on each address of this machine's interfaces as well, its address on the network among them. A name is
/// looked up only here, when the port is the page's.
pub(super) fn names_the_page(host: &str, port: u16, started: Option<&str>) -> bool {
    use std::net::{IpAddr, ToSocketAddrs};
    let host = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase();
    let started_ip = started
        .and_then(|h| crate::settings::parse_host(h).ok())
        .map(|ip| ip.to_canonical());
    let every = started_ip.is_some_and(|ip| ip.is_unspecified());
    let page = |ip: IpAddr| {
        let ip = ip.to_canonical();
        ip.is_loopback()
            || ip.is_unspecified()
            || Some(ip) == started_ip
            || (every && proxy::is_this_machine(ip))
    };
    if host == "localhost" || host.ends_with(".localhost") {
        return true;
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        return page(ip);
    }
    if started.is_some_and(|h| h.eq_ignore_ascii_case(&host)) {
        return true;
    }
    (host.as_str(), port)
        .to_socket_addrs()
        .is_ok_and(|mut addrs| addrs.any(|a| page(a.ip())))
}

/// Why a turn on the default login of a machine with no agent program did not start, and the ways out, in a person's
/// words: no command, since the page has the steps.
pub(crate) fn no_program_said() -> String {
    format!(
        "No agent program is on this machine yet, so this task has nothing to run as. Install one you have a plan for \
         (Claude Code, GitHub Copilot CLI or Antigravity CLI), or add a model server of your own or an API key on \
         Accounts and choose it for this task. Then {}.",
        words_kept::go_on("send again")
    )
}
