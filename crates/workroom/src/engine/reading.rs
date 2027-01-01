//! What the page reads: the state, a task's view, its events, its diff and files, the record, consent, and the
//! record's check.

use super::at_once::{by_task, AtOnce};
use super::*;

/// When a turn of the task starts by itself, from its row of `resume_after_limit`: at `resumes_at` for one that was cut;
/// for one kept until Workroom has restarted (`restart.rs`) as soon as it has, which has no time to say
/// (`starts_after_restart`). A kept one whose account rests since then waits for that reset as well. Neither says why
/// the task waits, which is `waits` (`waits.rs`).
fn say_resumes(task: &mut Value, row: Option<&Value>) {
    let at = row.map_or(Value::Null, |r| r["at"].clone());
    let kept = row.is_some_and(|r| r["held"] == 1) && at.as_i64().is_some_and(|at| at <= now());
    task["resumes_at"] = if kept { Value::Null } else { at };
    task["starts_after_restart"] = json!(kept);
}

/// What of an open task that is not at work may start by itself, one row a task (`?1`: that task alone, 0 for all): the
/// turn kept in `resume_after_limit`, one message of the person's, and whether another agent's waits. The message is the
/// one that starts the task if any does (`next_queued`): one to go now, else one promised to go by itself (`rest`), else
/// the first that waits, which goes after a turn that ended well.
const TO_START: &str = "SELECT t.id AS task_id, r.at, r.held, r.restart, r.tries, r.since, r.cut_turn, \
     q.now AS message_now, q.rest AS message_rest, q.created_ts AS message_since, \
     t.id IN (SELECT to_task FROM messages WHERE state = 'waiting') AS told \
   FROM seen_tasks t \
   LEFT JOIN (SELECT task_id, MAX(at) AS at, MAX(held) AS held, MAX(why = 'restart') AS restart, MAX(tries) AS tries, \
     MAX(since) AS since, MAX(cut_turn) AS cut_turn FROM resume_after_limit GROUP BY task_id) r ON r.task_id = t.id \
   LEFT JOIN queued q ON q.id = (SELECT w.id FROM queued w WHERE w.task_id = t.id AND (w.held = 0 OR w.now = 1) \
     ORDER BY w.now DESC, w.rest DESC, w.pos, w.id LIMIT 1) \
   WHERE t.state IN ('new', 'idle') AND (?1 = 0 OR t.id = ?1) \
     AND (r.at IS NOT NULL OR q.id IS NOT NULL OR t.id IN (SELECT to_task FROM messages WHERE state = 'waiting'))";

/// What a task's next turn waits for is made of it in `waits.rs`.
pub(super) fn to_start(c: &Connection, task_id: i64) -> Result<Vec<Value>, String> {
    db::rows(c, TO_START, params![task_id])
}

/// What of a task's row is in the task's own view and not in the state, which the page reads again at every turn: long
/// texts, the same for hundreds of tasks, and the report of its agents, which the state has beside the tasks.
const ONLY_IN_ITS_VIEW: &[&str] = &[
    "agent_report",
    "prompt",
    "agent_notes",
    "org_notes",
    "workspace_notes",
    "goal_notes",
];

/// The last thing the agent of each task did. For each task its newest event of each kind is looked up in the index:
/// grouped, every such event of every conversation would be read.
pub(super) const LAST_ACTS: &str =
    "SELECT e.task_id, e.ts, e.kind, e.data FROM seen_tasks t JOIN events e ON e.id = max( \
     COALESCE((SELECT MAX(id) FROM events WHERE kind = 'tool' AND task_id = t.id), 0), \
     COALESCE((SELECT MAX(id) FROM events WHERE kind = 'say' AND task_id = t.id), 0), \
     COALESCE((SELECT MAX(id) FROM events WHERE kind = 'ask' AND task_id = t.id), 0)) \
   WHERE t.state != 'discarded'";

/// The rows of the state's projects, tasks, requests and held messages. They are read in one go
/// ([`StateRows::read`]), so that these fit each other: what they need of a new table is read there too, not by a
/// query of its own later.
struct StateRows {
    projects: Vec<Value>,
    tasks: Vec<Value>,
    /// The latest event, by its `id`.
    last: Option<Value>,
    /// The requests and questions that wait for the person.
    waiting: Vec<Value>,
    /// The messages between agents that are held for the person.
    held: Vec<Value>,
    /// What a person allowed for every task of a project.
    granted: Vec<Value>,
    beside: BesideTasks,
}

/// The rows that say more of the tasks, each with its `task_id`, besides those that say where each stands
/// (`at_once.rs`). All but `sessions` have one row a task at most.
struct BesideTasks {
    sessions: Vec<Value>,
    /// When the task came to its state.
    state_events: Vec<Value>,
    /// The last thing its agent did.
    act_events: Vec<Value>,
}

impl StateRows {
    /// Every row of the state, in one call of `Engine::db`, that of [`Engine::at_once`]: nothing another thread writes
    /// comes between two of these queries (`page_reads.rs` reads as of one moment; the connection for everything is
    /// held throughout).
    fn read(c: &Connection) -> Result<StateRows, String> {
        let projects = project_folder::all(c)?;
        let tasks = db::rows(
            c,
            "SELECT * FROM seen_tasks WHERE state != 'discarded' ORDER BY id DESC",
            [],
        )?;
        let sessions = db::rows(
            c,
            // With what accounts searched for the task (`budgets::searches`).
            "SELECT task_id, cost_usd, no_cost FROM (\
               SELECT 0 AS turns, id, task_id, cost_usd, no_cost FROM searches WHERE state != 'not_started' \
               UNION ALL SELECT 1, id, task_id, cost_usd, no_cost FROM sessions) ORDER BY turns, id",
            [],
        )?;
        let last = db::one(c, "SELECT COALESCE(MAX(id), 0) AS id FROM events", [])?;
        let waiting = db::rows(
            c,
            "SELECT p.id AS permission_id, p.task_id, p.tool, p.input, p.asked_ts, t.title FROM permissions p \
             JOIN seen_tasks t ON t.id = p.task_id WHERE p.state = 'pending' AND t.state != 'discarded' ORDER BY p.id",
            [],
        )?;
        let granted = db::rows(c, "SELECT * FROM project_rules ORDER BY id", [])?;
        let state_events = db::rows(
            c,
            "SELECT task_id, ts FROM events \
             WHERE id IN (SELECT MAX(id) FROM events WHERE kind = 'state' GROUP BY task_id)",
            [],
        )?;
        let act_events = db::rows(c, LAST_ACTS, [])?;
        let held = db::rows(
            c,
            "SELECT m.id, m.uid, m.from_task, m.from_name, m.to_task, m.text, m.needs_reply, m.why, m.created_ts, \
             t.title AS to_title, f.title AS from_title FROM messages m JOIN seen_tasks t ON t.id = m.to_task \
             LEFT JOIN tasks f ON f.id = m.from_task WHERE m.state = 'held' AND t.state != 'discarded' ORDER BY m.id",
            [],
        )?;
        Ok(StateRows {
            projects,
            tasks,
            last,
            waiting,
            held,
            granted,
            beside: BesideTasks {
                sessions,
                state_events,
                act_events,
            },
        })
    }
}

/// What the rows beside the tasks add to each, by the task's id.
struct TaskFacts {
    sessions: HashMap<i64, Vec<Value>>,
    state_events: HashMap<i64, Value>,
    act_events: HashMap<i64, Value>,
    /// How many messages to the task are held for the person.
    held: HashMap<i64, usize>,
}

impl TaskFacts {
    fn of(rows: BesideTasks, held_messages: &[Value]) -> TaskFacts {
        let mut sessions: HashMap<i64, Vec<Value>> = HashMap::new();
        for s in rows.sessions {
            sessions
                .entry(s["task_id"].as_i64().unwrap_or(0))
                .or_default()
                .push(s);
        }
        let mut held: HashMap<i64, usize> = HashMap::new();
        for m in held_messages {
            *held.entry(m["to_task"].as_i64().unwrap_or(0)).or_default() += 1;
        }
        TaskFacts {
            sessions,
            state_events: by_task(rows.state_events),
            act_events: by_task(rows.act_events),
            held,
        }
    }

    /// Put on a task what its own rows say.
    fn add_to(&self, task: &mut Value, every: &AtOnce) {
        let tid = task["id"].as_i64().unwrap_or(0);
        task["last_turn"] = every.ended.get(&tid).map_or(Value::Null, last_turn_of);
        // For the Overview: when it came to its state, and the last thing its agent did.
        task["state_ts"] = match self.state_events.get(&tid) {
            Some(e) => e["ts"].clone(),
            None => task["created_ts"].clone(),
        };
        task["activity"] = self.act_events.get(&tid).map_or(Value::Null, activity_of);
        // One with a turn that was cut or kept: Workroom starts it by itself at this time.
        say_resumes(task, every.to_start.get(&tid));
        task["pending"] = json!(every.pending.get(&tid).copied().unwrap_or(0));
        task["messages_held"] = json!(self.held.get(&tid).copied().unwrap_or(0));
        let (cost, no_cost) = cost_of(self.sessions.get(&tid).map_or(&[], Vec::as_slice));
        task["cost_usd"] = cost;
        task["no_cost"] = json!(no_cost);
        // The task's latest check, and whether it ran on the commit the task is at.
        task["check"] = every.checks.get(&tid).map_or(Value::Null, |c| {
            json!({"state": c["state"], "current": c["head"] != "" && c["head"] == task["head_sha"]})
        });
        // What the quick check said is a thing of its own, and only where no check has looked at the work as it is now
        // (`AtOnce::quick_of`).
        task["quick_check"] = every.quick_of(task).map_or(Value::Null, |(q, current)| {
            let mut own = json!({"state": q["state"], "current": current});
            own["words"] = json!(quick_after::words(&own, q));
            own
        });
    }
}

/// How a task's last turn ended, from its row.
fn last_turn_of(r: &Value) -> Value {
    let outcome = clip_ends(r["outcome"].as_str().unwrap_or(""), 600);
    json!({"state": r["state"], "outcome": outcome, "ended_ts": r["ended_ts"], "cut_why": r["cut_why"]})
}

/// The last thing a task's agent did, from its event, cut short.
fn activity_of(event: &Value) -> Value {
    let data = event["data"]
        .as_str()
        .and_then(|s| serde_json::from_str::<Value>(s).ok());
    let mut data = data.unwrap_or(Value::Null);
    // What it said, as one plain line: a card has no room to render Markdown.
    if let Some(said) = data.get_mut("text").filter(|_| event["kind"] == "say") {
        *said = json!(glance::line(said.as_str().unwrap_or(""), 240));
    }
    let data = each_text(&data, &|s| glance::shorten(s, 240));
    json!({"ts": event["ts"], "kind": event["kind"], "data": data})
}

/// What a task's turns reported they cost, added up from its sessions, and why there is none (empty for no reason).
/// Where none reported a cost and one said why not, the total is unknown (null) with that reason: a turn on a model
/// server of the person's own has no cost to show.
fn cost_of(sessions: &[Value]) -> (Value, &str) {
    let cost: f64 = sessions
        .iter()
        .map(|s| s["cost_usd"].as_f64().unwrap_or(0.0))
        .sum();
    let no_cost = sessions
        .iter()
        .rev()
        .find_map(|s| s["no_cost"].as_str().filter(|w| !w.is_empty()));
    match no_cost {
        Some(why) if cost == 0.0 => (Value::Null, why),
        _ => (json!(cost), no_cost.unwrap_or("")),
    }
}

/// The messages between agents that are held for the person (`messages/`), oldest first: Needs you lists them, and
/// each task counts its own. Their text is whole: the person reads all of what they let go or drop.
fn held_messages(mut rows: Vec<Value>) -> Vec<Value> {
    for m in rows.iter_mut() {
        m["needs_reply"] = json!(m["needs_reply"] == json!(1));
    }
    rows
}

/// The agents a new task of a project can run as (`kinds_offered`). The project's own choice for new tasks, when it is
/// offered, is the one a task runs when nobody chooses: it goes first, as the default (`project_controls`).
fn kinds_of_project(agents: &crate::settings::Agents, dir: &str, chosen: &str) -> Vec<Value> {
    // `word` is what a task names: a kind's word, or an account's id.
    let mut kinds = kinds_offered(agents, dir);
    if let Some(i) = kinds
        .iter()
        .position(|k| !chosen.is_empty() && k["word"] == chosen)
    {
        for k in kinds.iter_mut() {
            k["default"] = json!(false);
        }
        let mut first = kinds.remove(i);
        first["default"] = json!(true);
        first["project"] = json!(true);
        kinds.insert(0, first);
    }
    kinds
}

/// An agent's rules, in the settings' words.
fn rules_words(rules: &rules::Rules) -> Value {
    json!({
        "edits": rules.edits.word(),
        "commands": rules.commands.word(),
        "other_tools": rules.other_tools.word(),
        "read_commands": if rules.read_commands { "allow" } else { "ask" },
    })
}

/// Whether an entry is one a reading of the record asked for: a task's, or one whose action starts with `actions`, or
/// any.
fn asked<'a>(task_id: Option<i64>, actions: Option<&'a str>) -> impl FnMut(&Value) -> bool + 'a {
    let want = task_id.map(subject);
    move |e| {
        // A task's entries: those about it, and the decisions an earlier version kept for it, which are about their
        // area and name the task.
        want.as_deref().is_none_or(|s| {
            e["subject"] == s
                || (e["action"] == "decision" && e["detail"]["task"].as_i64() == task_id)
        }) && actions.is_none_or(|a| e["action"].as_str().is_some_and(|n| n.starts_with(a)))
    }
}

/// Take out of a task what its agent was told of its notes and skills, also of the one it was made to run as
/// (`own_agent`): that is on the agent's own page, which is its organization's alone.
fn without_learned(task: &mut Value) {
    let clear = |who: &mut Value| {
        if let Some(o) = who.as_object_mut() {
            o.remove("agent_learned");
            o.remove("agent_skills");
        }
    };
    clear(task);
    let own = task["own_agent"].as_str();
    if let Some(mut own) = own.and_then(|t| serde_json::from_str::<Value>(t).ok()) {
        clear(&mut own);
        task["own_agent"] = json!(own.to_string());
    }
}

impl Engine {
    // ------------------------------------------------------------------ reading

    /// Every request and question that waits on the person, oldest first, with one line on what it is about, and the
    /// words offered for "always allow" under its task's rules.
    fn requests_waiting(&self, rows: Vec<Value>) -> Vec<Value> {
        let mut allowed_of: HashMap<i64, (Vec<rules::Grant>, rules::Rules)> = HashMap::new();
        let allow_days = self.agents().project_allow_secs / 86_400;
        rows.into_iter()
            .map(|mut w| {
                let input = w["input"]
                    .as_str()
                    .and_then(|s| serde_json::from_str::<Value>(s).ok())
                    .unwrap_or(Value::Null);
                let tool = w["tool"].as_str().unwrap_or("");
                w["what"] = json!(called(tool, &input).unwrap_or_else(|| summarize(tool, &input)));
                let task_id = w["task_id"].as_i64().unwrap_or(0);
                let allowed = allowed_of
                    .entry(task_id)
                    .or_insert_with(|| self.allowed_now(task_id));
                let tool = w["tool"].as_str().unwrap_or("").to_string();
                say_offer(&mut w, &tool, &input, allowed);
                w["allow_days"] = json!(allow_days);
                if let Some(o) = w.as_object_mut() {
                    o.remove("input");
                }
                w
            })
            .collect()
    }

    /// Put on a project what its agents run with, where it has settings of its own, and what a person allowed for
    /// every task of it (`granted`: the rows of every project).
    fn add_to_project(
        &self,
        project: &mut Value,
        agents: &crate::settings::Agents,
        granted: &[Value],
    ) {
        let dir = project.folder().to_string();
        let own: Vec<&str> = agents
            .own
            .get(&dir)
            .map(|v| v.iter().map(|(k, _)| *k).collect())
            .unwrap_or_default();
        project["own_settings"] = json!(own);
        project["org"] = json!(agents.org_of(&dir));
        if let Some(workspace) = agents.workspaces.get(&dir) {
            project["workspace"] = json!(workspace);
        }
        project["allowed"] = allowed_rows(
            granted
                .iter()
                .filter(|r| r["project_id"] == project["id"])
                .cloned()
                .collect(),
        );
        let chosen = project["task_kind"].as_str().unwrap_or("");
        project["kinds"] = json!(kinds_of_project(agents, &dir, chosen));
        // As its organization and its workspace hold them: what the project's agents run with.
        let a = agents.for_dir(&dir);
        let rules = self.holds_project(agents, &dir).rules(&a.rules);
        project["agent"] = json!({
            "id": a.id,
            "kind": a.kind.name(),
            "network": a.reaches(),
            "rules": rules_words(&rules),
        });
    }

    /// Put on every task what its own rows say (`facts`), its place in the line for room and in its workflow, and
    /// whether it is a quick chat.
    fn add_to_tasks(
        &self,
        tasks: &mut [Value],
        facts: &TaskFacts,
        every: &AtOnce,
        chats_id: Option<&Value>,
    ) {
        // The tasks that wait in line for room (what for, and how many are ahead), or for other tasks to be finished.
        let all = waits::HoldsAll::default();
        let mut in_line = self.waits_view(&all);
        // And those with a heavy command that waits for the machine (`check_line.rs`).
        let mut heavy = self.heavy_view();
        // And those whose finished work waits to go into the project (`finish_line.rs`).
        let mut finished = self.finish_view();
        let several = self.tasks_with_parts();
        for task in tasks.iter_mut() {
            facts.add_to(task, every);
            // One that has not begun: the line of runs knows what it waits for.
            if let Some(project) = every.quick.get(&task["id"].as_i64().unwrap_or(0)) {
                let own = &mut task["quick_check"];
                if own["state"] == "running" {
                    self.say_quick_waits(project["task_id"].as_i64().unwrap_or(0), own);
                    own["words"] = json!(quick_after::words(own, project));
                    if let Some(own) = own.as_object_mut() {
                        own.remove("waits");
                    }
                }
            }
            // The final step of its own workflow it has come to, its work not merged yet: Finish is left to do.
            task["ended_in"] = self.ended_in_flow(task, &mut every.versions.borrow_mut());
            let tid = task["id"].as_i64().unwrap_or(0);
            let line = in_line.remove(&tid).unwrap_or(Value::Null);
            task["waits"] = self.waits_for(task, every.to_start.get(&tid), &all);
            task["line"] = self.say_line(tid, line, &task["waits"], &all);
            task["command_waits"] = heavy.remove(&tid).unwrap_or(Value::Null);
            task["own_words_tries"] = json!(self.own_words_tries(tid));
            task["finish_line"] = finished.remove(&tid).unwrap_or(Value::Null);
            if several.contains(&tid) {
                task["several"] = json!(true);
            }
            actions::show_own_agent(task);
            task["chat"] = json!(chats_id == Some(&task["project_id"]));
            without_learned(task);
            if let Some(o) = task.as_object_mut() {
                o.retain(|name, _| !ONLY_IN_ITS_VIEW.contains(&name.as_str()));
            }
        }
    }

    /// Everything the page shows of all there is, but for whose move each task waits for ([`Engine::state`]), and the
    /// rows that say it. What it says of projects, tasks and requests is from rows read in one go
    /// ([`StateRows::read`]).
    pub(super) fn state_read(&self) -> R<(Value, AtOnce)> {
        let agents = self.agents();
        let agent = &agents.every;
        let (rows, every) = self.at_once(None, StateRows::read)?;
        let StateRows {
            mut projects,
            mut tasks,
            last,
            waiting,
            held,
            granted,
            beside,
        } = rows;
        let waiting = self.requests_waiting(waiting);
        let held = held_messages(held);
        // The quick chats' project is Workroom's own, not one of the person's: its tasks say they are chats.
        let chats_id = projects
            .iter()
            .find(|p| p["kind"] == chats::CHATS)
            .map(|p| p["id"].clone());
        projects.retain(|p| p["kind"] != chats::CHATS);
        let mut together = self.together_now()?;
        for project in projects.iter_mut() {
            self.add_to_project(project, &agents, &granted);
            // The other projects its tasks may change.
            let id = project["id"].as_i64().unwrap_or(0);
            project["together"] = json!(together.remove(&id).unwrap_or_default());
        }
        let facts = TaskFacts::of(beside, &held);
        self.add_to_tasks(&mut tasks, &facts, &every, chats_id.as_ref());
        let (proposals, shares) = (self.open_proposals(), self.open_shares());
        let state = json!({
            // What waits for the person: how much, which tasks, and which wait for somebody else. `whose_move.rs` fills it.
            "needs_you": null,
            "product": "Workroom",
            "version": env!("CARGO_PKG_VERSION"),
            "home": self.home.to_string_lossy(),
            "agent": {
                "id": agent.id,
                "kind": agent.kind.name(),
                "program": agent.program.to_string_lossy(),
                "sign_in": if agent.login_file.is_some() { "the program's own sign-in, shown to it read-only" } else { "none" },
                "network": agent.reaches(),
                "sandbox": Backend::Bwrap.label(),
                // Some project's agents may run without one, by the person's choice.
                "some_open": crate::orgs::sandbox_off_here(agents.sandbox_off.clone()).open().is_some(),
                "rules": rules_words(&agent.rules),
            },
            "projects": projects,
            // The project that holds the quick chats, once there is one; its tasks are marked `chat`.
            "chats_project": chats_id,
            // The agents a quick chat can run: those every project without settings of its own can.
            "chat_kinds": kinds_offered(&agents, &self.home.join("chats").to_string_lossy()),
            // The agents a task on a project with no settings of its own can run, what new work runs as first, each
            // with the places it reaches: setup and Settings say them.
            "kinds": kinds_offered(&agents, ""),
            "tasks": tasks,
            // What each agent last said it offers: the reply box's menus, for a task whose agent has not reported yet.
            "agent_reports": self.reports_by_agent(),
            "last_event": last.map_or(json!(0), |l| l["id"].clone()),
            "waiting": waiting,
            "held_messages": held,
            // Follow-up tasks agents proposed, waiting for the person to start or dismiss (`proposals.rs`).
            "proposals": proposals,
            // Changes of an agent's notes and skills that an agent suggested, waiting for the person (`suggestions.rs`).
            "suggestions": self.open_suggestions(),
            // Folders agents asked to read, waiting for the person to pick and allow, or say no (`shares.rs`).
            "shares": shares,
            // Links between tasks (`links.rs`): each `blocks` link says whether its blocker has ended.
            "links": self.state_links(),
            // Requests between goals that are open, or were answered in the last day (`requests.rs`).
            "requests": self.requests_now(),
            // "Before you start" waits to be read: a change made anywhere (an account added, a setting, the terminal)
            // shows the page's banner at its next reading of the state.
            "consent_needed": self.require_consent().is_err(),
            // The restart of Workroom that waits for running work to end, if one does (`restart.rs`).
            "restart": self.restart_view(),
        });
        Ok((state, every))
    }

    pub(super) fn parse_events(rows: Vec<Value>) -> Vec<Value> {
        rows.into_iter()
            .map(|mut e| {
                let data = e["data"]
                    .as_str()
                    .and_then(|s| serde_json::from_str(s).ok());
                e["data"] = data.unwrap_or(Value::Null);
                e
            })
            .collect()
    }

    pub(super) fn last_author_turn(&self, task_id: i64) -> R<Value> {
        let row = self.db(|c| {
            db::one(
                c,
                "SELECT t.state, t.outcome, t.ended_ts, t.cut_why FROM turns t JOIN sessions s ON s.id = t.session_id \
                 WHERE s.task_id = ?1 AND s.role = 'author' AND t.state != 'running' \
                 ORDER BY t.id DESC LIMIT 1",
                params![task_id],
            )
        })?;
        Ok(row.map_or(Value::Null, |r| {
            let outcome = clip_ends(r["outcome"].as_str().unwrap_or(""), 600);
            json!({"state": r["state"], "outcome": outcome, "ended_ts": r["ended_ts"], "cut_why": r["cut_why"]})
        }))
    }

    pub fn task_view(&self, task_id: i64) -> R<Value> {
        self.task_view_after(task_id, 0)
    }

    /// The task's view with only its events after `after` (0: its last [`MAX_VIEW_EVENTS`], as `task_view`). The page
    /// keeps the events it has and asks for the new ones alone, so following a task with a long conversation reads
    /// kilobytes, not its whole conversation each time. `events_after` says which events the answer starts after;
    /// `events_cut` that more came than an answer holds, and the page reads the whole view instead.
    pub fn task_view_after(&self, task_id: i64, after: i64) -> R<Value> {
        // The task, its turns and the messages that wait in it are read in one go, as they are written (a waiting
        // message leaves the line as its turn begins and the task works): a view never shows a turn running in a task
        // read a moment before as idle, with the message it sends gone from the line.
        // With them, whether its workflow is acting on it at that moment: asked later, a task read between a move and
        // what its new step does on entering would be shown at rest there (`with_acted_on`).
        let ((task, searches, sessions, turns, mut perms, events, queued, to_start, attached_row, last_turn_row), acted_on) =
            self.with_acted_on(|| self.db(|c| {
            Ok((
                db::one(c, "SELECT * FROM tasks WHERE id = ?1", params![task_id])?,
                crate::budgets::searches_of(c, task_id)?,
                db::rows(c, "SELECT * FROM sessions WHERE task_id = ?1 ORDER BY id", params![task_id])?,
                db::rows(
                    c,
                    "SELECT t.* FROM turns t JOIN sessions s ON s.id = t.session_id WHERE s.task_id = ?1 ORDER BY t.id",
                    params![task_id],
                )?,
                db::rows(
                    c,
                    // How many requests the same turn made before each one, so the page can show a new request as new and
                    // not as the last one coming back.
                    "SELECT p.*, (SELECT COUNT(*) FROM permissions q WHERE q.turn_id = p.turn_id AND q.id < p.id) AS asked_before \
                     FROM permissions p WHERE p.task_id = ?1 AND p.state = 'pending' ORDER BY p.id",
                    params![task_id],
                )?,
                if after > 0 {
                    db::rows(
                        c,
                        &format!("SELECT * FROM events WHERE task_id = ?1 AND id > ?2 ORDER BY id LIMIT {MAX_VIEW_EVENTS}"),
                        params![task_id, after],
                    )?
                } else {
                    db::rows(
                        c,
                        &format!("SELECT * FROM (SELECT * FROM events WHERE task_id = ?1 ORDER BY id DESC LIMIT {MAX_VIEW_EVENTS}) ORDER BY id"),
                        params![task_id],
                    )?
                },
                composer::queued_in(c, task_id)?,
                to_start(c, task_id)?,
                db::one(
                    c,
                    "SELECT extra FROM task_attachments WHERE task_id = ?1",
                    params![task_id],
                )?,
                db::one(
                    c,
                    "SELECT t.state, t.outcome, t.ended_ts, t.cut_why FROM turns t JOIN sessions s ON s.id = t.session_id \
                     WHERE s.task_id = ?1 AND s.role = 'author' AND t.state != 'running' \
                     ORDER BY t.id DESC LIMIT 1",
                    params![task_id],
                )?,
            ))
        }))?;
        // A test holds the view here, between this read and what is said of it, until a workflow's move has ended.
        crate::test_hooks::wait(test_hook!("WORKROOM_TEST_VIEW_HOLD"));
        let mut task = task.ok_or_else(|| not_found("task", task_id))?;
        // What each turn might do with the work, in the word a workflow's file has for it.
        let turns = turns
            .into_iter()
            .map(|mut t| {
                t["access"] = json!(Access::of_row(&t).word());
                t
            })
            .collect::<Vec<_>>();
        // A turn that was cut or kept starts by itself; the page says that and what it waits for, not "failed".
        let all = waits::HoldsAll::default();
        say_resumes(&mut task, to_start.first());
        task["waits"] = self.waits_for(&task, to_start.first(), &all);
        let line = self
            .waits_view(&all)
            .remove(&task_id)
            .unwrap_or(Value::Null);
        task["line"] = self.say_line(task_id, line, &task["waits"], &all);
        task["command_waits"] = self.heavy_view().remove(&task_id).unwrap_or(Value::Null);
        task["own_words_tries"] = json!(self.own_words_tries(task_id));
        task["finish_line"] = self.finish_view().remove(&task_id).unwrap_or(Value::Null);
        task["changes"] = json!(named_files::expected_of(&task));
        task["same_files"] = self.same_files_view(task_id);
        task["also"] = json!(self.parts_view(task_id)?);
        // What went with the task's own prompt, by name and size: what the person attached, or, for a task the
        // project's coordinator made, the summaries it handed on (`lead_choices.rs`).
        task["prompt_attachments"] = attached_row
            .map(|row| composer::Extra::stored_in(&row))
            .unwrap_or_default()
            .shown();
        task["last_turn"] = last_turn_row.map_or(Value::Null, |r| {
            let outcome = clip_ends(r["outcome"].as_str().unwrap_or(""), 600);
            json!({"state": r["state"], "outcome": outcome, "ended_ts": r["ended_ts"], "cut_why": r["cut_why"]})
        });
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        // The words offered for "always allow" are those that would cover the command, with what the task allows.
        let allowed = if perms.is_empty() {
            (Vec::new(), rules::Rules::default())
        } else {
            self.allowed_now(task_id)
        };
        let days = self.agents().project_allow_secs / 86_400;
        for p in perms.iter_mut() {
            let input = p["input"]
                .as_str()
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or(Value::Null);
            let tool = p["tool"].as_str().unwrap_or("").to_string();
            say_offer(p, &tool, &input, &allowed);
            p["input"] = input;
            p["service"] = self.service_asked(p["tool"].as_str().unwrap_or(""));
            // How many days "always allow" for the project holds (`rules.project_allow_days`), 0 for until taken back.
            p["allow_days"] = json!(days);
        }
        let chat = project["kind"] == chats::CHATS;
        task["chat"] = json!(chat);
        let step_agent = super::runs_as::step_agent(&task);
        let agent_paused = self.paused_on(&task, true);
        let agent = self.task_agent(task_id).ok();
        // Where the task stands in its workflow: its step, whether it waits for the person and why, the words
        // offered, and what the workflow last did.
        let workflow = self.flow_view(&task, acted_on.has(&task));
        // Handed on to whose move it is, which is said after this view is read (`whose_move.rs`, `with_move`).
        task["acted_on"] = json!(acted_on.has(&task));
        // The step that ended its workflow, as the state's list of tasks says it: the page reads it here too.
        task["ended_in"] = self.ended_in_flow(&task, &mut HashMap::new());
        // Who speaks in it now, and what it runs as, in the person's words (an account's label, not its id).
        task["speaker"] = json!(self.speaker(task_id));
        self.say_runs_as(&mut task);
        // The item's agent is the one it was made to run as; the one a step put on it is beside it (`agent_on`).
        actions::show_own_agent(&mut task);
        without_learned(&mut task);
        Ok(json!({
            "task": task,
            "project": project,
            // A quick chat: no project of the person's, nothing to finish.
            "chat": chat,
            // A cost no program reported is null here, with `no_cost` saying why.
            "sessions": db::unknown_costs(sessions),
            "turns": db::unknown_costs(turns),
            // What accounts searched for it, which its cost counts too.
            "searches": searches,
            "permissions": perms,
            // What a person allowed without asking, in words: in this task, then for its project.
            "rules": self.grants(task_id).iter().map(|g| if !g.project { g.words() } else if chat { format!("{} (every quick chat)", g.words()) } else { format!("{} (this project)", g.words()) }).collect::<Vec<_>>(),
            // Those given for this task alone, each to be taken back (`remove_task_rule`).
            "task_rules": self.task_allowed(task_id),
            "check": self.last_check(task_id),
            // Beside it and never in it: the quick check after a turn, where the check waits for Finish.
            "quick_check": self.quick_standing(task_id),
            // The places the task's agent reaches, as its sandbox is made (`AgentEntry::reaches`): its account's own,
            // not those of what new work runs as. None when the settings no longer offer what it runs as.
            "network": agent.as_ref().map(|a| a.reaches()),
            // It works with no sandbox, by the person's choice: nothing holds it to those places.
            "no_sandbox": self.has_no_sandbox(task_id),
            // The settings no longer offer what the task runs as: who took it out, and when (`agent_turned_off`).
            "agent_off": self.agent_off(task_id),
            // Its account's limit is used up, or it is not signed in: the page offers another agent there.
            "account_stop": self.account_stop(task_id),
            // The agent the step it is in put on it, whose file says what it runs as: the task cannot be moved then.
            "step_agent": step_agent,
            // Its agent is paused: another one that takes the task goes on without that one's instructions and tools.
            "agent_paused": agent_paused.map(|p| json!({"name": p.name, "why": p.why()})),
            // What a command the agent runs reaches: Claude Code's own command sandbox, switched on by the wall,
            // takes the network from its commands (`wall::settings`); another program's reach what is open to them.
            "commands_network": agent.as_ref().map(|a| if a.protocol() == Protocol::ClaudeStream { Vec::new() } else { a.commands_reach() }),
            "workflow": workflow,
            "queued": queued,
            "events_cut": events.len() >= MAX_VIEW_EVENTS,
            "events_after": after,
            "events": Self::parse_events(events),
        }))
    }

    pub fn events_after(&self, after: i64) -> Vec<Value> {
        Self::parse_events(
            self.db(|c| {
                db::rows(
                    c,
                    &format!("SELECT * FROM events WHERE id > ?1 ORDER BY id LIMIT {EVENT_BATCH}"),
                    params![after],
                )
            })
            .unwrap_or_default(),
        )
    }

    pub fn diff(&self, task_id: i64) -> R<Value> {
        let mut diff = self.diff_cut(task_id, MAX_PATCH)?;
        // Read at Finish as one with it: the task's own commit names theirs (`parts_heads.rs`).
        let also = self.parts_diff(task_id, MAX_PATCH)?;
        if !also.is_empty() {
            let own = self.task(task_id)?.project_id;
            diff["project"] = json!(self.project(own)?.name.as_str());
            diff["also"] = json!(also);
        }
        Ok(diff)
    }

    /// The work of a task in the other projects it changes, each as `diff` gives a task's, with its project.
    fn parts_diff(&self, task_id: i64, max_patch: usize) -> R<Vec<Value>> {
        let (parts, names) = (self.parts_of(task_id)?, self.parts_view(task_id)?);
        let mut all = Vec::new();
        for (part, name) in parts.iter().zip(names) {
            let mut diff = self.diff_cut(part["id"].as_i64().unwrap_or(0), max_patch)?;
            diff["project_id"] = name["project_id"].clone();
            diff["project"] = name["project"].clone();
            let other = self.project(part["project_id"].as_i64().unwrap_or(0))?;
            diff["into"] = json!(other.base_branch());
            all.push(diff);
        }
        Ok(all)
    }

    /// The task's change as `diff` gives it, with its patch cut at `max_patch` bytes: 0 for the list of files alone.
    pub(crate) fn diff_cut(&self, task_id: i64, max_patch: usize) -> R<Value> {
        let task = self.counted(self.row("tasks", task_id)?);
        let (worktree, base) = (
            task["worktree"].as_str().unwrap_or(""),
            task["base_sha"].as_str().unwrap_or(""),
        );
        if worktree.is_empty() {
            return Ok(
                json!({"base": "", "head": "", "stat": "", "files": [], "patch": "", "cut": false}),
            );
        }
        let wt = Path::new(worktree);
        // Where the base branch is now, for an open task: it may have moved on since the task started, and a finish
        // merges onto where it is then, not onto `base`.
        let mut base_tip = String::new();
        // Files in the worktree that no commit holds (edited there by hand since the last turn): a finish does not
        // take them, and its confirm says so.
        let mut uncommitted = None;
        let (d, head, dir) = if wt.is_dir() && worktree::is_worktree(wt) {
            uncommitted = worktree::uncommitted_work(wt).ok();
            let d = worktree::diff(wt, base, max_patch).map_err(|e| no(500, e))?;
            if !TaskState::is_closed(&task) {
                let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
                base_tip = worktree::head_of(Path::new(project.folder()), project.base_branch())
                    .unwrap_or_default();
            }
            (d, worktree::head(wt).unwrap_or_default(), wt.to_path_buf())
        } else {
            // A merged task's worktree is removed (`tidy.rs`), a discarded one's too: the change is read in the
            // project folder, to the branch's tip while it is there, else to the last commit the task kept.
            let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
            let repo = Path::new(project.folder());
            let branch = task["branch"].as_str().unwrap_or("");
            let head = if !branch.is_empty() && worktree::branch_exists(repo, branch) {
                worktree::head_of(repo, branch).unwrap_or_default()
            } else {
                task["head_sha"].as_str().unwrap_or("").to_string()
            };
            if head.is_empty() || base.is_empty() {
                return Ok(
                    json!({"base": base, "head": head, "branch": task["branch"], "stat": "", "files": [], "patch": "", "cut": false}),
                );
            }
            let d = worktree::diff_to(repo, base, &head, max_patch).map_err(|e| no(500, e))?;
            (d, head, repo.to_path_buf())
        };
        // How many commits the branch has since it left the base: what Finish would bring, as its confirmation says.
        let commits = worktree::commits_between(&dir, base, &head).ok();
        // What Finish runs after the merge, so its confirm can name it.
        let project = self
            .row("projects", task["project_id"].as_i64().unwrap_or(0))
            .ok();
        let command = |name: &str| {
            let set = project.as_ref().and_then(|p| p[name].as_str());
            set.unwrap_or("").to_string()
        };
        Ok(json!({
            "after_finish": command("after_finish"),
            "after_group": command("after_group"),
            // A plain folder whose history Workroom keeps: the page speaks of keeping the work, not of git.
            "kept": project.as_ref().is_some_and(kept::is_kept),
            "base": base,
            "base_tip": base_tip,
            "head": head,
            "branch": task["branch"],
            "commits": commits,
            "stat": d.stat,
            "files": d.files.iter().map(|(s, f)| json!({"status": s, "path": f})).collect::<Vec<_>>(),
            "patch": d.patch,
            "cut": d.cut,
            "uncommitted": uncommitted,
        }))
    }

    /// One file of the task's change as it was where the work started (`side` "old") and as it is (`side` "new"), for
    /// the Changes view's previews (rendered Markdown, a table, a picture): text up to 1 MB, a picture (PNG, JPEG, GIF
    /// or WebP, by its name and its first bytes) up to 5 MB as base64. Read from the same commits as the diff, never
    /// from the files on disk; `kind` is `missing` where that side has no such file (a new one, a removed one).
    pub fn task_file(&self, task_id: i64, path: &str, side: &str) -> R<Value> {
        let task = self.counted(self.row("tasks", task_id)?);
        let (dir, head) = self.where_work_is(&task)?;
        let commit = match side {
            "old" => task["base_sha"].as_str().unwrap_or("").to_string(),
            "new" => head,
            _ => return Err(no(400, "`side` is old or new")),
        };
        if commit.is_empty() {
            return Err(no(409, "the task has no work to show yet"));
        }
        Ok(work_file::shown(&dir, &commit, path, side))
    }

    /// The record's last `limit` entries: a task's (`task_id`), or those whose action starts with `actions` (such as
    /// `settings.`, the changes of the settings), or all.
    pub fn record_entries(
        &self,
        task_id: Option<i64>,
        actions: Option<&str>,
        limit: usize,
    ) -> R<Value> {
        self.no_side_as_task(&task_id.unwrap_or(0).to_string())?;
        let (total, entries) = self.record_last(limit, &mut asked(task_id, actions))?;
        Ok(json!({"total": total, "entries": entries}))
    }

    /// Whether the record has an entry of this action about a row of `tasks`, a task's part in another project too, whose
    /// detail says `value` under `key`.
    pub(super) fn is_recorded(&self, id: i64, action: &str, key: &str, value: &str) -> R<bool> {
        let mut of_it = asked(Some(id), Some(action));
        let (total, _) = self.record_last(1, &mut |e| of_it(e) && e["detail"][key] == value)?;
        Ok(total != 0)
    }

    /// The record's last `limit` entries that are an organization's or this computer's own, newest last, as
    /// [`Engine::record_entries`] gives them; `elsewhere` is how many of those asked for are other organizations'.
    pub fn record_entries_in(&self, org: &str, actions: Option<&str>, limit: usize) -> R<Value> {
        let placing = self.placing(org)?;
        let mut asked = asked(None, actions);
        let mut all = 0;
        let (kept, entries) = self.record_last(limit, &mut |e| {
            if !asked(e) {
                return false;
            }
            all += 1;
            placing.of_entry(e, org) != placing::Place::Elsewhere
        })?;
        Ok(json!({"total": kept, "entries": entries, "elsewhere": all - kept}))
    }

    /// The last `limit` entries of the record about a task, for the organization it is in now, as
    /// [`Engine::record_entries_in`] gives an organization's: what it suggested stays with the agent it was for.
    pub(crate) fn task_entries_in(
        &self,
        org: &str,
        task: i64,
        actions: Option<&str>,
        limit: usize,
    ) -> R<Value> {
        let placing = self.placing(org)?;
        let mut answer = self.record_entries(Some(task), actions, usize::MAX)?;
        let all = answer["entries"].as_array().map_or(0, Vec::len);
        let mut kept = 0;
        if let Some(entries) = answer["entries"].as_array_mut() {
            entries.retain(|e| placing.of_entry(e, org) != placing::Place::Elsewhere);
            kept = entries.len();
            entries.drain(..kept.saturating_sub(limit));
        }
        answer["total"] = json!(kept);
        answer["elsewhere"] = json!(all - kept);
        Ok(answer)
    }

    /// The same check as `workroom record verify`: the chain against itself and against the anchor copy. The page
    /// asks often; while neither the record nor the database that holds its anchor copy has changed, the last answer
    /// is given again (`checked_ts` says when the check ran). Otherwise the check goes on from the last one that
    /// found the record intact, when every byte it read and every anchor up to there are still the same: only the
    /// entries added since are worked out (`whole` is false), and the answer is the one a check of everything gives.
    /// `fresh` checks every entry again, whatever. `check` is the record's check as `GET /api/health` lists it.
    pub fn verify(&self, fresh: bool) -> R<Value> {
        let file = crate::paths::record_file(&self.home);
        let db = crate::paths::db_file(&self.home);
        let _lock = ledger::record::read_lock(&file);
        let seen = (
            Seen::of(std::slice::from_ref(&file)),
            Seen::written(&[db.clone(), self.home.join("workroom.db-wal")]),
        );
        let mut cached = lock(&self.verified);
        if let Some((was, answer)) = cached.as_ref().filter(|_| !fresh) {
            if *was == seen {
                return Ok(answer.clone());
            }
        }
        // Handed over row by row: a check that goes on from the last one holds only what was added since.
        let anchors = Store::open_read_only(&db).map_err(|e| no(500, e))?;
        let since = if fresh {
            None
        } else {
            lock(&self.record_checked).clone()
        };
        let checked = ledger::report::verify_since(&file, Some(&anchors), since.as_ref())
            .map_err(|e| no(500, e))?;
        *lock(&self.record_checked) = checked.checked;
        let r = checked.report;
        let mut answer = json!({
            "whole": checked.whole,
            "ok": r.ok,
            "entries": r.entries,
            "anchored": r.anchored,
            "head": r.head,
            "problems": r.problems.iter().map(|p| json!({"line": p.line, "seq": p.seq, "problem": p.problem})).collect::<Vec<_>>(),
            "command": self.verify_command(),
            "checked_ts": now(),
        });
        // The same check, in the same words, as `GET /api/health` gives.
        answer["check"] = health::record_check(Ok(&answer)).json();
        *cached = Some((seen, answer.clone()));
        Ok(answer)
    }

    /// The command that checks this record, as a person can paste it: this program by its path, since `workroom` is
    /// usually not on PATH.
    pub fn verify_command(&self) -> String {
        format!(
            "{} record verify --home {}",
            agent::accounts::shell_word(&self.cfg.program_bin.to_string_lossy()),
            agent::accounts::shell_word(&self.home.to_string_lossy())
        )
    }
}
