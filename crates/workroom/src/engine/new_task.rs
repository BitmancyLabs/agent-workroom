//! Making a task: what was asked for is read ([`Asked`]), checked ([`Engine::check_new_task`], which gives a
//! [`NewTask`]) and written down (its row, its entry in the record), and then the task enters the first step of its
//! workflow. Its later life (start, stop, finish, reopen, discard) is in `tasks.rs`, its update in `updating.rs`.
//!
//! The checks run in a fixed order, and the first thing that is wrong is what the maker is told.

use super::*;
use crate::agent_files::{self, NamedAgent};
use crate::orgs::Org;

/// How the name of what is still to be taken away begins ([`Engine::unmake_new_task`]).
pub(super) const NOT_MADE: &str = "that a task was not made";

/// What made a task, when a person did not make it by hand.
pub(super) struct Made<'a> {
    /// The item whose `create_items` made it; 0 for a schedule's or a hook's.
    pub parent: i64,
    /// The item whose agent asked for it (a coordinator's), so that it is the same person's; 0 when none did.
    pub for_task: i64,
    /// The person or event that set the making off: `person`, `turn:N`, `schedule:...`, `hook:...`.
    pub principal: &'a str,
    /// `schedule:ORG/WORKFLOW/ID` or `hook:ID`, kept with the task; empty for an item another item made.
    pub source: &'a str,
    /// The act, for the record: `create_items`, `schedule`, `fire`, `hook`.
    pub by: &'a str,
    /// Why the task's first step does not run by itself, when it does not.
    pub hold: Option<String>,
}

/// What a request for a task says, trimmed and not checked yet. A choice left empty is `None`.
struct Asked<'a> {
    /// The request itself, for what others read from it: its attachments, the project's defaults.
    body: &'a Value,
    project_id: i64,
    /// It is `create_chat` that asks.
    as_chat: bool,
    from_chat: Option<i64>,
    title: &'a str,
    prompt: &'a str,
    org: Option<&'a str>,
    goal: Option<&'a str>,
    /// A named agent, by its id.
    agent: Option<&'a str>,
    /// It says in so many words that it wants none: its workspace's is not put in.
    no_named_agent: bool,
    model: Option<&'a str>,
    effort: Option<&'a str>,
    mode: Option<&'a str>,
    /// Who runs it: a kind's word, which is that kind's own default login, or an account's id.
    kind: Option<&'a str>,
    workflow: Option<&'a str>,
    /// The step it is made in, when its maker names one (a schedule's `step:`, or `"step"` here).
    step: Option<&'a str>,
    /// The tasks it is to start after, by number (`starts_after.rs`); null for none.
    after: &'a Value,
    /// The files and folders it is expected to change (`same_files.rs`); null for none.
    changes: &'a Value,
    /// The other projects it changes too, by number (`task_parts.rs`); null for none.
    also: &'a Value,
    /// The earlier message of another task it begins from (`begun_from.rs`); null for none.
    from: &'a Value,
    /// Not with `"start": false`: those tasks then only block it, and it waits for the person's Start.
    by_itself: bool,
}

impl<'a> Asked<'a> {
    fn read(body: &'a Value) -> R<Asked<'a>> {
        // Whoever makes a task makes one. Several attempts at it are asked for in a request of their own (`tries.rs`).
        if !body["attempts"].is_null() {
            return Err(attempts::only_a_person());
        }
        let said = |key: &str| body[key].as_str().map(str::trim).filter(|s| !s.is_empty());
        let no_named_agent = match &body["no_named_agent"] {
            Value::Null => false,
            Value::Bool(none) => *none,
            _ => return Err(no(400, "no_named_agent is true or false")),
        };
        if no_named_agent && said("agent").is_some() {
            return Err(no(
                400,
                "say which named agent (agent), or that you want none (no_named_agent), not both",
            ));
        }
        Ok(Asked {
            body,
            project_id: body["project_id"]
                .as_i64()
                .ok_or_else(|| no(400, "a task belongs to a project"))?,
            as_chat: body["chat"] == json!(true),
            from_chat: body["from_chat"].as_i64(),
            title: said("title").unwrap_or(""),
            prompt: said("prompt").unwrap_or(""),
            org: said("org"),
            goal: said("goal"),
            agent: said("agent"),
            no_named_agent,
            model: said("model"),
            effort: said("effort"),
            mode: said("mode"),
            kind: said("kind"),
            workflow: said("workflow"),
            step: said("step"),
            after: &body["after"],
            changes: &body["changes"],
            also: &body["also"],
            from: &body["from"],
            by_itself: body["start"] != json!(false),
        })
    }
}

/// The goal a task is in, as its file said it when the task was made. Empty: none.
#[derive(Default)]
struct InGoal {
    id: String,
    name: String,
    notes: String,
}

/// The model, thinking level and mode a task runs with. An empty model or level is the agent's own default.
struct Choices {
    model: String,
    effort: String,
    mode: String,
}

/// A task that passed every check, ready to be written.
struct NewTask<'a> {
    project_id: i64,
    /// The project's folder.
    dir: String,
    from_chat: Option<i64>,
    /// With no key in it, which the start of a prompt may hold: a title names the branch and the commits, and other tasks'
    /// agents read it. The prompt keeps it, once the person chose to send it (`api/key_notice.rs`).
    title: std::borrow::Cow<'a, str>,
    prompt: &'a str,
    attached: composer::Extra,
    org: Org,
    /// The name and the standing notes of the workspace its project is in; both empty for none.
    workspace: (String, String),
    goal: InGoal,
    named: Option<NamedAgent>,
    choices: Choices,
    /// Who runs it, as the task keeps it: empty for the project's own agent.
    kind: String,
    agent: AgentEntry,
    placed: workflows::Placed,
    /// The tasks it is to start after, and whether it does so by itself.
    after: Vec<i64>,
    by_itself: bool,
    /// The files and folders it is expected to change.
    changes: Vec<String>,
    /// The other projects it changes too.
    also: Vec<i64>,
    /// The earlier message of another task it begins from.
    from: Option<begun_from::FromMessage>,
}

impl Engine {
    /// `POST /api/tasks`: the task's row, with what it runs as (`runs_as`, `runs_as_name`): the row's own `kind` is
    /// empty for the project's agent, which says nothing to whoever asked for it by name.
    pub fn create_task(&self, body: &Value) -> R<Value> {
        let mut task = self.create_task_by(body, "person", None)?;
        self.say_runs_as(&mut task);
        Ok(task)
    }

    /// A task made by a person, or (`made`) by a `create_items` action of another task's workflow, by a schedule
    /// or by a webhook. Either way it is checked as a person's is and enters the first step of its workflow,
    /// whose `enter` actions then run, unless it is held for the person (`Made::hold`).
    pub(super) fn create_task_by(&self, body: &Value, actor: &str, made: Option<Made>) -> R<Value> {
        self.create_task_for(body, actor, made, None)
    }

    /// The same for a webhook's `request` (the hook, the request's id, until when that is kept): that it was taken is
    /// saved in one step with the task, so the same request makes no second one.
    pub(super) fn create_task_for(
        &self,
        body: &Value,
        actor: &str,
        made: Option<Made>,
        request: Option<(&str, &str, i64)>,
    ) -> R<Value> {
        let made = made.as_ref();
        let asked = Asked::read(body)?;
        let new = self.check_new_task(&asked, made)?;
        let id = self.insert_new_task(&new, actor, made, request)?;
        // Nothing looks whether it is due to start before it is made whole, its workflow told, and recorded.
        let not_yet = self.after_claim(id);
        let waits = new.by_itself && !new.after.is_empty();
        self.links_of_new_task(id, &new.after, waits, actor)
            .and_then(|()| self.make_parts(id, &new.also))
            .and_then(|()| self.keep_begun_from(id, new.from.as_ref()))
            .and_then(|()| self.record_new_task(id, &new, actor, made))
            .map_err(|e| self.unmake_new_task(id, new.project_id, e))?;
        self.emit(id, 0, "state", json!({"state": TaskState::New.as_str()}));
        let task = self.row("tasks", id)?;
        if let Some(c) = new.from_chat {
            self.carried_from_chat(c, &task);
        }
        if let Some(from) = &new.from {
            self.say_begun_from(id, &new.title, from);
        }
        for other in &new.after {
            self.emit(*other, 0, "state", json!({"links": id}));
        }
        if waits {
            self.flow_waits_after(id);
            drop(not_yet);
            self.after_soon();
        } else {
            drop(not_yet);
            self.enter_first_step(id, &new.placed, made);
        }
        self.row("tasks", id)
    }

    // Checking what was asked for.

    /// Whether such a task could be made now, and the workflow it would follow. No task is made.
    pub(super) fn could_make_task(&self, body: &Value) -> R<String> {
        Ok(self.check_new_task(&Asked::read(body)?, None)?.placed.id)
    }

    /// Every check of a new task, in the order their refusals are told. Nothing is written before the last of them
    /// but the version of its workflow (`place_new_task`).
    fn check_new_task<'a>(&self, asked: &Asked<'a>, made: Option<&Made>) -> R<NewTask<'a>> {
        let project = self
            .row("projects", asked.project_id)
            .map_err(named_in_body)?;
        // A chat is made by create_chat, which names the chats' project itself; the page names a person's project.
        let chat = project["kind"] == chats::CHATS;
        if chat && !asked.as_chat {
            return Err(no(400, "start a quick chat without a project instead"));
        }
        // A task carried from a quick chat: the chat says where it went once the task is made.
        if asked.from_chat.is_some_and(|c| chat || !self.is_chat(c)) {
            return Err(no(
                400,
                "a task is carried from a quick chat into a project",
            ));
        }
        // A paused or archived project takes no new work, whoever makes it.
        if let Some(why) = self.project_held(asked.project_id, 0) {
            return Err(no(409, why));
        }
        if asked.title.is_empty() || asked.prompt.is_empty() {
            return Err(no(400, "a task needs a title and what the agent should do"));
        }
        // Files and images the person attached to the prompt, checked as a message's are. They are kept with the
        // task and go with its prompt (`task_attached`). Work made by a schedule, a hook or another item has none; a
        // coordinator's has the summaries Workroom built for it (`with_chosen`).
        let attached = if made.is_none_or(|m| m.by == "lead") {
            composer::attachments_of(asked.body)?
        } else {
            composer::Extra::default()
        };
        let org = self.org_of_new_task(asked, &project, chat)?;
        let goal = self.goal_of_new_task(asked, &org.id, chat, made)?;
        // A named agent gives the task its agent program, its instructions, and the model, thinking level and mode
        // the form leaves unchosen. It is one of the task's organization: another organization's is not found.
        self.keep_note_changes();
        let named = self.named_of_new_task(asked, &project, &org.id, chat)?;
        // What the project's new tasks run as, where the task chooses nothing and no named agent says (the project's
        // settings card, `project_controls`).
        let (project_kind, project_model, project_effort) =
            Self::new_task_defaults(&project, asked.body, named.is_some());
        let choices = choices_of(asked, named.as_ref(), project_model, project_effort)?;
        let dir = project.folder();
        let (kind, agent) = self.who_runs(asked, dir, &org.id, &project_kind, named.as_ref())?;
        if chat {
            self.login_in_org(&agent.id, &org.id)?;
        }
        if choices.mode == "accept-edits" && agent.rules.edits == agent::rules::Answer::Deny {
            return Err(no(
                400,
                "your rules do not let an agent change files (rules.edits is deny), so a task cannot allow it",
            ));
        }
        if let Some(a) = &named {
            self.check_named_tools(a, &agent)?;
        }
        if chat && !asked.after.is_null() {
            return Err(no(400, "a quick chat does not wait for tasks"));
        }
        let after = self.after_of_new_task(asked.project_id, asked.after)?;
        let changes = named_files::expected(asked.changes)?;
        let also = self.also_of_new_task(asked.project_id, asked.also, &agent, made.is_none())?;
        let from = self.begins_from(
            asked.from,
            asked.project_id,
            &org.id,
            made.is_none(),
            asked.also,
        )?;
        // The workflow the task is on: the one it names, else what its project's new tasks get, as the file is now. The task keeps
        // that version; it starts in the workflow's first step.
        let placed = self.place_new_task(
            &project,
            &org.id,
            asked.workflow,
            chat,
            asked.step.filter(|_| !chat),
        )?;
        Ok(NewTask {
            project_id: asked.project_id,
            dir: dir.to_string(),
            from_chat: asked.from_chat,
            title: agent::keys::redact_title(asked.title, asked.prompt),
            prompt: asked.prompt,
            attached,
            org,
            workspace: self.workspace_told(dir),
            goal,
            named,
            choices,
            kind,
            agent,
            placed,
            after,
            by_itself: asked.by_itself,
            changes,
            also,
            from,
        })
    }

    /// A task is made in its project's organization; a quick chat in the built-in one, unless it names another.
    /// The organization must be usable as its files are now: a task is not made with half of what they say.
    fn org_of_new_task(&self, asked: &Asked, project: &Value, chat: bool) -> R<Org> {
        let id = match asked.org {
            Some(named) if chat => named.to_string(),
            _ => self.org_of_project(project),
        };
        orgs::usable(&id).map_err(|refusal| {
            no(
                400,
                if chat {
                    refusal.text
                } else {
                    format!(
                        "{}. This project is in that organization: mend its files, or put the project in another \
                         (workroom config project DIR set org ID)",
                        refusal.text
                    )
                },
            )
        })
    }

    /// The goal of the organization the task is put in, when it names one: active, as its file says it now. An
    /// item another item made is in that item's goal, as it was given it, unless it names its own. A quick chat
    /// is in none.
    fn goal_of_new_task(
        &self,
        asked: &Asked,
        org: &str,
        chat: bool,
        made: Option<&Made>,
    ) -> R<InGoal> {
        match asked.goal {
            Some(_) if chat => Err(no(400, "a quick chat belongs to no goal")),
            Some(id) => {
                let g = goals::goal_for_task(org, id)?;
                Ok(InGoal {
                    id: g.id,
                    name: g.name,
                    notes: g.notes,
                })
            }
            None => Ok(made
                .filter(|m| m.parent != 0)
                .and_then(|m| {
                    self.task(m.parent)
                        .ok()
                        .filter(|p| !p.goal.is_empty() && self.org_of_task(m.parent) == org)
                })
                .map(|p| InGoal {
                    id: p.goal,
                    name: p.goal_name,
                    notes: p.goal_notes,
                })
                .unwrap_or_default()),
        }
    }

    /// The named agent the task is made as: the one it names, which must be for this project; else, where it names no
    /// account either and does not say that it wants none, the one its project's new tasks get (`for_project.rs`), which is
    /// its workspace's. A quick chat is in no project: it may name any agent of its organization, and gets none unasked.
    fn named_of_new_task(
        &self,
        asked: &Asked,
        project: &Value,
        org: &str,
        chat: bool,
    ) -> R<Option<NamedAgent>> {
        if let Some(id) = asked.agent {
            return if chat {
                agents_page::named_agent(org, id).map(Some)
            } else {
                self.agent_for_project(project, id).map(Some)
            };
        }
        if chat || asked.no_named_agent || asked.kind.is_some() {
            return Ok(None);
        }
        let mend = "mend it, or the workspace's workspace.md, or name an agent for the task, or say that it gets none";
        let gets = self.agent_of_new_tasks(project).map_err(|why| {
            conflict(format!(
                "{why}. So which named agent this project's new tasks get is not known: {mend}"
            ))
        })?;
        if gets.id.is_empty() {
            return Ok(None);
        }
        self.agent_for_project(project, &gets.id)
            .map(Some)
            .map_err(|r| {
                conflict(format!(
                    "this project's workspace gives its new tasks the named agent {:?}, and {}: {mend}",
                    gets.id, r.text
                ))
            })
    }

    /// Who runs the task: the agent, and the word the task keeps for it.
    fn who_runs(
        &self,
        asked: &Asked,
        dir: &str,
        org: &str,
        project_kind: &str,
        named: Option<&NamedAgent>,
    ) -> R<(String, AgentEntry)> {
        // The agent is named by a kind's word, which is that kind's own default login, or by an account's id.
        let mut kind = match named {
            Some(a) => self.kind_of_named(a, asked.kind)?,
            None => asked.kind.unwrap_or("").to_string(),
        };
        if kind.is_empty() {
            kind = self.kind_nobody_chose(dir, org, project_kind)?;
        }
        let Some(agent) = self.agent_of_kind(dir, &kind) else {
            let offered: Vec<String> = self
                .agents_offered(dir)
                .iter()
                .filter(|a| self.agents().may_use(&a.id, org))
                .map(|a| a.id.clone())
                .collect();
            return Err(no(
                400,
                format!(
                    "this project's tasks can run {} (agent.kinds names more), not {kind:?}{}",
                    offered.join(", "),
                    named
                        .map(|a| format!(", which the named agent {:?} runs", a.name))
                        .unwrap_or_default()
                ),
            ));
        };
        // The project's own agent is kept as empty: the task runs whatever the project runs.
        let kind = if agent.id == self.agent_for(dir).id {
            String::new()
        } else {
            kind
        };
        Ok((kind, agent))
    }

    /// What a named agent runs as, when it can be used here and the request asks for no other (`asked`).
    fn kind_of_named(&self, a: &NamedAgent, asked: Option<&str>) -> R<String> {
        // The account a named agent names must still be there, and be of its kind: its task is not made to run
        // with another login.
        a.check_here(&self.agents()).map_err(|why| {
            no(
                400,
                format!("the named agent {:?} cannot be used: {why}", a.name),
            )
        })?;
        if let Some(kind) = asked.filter(|k| *k != a.kind && *k != a.runs_as()) {
            return Err(no(
                400,
                format!(
                    "the named agent {:?} runs {}, not {kind:?}",
                    a.name,
                    a.runs_as()
                ),
            ));
        }
        Ok(a.runs_as().to_string())
    }

    /// Nobody chose: the task runs as `agent.default` where the person set one (a model server of their own,
    /// say), never a sign-in they did not pick. A webhook's, a schedule's and another item's new items too.
    /// Where it is not offered now, the work is refused, and says why: it does not run as the project's own login.
    /// The project's own choice comes first, and is refused the same way when it is not offered now.
    fn kind_nobody_chose(&self, dir: &str, org: &str, project_kind: &str) -> R<String> {
        if project_kind.is_empty() {
            return self
                .agents()
                .default_in(dir, org)
                .map_err(|why| no(409, why));
        }
        if self.agent_of_kind(dir, project_kind).is_none() {
            return Err(no(
                409,
                format!(
                    "this project's new tasks run as {project_kind} (its New tasks card), which is not offered \
                     now (its program is not found, or agent.kinds leaves it out): choose who runs it, or change \
                     the project's New tasks"
                ),
            ));
        }
        Ok(project_kind.to_string())
    }

    /// Each tool of a named agent must be usable by this agent now (its program found, its place allowed): a task
    /// is not made to run with fewer tools than its agent names.
    fn check_named_tools(&self, a: &NamedAgent, agent: &AgentEntry) -> R<()> {
        if a.tools.is_empty() {
            return Ok(());
        }
        self.with_tools(agent.clone(), &a.tools)
            .map(|_| ())
            .map_err(|refusal| {
                no(
                    400,
                    format!(
                        "the named agent {:?} cannot be used: {}",
                        a.name, refusal.text
                    ),
                )
            })
    }

    // Writing it down.

    /// The task's row, with its attachments and the webhook's request it is for. Returns its id.
    fn insert_new_task(
        &self,
        new: &NewTask,
        actor: &str,
        made: Option<&Made>,
        request: Option<(&str, &str, i64)>,
    ) -> R<i64> {
        let NewTask {
            choices,
            org,
            goal,
            placed,
            ..
        } = new;
        let (named_id, agent_name, agent_notes) = new
            .named
            .as_ref()
            .map(|a| (a.id.as_str(), a.name.as_str(), a.instructions.as_str()))
            .unwrap_or_default();
        // The tools (MCP servers) the task's agent is given: the named agent's, by their ids. A task with no named
        // agent has none.
        let agent_tools = new
            .named
            .as_ref()
            .map(|a| a.tools.join(","))
            .unwrap_or_default();
        // What its agent may do with messages between agents: the named agent's word. None: both.
        let agent_messages = new.named.as_ref().map_or("", |a| a.messages.as_str());
        // Its notes, as they are now: one approved later counts from the next task on.
        let agent_learned = new.named.as_ref().map_or("", |a| a.learned.as_str());
        // And what each of its skills is for; what one says is read when the agent opens it.
        let agent_skills = new
            .named
            .as_ref()
            .map_or_else(String::new, |a| agent_files::skills::told(&a.skills));
        let agent_file = new
            .named
            .as_ref()
            .map(|a| self.agent_file_now(&org.id, a))
            .unwrap_or_default();
        let (whose, made_by) = self.persons_of_new_task(actor, made);
        self.db(|c| {
            let tx = db::write_tx(c)?;
            let id = db::insert(
                &tx,
                "INSERT INTO tasks (project_id, title, prompt, state, model, effort, mode, kind, named_agent, agent_name, agent_notes, org, org_name, org_notes, created_ts, \
                 workflow, workflow_sha, step, visits, parent_id, source, agent_tools, agent_messages, goal, goal_name, goal_notes, runs_program, agent_file, changes, agent_learned, person_id, made_by_id, agent_skills, \
                 workspace_name, workspace_notes) \
                 VALUES (?1, ?2, ?3, 'new', ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29, ?30, ?31, ?32, ?33, ?34)",
                params![new.project_id, new.title, new.prompt, choices.model, choices.effort, choices.mode, new.kind, named_id, agent_name, agent_notes, org.id, org.name, org.notes, now(),
                    placed.id, placed.sha, placed.step, placed.visits, made.map_or(0, |m| m.parent),
                    made.map_or("", |m| m.source), agent_tools, agent_messages, goal.id, goal.name, goal.notes,
                    who_runs::program_of(&new.agent), agent_file,
                    if new.changes.is_empty() { String::new() } else { json!(new.changes).to_string() },
                    agent_learned, whose, made_by, agent_skills, new.workspace.0, new.workspace.1],
            )?;
            if new.attached.attached() {
                let stored = new.attached.stored().to_string();
                db::exec(
                    &tx,
                    "INSERT INTO task_attachments (task_id, extra) VALUES (?1, ?2)",
                    params![id, stored],
                )?;
            }
            if let Some((hook, msg_id, expires)) = request {
                db::exec(
                    &tx,
                    "INSERT OR REPLACE INTO hook_seen (hook, msg_id, expires, task_id) VALUES (?1, ?2, ?3, ?4)",
                    params![hook, msg_id, expires, id],
                )?;
            }
            tx.commit().map_err(|e| format!("database: {e}"))?;
            Ok(id)
        })
    }

    /// Whose a new task is, and which person made it (empty when none did). One that another item made, or its agent asked
    /// for, is that item's person's; one a person made is theirs; and one that a schedule or a hook made by itself is the
    /// person's who runs this computer, whose files those are.
    fn persons_of_new_task(&self, actor: &str, made: Option<&Made>) -> (String, String) {
        let by_person = actor == "person" || made.is_some_and(|m| m.principal == "person");
        let made_by = if by_person {
            people::at_hand()
        } else {
            String::new()
        };
        let whose = match made {
            Some(m) if m.parent != 0 => self.person_of_task(m.parent),
            Some(m) if m.for_task != 0 => self.person_of_task(m.for_task),
            Some(_) if !by_person => self.own_person.clone(),
            _ => made_by.clone(),
        };
        (whose, made_by)
    }

    /// The task's entry in the record.
    fn record_new_task(&self, id: i64, new: &NewTask, actor: &str, made: Option<&Made>) -> R<()> {
        let detail = self.new_task_detail(new, made);
        self.rec(actor, "task.create", &subject(id), detail)
            .map(|_| ())
            .map_err(|e| no(500, e))
    }

    /// A task that is not in the record, or lacks the links it was asked with, is not made: its rows go again, all of them
    /// or none. Gives what its maker is told: why (`e`), and that it stands there still where they could not go yet.
    fn unmake_new_task(&self, id: i64, project: i64, mut e: Refusal) -> Refusal {
        let gone = self.save_soon(
            &format!("{NOT_MADE} (task {id})"),
            move |c| {
                // Discarded or started meanwhile, it stays: somebody took it up.
                let new = "SELECT 1 FROM tasks WHERE id = ?1 AND state = 'new'";
                if db::one(c, new, params![id])?.is_none() {
                    return Ok(());
                }
                for gone in [
                    "DELETE FROM links WHERE to_task = ?1",
                    "DELETE FROM begun_from WHERE task_id = ?1",
                    "DELETE FROM outside_text WHERE task_id = ?1",
                    "DELETE FROM task_attachments WHERE task_id = ?1",
                    "DELETE FROM hook_seen WHERE task_id = ?1",
                    "DELETE FROM tasks WHERE id = ?1",
                ] {
                    db::exec(c, gone, params![id])?;
                }
                Ok(())
            },
            move |eng| {
                eng.emit(0, 0, "state", json!({"project": project}));
            },
        );
        if !gone {
            e.text += &format!(
                ". Task {id} could not be taken away again yet, so it still stands in the list: Workroom goes on trying. \
                 If Workroom is stopped before that, the task stays, with no entry in the record: discard it then"
            );
        }
        e
    }

    /// What the record says of a new task.
    fn new_task_detail(&self, new: &NewTask, made: Option<&Made>) -> Value {
        let NewTask {
            choices,
            agent,
            org,
            goal,
            placed,
            ..
        } = new;
        let mut detail = json!({"project": new.project_id, "title": new.title, "prompt": clip_clean(new.prompt, 4000), "model": choices.model, "effort": choices.effort, "mode": choices.mode, "kind": agent.kind.word(), "account": agent.id});
        if new.attached.attached() {
            // Their names and sizes; never their contents.
            detail["attachments"] = new.attached.shown();
        }
        if let Some(a) = &new.named {
            // The instructions in full: what the agent is told is in the record, as the file said it then.
            detail["named_agent"] =
                json!({"id": a.id, "name": a.name, "instructions": a.instructions});
            if !a.tools.is_empty() {
                detail["named_agent"]["tools"] = json!(a.tools);
            }
            if !a.messages.is_empty() {
                detail["named_agent"]["messages"] = json!(a.messages);
            }
            if !a.learned.is_empty() {
                detail["named_agent"]["notes"] = json!(a.learned);
            }
            if !a.skills.is_empty() {
                detail["named_agent"]["skills"] = json!(agent_files::skills::told(&a.skills));
            }
        }
        detail["org"] = json!(org.id);
        detail["workflow"] = json!({"id": placed.id, "sha": placed.sha, "step": placed.step});
        // `account` above is the item's own agent's: what runs a step that names no agent, and what takes a
        // message there. A step that names an agent runs as that agent's account, which may be another one, so
        // the record says each as the files are now: an item whose every step runs on a local model does not
        // read as one made for the default account.
        let step_agents = self.step_accounts(&placed.sha, &org.id, &new.dir);
        if !step_agents.is_empty() {
            detail["step_agents"] = json!(step_agents);
        }
        if !org.notes.is_empty() {
            // The organization's standing notes in full, as its file said them then: its author is told them.
            detail["org_notes"] = json!({"name": org.name, "notes": org.notes});
        }
        let (workspace, notes) = &new.workspace;
        if !notes.is_empty() {
            // Its workspace's, the same way.
            detail["workspace_notes"] = json!({"name": workspace, "notes": notes});
        }
        if !goal.id.is_empty() {
            // The goal, and its notes in full as the task was given them: its agent is told them.
            detail["goal"] = json!({"id": goal.id, "name": goal.name, "notes": goal.notes});
        }
        if !new.changes.is_empty() {
            detail["changes"] = json!(new.changes);
        }
        if !new.also.is_empty() {
            detail["also"] = json!(new.also);
        }
        if let Some(from) = &new.from {
            detail["from"] =
                json!({"task": from.task.id, "message": from.message, "commit": from.commit});
        }
        if !new.after.is_empty() {
            let how = if new.by_itself { "after" } else { "blocked_by" };
            detail[how] = json!(new.after);
        }
        if let Some(m) = made {
            // Made by a workflow, a schedule or a hook: the item that made it, or the schedule or hook, and the
            // person or event that set that off.
            if m.parent != 0 {
                detail["parent"] = json!(m.parent);
            }
            if !m.source.is_empty() {
                detail["source"] = json!(m.source);
            }
            detail["principal"] = json!(m.principal);
            if m.hold.is_some() {
                detail["held"] = json!(true);
            }
        }
        detail
    }

    /// For each step of a workflow's version that names an agent: the step, the agent, and the account a turn
    /// of that agent would run as now (null when the agent or its account cannot be used now).
    pub(super) fn step_accounts(&self, sha: &str, org: &str, dir: &str) -> Vec<Value> {
        let Ok(parsed) = self.version(sha) else {
            return Vec::new();
        };
        parsed["steps"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|step| {
                let id = step["agent"].as_str().filter(|a| !a.is_empty())?;
                let account = agents_page::named_agent(org, id)
                    .ok()
                    .and_then(|a| self.agent_of_kind(dir, a.runs_as()))
                    .map(|entry| entry.id);
                Some(json!({"step": step["id"], "agent": id, "account": account}))
            })
            .collect()
    }

    /// The task has come into the first step of its workflow: what that step says happens then, happens.
    fn enter_first_step(&self, id: i64, placed: &workflows::Placed, made: Option<&Made>) {
        let cause = match made {
            Some(m) if m.parent != 0 => {
                actions::Cause::event(format!("item:{}", m.parent), "create_items")
            }
            Some(m) => actions::Cause::event(m.principal.to_string(), m.by),
            None => actions::Cause::person("create"),
        };
        match made.and_then(|m| m.hold.as_deref()) {
            // Held: nothing of its first step runs until the person lets it (`release_task`). A task on the
            // built-in workflow runs nothing by itself, so there is nothing to hold.
            Some(why) if placed.id != crate::workflows::BUILTIN => self.flow_hold(id, why),
            Some(_) => {}
            None => self.flow_after(id, "enter", cause),
        }
    }
}

/// The model, thinking level and mode: the request's own, else the named agent's, else (with no named agent) the
/// project's model and level for its new tasks.
fn choices_of(
    asked: &Asked,
    named: Option<&NamedAgent>,
    project_model: Option<String>,
    project_effort: Option<String>,
) -> R<Choices> {
    let pick = |own: Option<&str>, otherwise: Option<&str>| {
        own.or(otherwise).unwrap_or_default().to_string()
    };
    let model = pick(
        asked.model,
        named.map(|a| a.model.as_str()).or(project_model.as_deref()),
    );
    let effort = pick(
        asked.effort,
        named
            .map(|a| a.effort.as_str())
            .or(project_effort.as_deref()),
    );
    if !composer::valid_choice(&model) || !composer::valid_choice(&effort) {
        return Err(no(
            400,
            "a model or thinking level is a name the agent offers: letters, digits, dots and dashes",
        ));
    }
    let mode = match pick(asked.mode, named.map(|a| a.mode.as_str())) {
        m if m.is_empty() => "ask".to_string(),
        m => m,
    };
    if !composer::MODES.contains(&mode.as_str()) {
        return Err(no(400, "mode is ask, accept-edits or plan"));
    }
    Ok(Choices {
        model,
        effort,
        mode,
    })
}
