//! Area: Turns.
//!
//! What pressing Pause and Start again on a named agent does (docs/agents.md, "Pause an agent"). Which agents are paused,
//! and which turn a pause holds, is in `agent_pause.rs`.
//!
//! - **Pause** writes the hold first, so that nothing starts as the agent from then on, and then stops what runs, all of
//!   it side by side, or lets it end. A turn it stops is kept, as the first of its task in the line of turns
//!   ([`keep_in`]), in the same step that writes the turn's end: a Workroom that ends in between loses none and starts
//!   none twice. It has no outcome, no check follows it, and nobody is asked to look.
//! - **Not kept** is a turn that Workroom asked for itself, which another agent takes where one may (`writer.rs`), an
//!   answer in a team chat, whose agent stands in the chat's own line again (`rooms.rs`), and a side question.
//! - **Start again** takes the hold away and orders the line, in one step: the stopped turns first, as they began, and
//!   then the rest where it was. The line starts them as there is room, each once.

use super::*;
use crate::track;

/// One at a time: two people who press at once do not stop, or start, the same turns twice.
static PRESSING: Mutex<()> = Mutex::new(());

/// How long a turn's program is given to end before the turn is named as one that could not be stopped.
const ENDS_IN: Duration = Duration::from_secs(8);

/// How long the answer waits for what an ended turn wrote to be brought back and its end to be saved, which goes on after it.
const SAVED_IN: Duration = Duration::from_secs(2);

/// What a message that waits is called in the box that starts the agent again: the person's, and another agent's.
const MESSAGE: &str = "a message of yours";
const WAKE: &str = "a message of another agent";

/// A turn that a pause stopped, as it is kept to go on later.
pub(super) struct Kept {
    task_id: i64,
    turn: Value,
    /// Its agent had not begun.
    whole: Option<cut_before::Whole>,
}

/// Keep it in the line, before everything else that waits there. A turn of the task that waits already comes after it.
pub(super) fn keep_in(c: &Connection, kept: &Kept) -> Result<(), String> {
    if let Some(whole) = &kept.whole {
        whole.messages_wait_in(c)?;
    }
    turn_behind::move_behind_in(c, kept.task_id)?;
    turn_behind::put_in_line(c, kept.task_id, &kept.turn.to_string())?;
    turn_behind::to_the_front_in(c, kept.task_id)
}

/// What the agent is told when a turn that its pause stopped goes on. `asked`: the questions it had asked the person that
/// nobody had answered. `written`: what became of what it had written (`written_so_far`).
fn told_again(request: &str, access: Access, written: &str, asked: &[String]) -> String {
    if rest::is_agent_command(request) {
        return request.trim().to_string();
    }
    let kept = match access {
        Access::Reads => "",
        Access::Tries => {
            " What you had tried in your working folder is gone with that copy: the folder is made anew from the item's work."
        }
        Access::Writes => written,
    };
    let asked = if asked.is_empty() {
        String::new()
    } else {
        format!(
            " You had asked the person this, and the question went with the turn before they answered, so ask it again if you still need the answer: \"{}\".",
            asked.join("\" and \"")
        )
    };
    let go_on = if access.tries() {
        "Go on from what you had found, and try again only what you still need."
    } else {
        "Go on from where you were: look at what is already done before you do a step again."
    };
    let first = agent_pause::STARTED_AGAIN;
    format!("{first}{kept}{asked} {go_on} The request was:\n\n{request}")
}

/// What the task says of a turn that a pause stopped. `why` is [`agent_pause::Pause::why`].
pub(super) fn stopped_words(why: &str) -> String {
    format!("{why}, which stopped this turn. It goes on once you start that agent again")
}

/// The same for a side question.
pub(super) fn side_words(why: &str) -> String {
    format!("{why}, which stopped this answer. Ask again after you start that agent again")
}

fn int(row: &Value, key: &str) -> i64 {
    row[key].as_i64().unwrap_or(0)
}

/// An agent of an organization, in one of its lives.
struct Agent {
    org: String,
    id: String,
    life: i64,
    name: String,
    paused: Option<agent_pause::Pause>,
}

/// A turn that runs as an agent.
struct Runs {
    task_id: i64,
    sid: i64,
    turn_id: i64,
}

impl Engine {
    // ------------------------------------------------------------------ the turn that is stopped

    /// The turn `turn_id`, which the pause of its agent ended, as it is kept: whole where its agent had not begun
    /// (`cut_before.rs`). `given`: what it was started with, where its agent was not given it in the conversation it was to go
    /// on in. Else it goes on in its conversation, and is told what became of the turn.
    pub(super) fn kept_turn(
        &self,
        task_id: i64,
        turn_id: i64,
        given: Option<(&str, &composer::Extra)>,
    ) -> R<Kept> {
        let whole = self.whole_of(task_id, turn_id);
        let turn = self.row("turns", turn_id)?;
        let task = self.row("tasks", task_id)?;
        let text = |k: &str| turn[k].as_str().unwrap_or("");
        let request = Some(text("request"))
            .filter(|r| !r.is_empty())
            .unwrap_or(text("prompt"));
        let access = Access::of_row(&turn);
        let (chain, hop) = self.chain_of(turn_id);
        let (prompt, preface, extra) = match (&whole, given) {
            (Some(whole), _) => (
                text("prompt").to_string(),
                whole.extra["preface"].as_str().unwrap_or("").to_string(),
                whole.extra.to_string(),
            ),
            (None, Some((prompt, extra))) => {
                let preface = [extra.messages.as_str(), extra.preface.as_str()]
                    .into_iter()
                    .filter(|p| !p.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n\n");
                (
                    prompt.to_string(),
                    preface,
                    self.attached_again(task_id, extra)
                        .stored_whole()
                        .to_string(),
                )
            }
            (None, None) => {
                let ask = self.ask_and_heard(task_id, turn_id).stored_ask();
                let written =
                    not_kept::written_so_far(self.not_brought_back(task_id).is_some(), false);
                (
                    told_again(request, access, written, &self.questions_left(turn_id)),
                    String::new(),
                    if ask.is_empty() { "{}".into() } else { ask },
                )
            }
        };
        let turn = json!({"session_id": turn["session_id"], "pos": 0, "since": now(), "how": "turn",
            "account": self.agent_id(task_id), "read_only": access.keeps_nothing(), "tries": access.tries(), "now": 0,
            "still_told": 0, "queued": 0, "prompt": prompt, "preface": preface, "request": request,
            "by": if text("by").is_empty() { "workroom" } else { text("by") }, "principal": text("principal"),
            "extra": extra, "again": agent_pause::PAUSE, "chain": chain, "hop": hop, people::FIELD: people::of(&turn),
            "stopped": turn_id, "step": Self::step_of_turn(&task), "anew": 0});
        Ok(Kept {
            task_id,
            turn,
            whole,
        })
    }

    /// The questions of a turn that has ended which nobody answered.
    fn questions_left(&self, turn_id: i64) -> Vec<String> {
        let rows = self.db(|c| {
            db::rows(
                c,
                "SELECT input FROM permissions WHERE turn_id = ?1 AND tool = ?2 AND state IN ('pending', 'cancelled') ORDER BY id",
                params![turn_id, rules::QUESTION_TOOL],
            )
        });
        rows.unwrap_or_default()
            .iter()
            .flat_map(recover::questions_in)
            .collect()
    }

    // ------------------------------------------------------------------ what the person presses

    /// The agent the person means: the one the id names now, or the paused one of that id where `life` says so or no
    /// other is there.
    fn agent_meant(&self, org: &str, id: &str, life: Option<i64>) -> R<Agent> {
        let paused: Vec<agent_pause::Pause> = self
            .agents_paused()
            .into_iter()
            .filter(|p| p.org == org && p.agent == id)
            .collect();
        let file = agents_page::named_agent(org, id).ok();
        let now = file.as_ref().and_then(|a| {
            self.agent_file_now(org, a);
            self.life_seen(org, id, false)
        });
        let life = life
            .or(now)
            .or(paused.last().map(|p| p.life))
            .ok_or_else(|| not_found("named agent", id))?;
        let paused = paused.into_iter().find(|p| p.life == life);
        let name = match (&file, &paused) {
            (Some(a), _) if now == Some(life) => a.name.clone(),
            (_, Some(p)) => p.name.clone(),
            _ => return Err(not_found("named agent", id)),
        };
        Ok(Agent {
            org: org.into(),
            id: id.into(),
            life,
            name,
            paused,
        })
    }

    /// The turns that run as an agent now, in the order they began. Each says whose it is from the step that wrote it.
    fn runs_as_agent(&self, a: &Agent) -> Vec<Runs> {
        let rows = self.db(|c| {
            db::rows(
                c,
                "SELECT s.task_id, s.id AS sid, t.id AS turn FROM turns t JOIN sessions s ON s.id = t.session_id \
                 JOIN meter m ON m.turn_id = t.id WHERE t.state = 'running' AND m.org = ?1 AND m.agent = ?2 \
                 AND m.agent_life IN (?3, ?4) ORDER BY t.id",
                params![a.org, a.id, a.life, track::LIFE_UNKNOWN],
            )
        });
        rows.unwrap_or_default()
            .iter()
            .map(|r| Runs {
                task_id: int(r, "task_id"),
                sid: int(r, "sid"),
                turn_id: int(r, "turn"),
            })
            .filter(|r| !self.bringing_back(r.task_id))
            .collect()
    }

    /// The tasks whose turn is starting as the agent: its files are copied, and it is not written yet. A pause keeps it
    /// from being written.
    fn starts_as_agent(&self, a: &Agent) -> Vec<i64> {
        let mut tasks: Vec<i64> = self.starting.under_way().iter().map(|s| s.0).collect();
        tasks.retain(|&id| {
            self.row("tasks", id).is_ok_and(|t| {
                t["named_agent"] == a.id.as_str()
                    && crate::budgets::org_of(&self.counted_on(&t)) == a.org
            })
        });
        tasks
    }

    /// `GET /api/orgs/ORG/agents/ID/pause`: what a pause of the agent would stop, or what it holds.
    pub fn agent_pause_view(&self, org: &str, id: &str, life: Option<i64>) -> R<Value> {
        let a = self.agent_meant(org, id, life)?;
        Ok(self.pause_shown(&a))
    }

    /// An agent that is paused or runs, for the page.
    fn pause_shown(&self, a: &Agent) -> Value {
        let mut tasks: Vec<i64> = self.runs_as_agent(a).iter().map(|r| r.task_id).collect();
        // A start whose turn is written is one of those, and one that waits already is in the line and does not go on.
        let mut starts = self.starts_as_agent(a);
        starts.retain(|t| !tasks.contains(t) && (a.paused.is_none() || !self.in_line(*t)));
        tasks.extend(starts);
        let turns = tasks.len();
        tasks.sort_unstable();
        tasks.dedup();
        let mut view = json!({"org": a.org, "id": a.id, "life": a.life, "name": a.name, "paused": a.paused.is_some(),
            "turns": turns, "tasks": tasks.len()});
        if let Some(pause) = &a.paused {
            let (stopped, waiting) = self.held_by(pause);
            view["since"] = json!(pause.since);
            view["why"] = json!(pause.why());
            view["stopped"] = json!(stopped);
            view["waiting"] = json!(waiting);
        }
        view
    }

    /// `GET /api/orgs/ORG/agents`: the agents, each with its pause (`pause`, null for none), and the pauses of those that
    /// are there no more (`paused_gone`), which the person can start again still.
    pub fn named_agents_shown(&self, org: &str) -> R<Value> {
        let mut view = self.named_agents(org)?;
        let listed = view["agents"].as_array().into_iter().flatten();
        let listed: HashSet<&str> = listed.filter_map(|a| a["id"].as_str()).collect();
        let (mut here, gone) = self.pauses_shown(org, &listed);
        for a in view["agents"].as_array_mut().into_iter().flatten() {
            let id = a["id"].as_str().unwrap_or("").to_string();
            a["pause"] = here.remove(&id).unwrap_or(Value::Null);
        }
        view["paused_gone"] = json!(gone);
        Ok(view)
    }

    /// The pauses for the Agents page: of the agents it lists, by id, also where the file cannot be read, and of those that
    /// are there no more.
    fn pauses_shown(
        &self,
        org: &str,
        listed: &HashSet<&str>,
    ) -> (HashMap<String, Value>, Vec<Value>) {
        let (mut here, mut gone) = (HashMap::new(), Vec::new());
        for p in self.agents_paused().into_iter().filter(|p| p.org == org) {
            let now = self.paused_by_file(org, &p.agent);
            let there = listed.contains(p.agent.as_str()) && now.as_ref() == Some(&p);
            let shown = self.pause_shown(&Agent {
                org: p.org.clone(),
                id: p.agent.clone(),
                life: p.life,
                name: p.name.clone(),
                paused: Some(p.clone()),
            });
            if there {
                here.insert(p.agent, shown);
            } else {
                gone.push(shown);
            }
        }
        (here, gone)
    }

    /// What a pause holds, each with its task: the turns it stopped, in the order they go on, and what waits: the turns of
    /// the line in its order, then what has no place there, oldest first.
    fn held_by(&self, pause: &agent_pause::Pause) -> (Vec<Value>, Vec<Value>) {
        let line = |sql: &str| self.db(|c| db::rows(c, sql, [])).unwrap_or_default();
        let mut turns = self.line_rows();
        let (in_line, mut of_line) = (turns.len(), 0);
        for r in line("SELECT task_id, turn FROM turn_behind ORDER BY id") {
            if let Ok(turn) = serde_json::from_str(r["turn"].as_str().unwrap_or("")) {
                turns.push((int(&r, "task_id"), turn));
            }
        }
        // A turn that a limit cut waits for its reset beside the line.
        for r in line("SELECT * FROM resume_after_limit ORDER BY since") {
            let mut turn = r.clone();
            turn["how"] = json!("turn");
            turn["again"] = json!("limit");
            turns.push((int(&r, "task_id"), turn));
        }
        let (mut stopped, mut waiting) = (Vec::new(), Vec::new());
        for (n, (task_id, turn)) in turns.into_iter().enumerate() {
            let Ok(task) = self.row("tasks", task_id) else {
                continue;
            };
            let anew = turn["how"] != "turn" || turn_behind::anew_in(&turn);
            let holds = self.paused_next(&task, &composer::Extra::stored_in(&turn), anew);
            if holds.as_ref() != Some(pause) {
                continue;
            }
            let what = match turn["how"].as_str() {
                Some("message") => MESSAGE,
                Some("wake") => WAKE,
                _ if turn["again"] == agent_pause::PAUSE => "a turn that was stopped",
                _ if turn_behind::is_ask(&turn) => "something Workroom asks",
                _ if turn_behind::goes_on(&turn) => "a turn that was cut",
                _ if turn["by"]
                    .as_str()
                    .is_some_and(|by| by.starts_with("workflow")) =>
                {
                    "a step of its workflow"
                }
                _ => "a turn",
            };
            let shown = json!({"task": task_id, "title": task["title"], "what": what, "since": turn["since"]});
            if int(&turn, "stopped") != 0 {
                stopped.push((int(&turn, "stopped"), shown));
            } else {
                waiting.push(shown);
                of_line += usize::from(n < in_line);
            }
        }
        // The messages that come after a turn of such a task, which the line has no row of.
        let mut tasks: Vec<i64> = stopped
            .iter()
            .map(|(_, s)| s)
            .chain(&waiting)
            .map(|s| int(s, "task"))
            .collect();
        tasks.sort_unstable();
        tasks.dedup();
        for task in tasks {
            let queued = self.db(|c| {
                db::one(
                    c,
                    "SELECT created_ts FROM queued WHERE task_id = ?1 AND held = 0 ORDER BY id LIMIT 1",
                    params![task],
                )
            });
            for (what, first) in [
                (MESSAGE, queued.ok().flatten()),
                (WAKE, self.waiting_for(task).into_iter().next()),
            ] {
                let Some(since) = first.and_then(|r| r["created_ts"].as_i64()) else {
                    continue;
                };
                let of_task = |s: &&Value| int(s, "task") == task;
                if !waiting.iter().filter(of_task).any(|s| s["what"] == what) {
                    let title = self
                        .row("tasks", task)
                        .map_or(Value::Null, |t| t["title"].clone());
                    waiting
                        .push(json!({"task": task, "title": title, "what": what, "since": since}));
                }
            }
        }
        waiting.extend(self.rooms_held_by(pause));
        waiting[of_line..].sort_by_key(|w| int(w, "since"));
        stopped.sort_by_key(|(turn, _)| *turn);
        (stopped.into_iter().map(|(_, s)| s).collect(), waiting)
    }

    /// `POST /api/orgs/ORG/agents/ID/pause` with `{"how": "stop"}` or `{"how": "finish"}`: nothing starts as the agent until
    /// the person starts it again. Pressed again on a paused one, `stop` ends the turns that were let finish.
    pub fn pause_agent(self: &Arc<Self>, org: &str, id: &str, body: &Value) -> R<Value> {
        let stop = match body["how"].as_str() {
            None | Some("stop") => true,
            Some("finish") => false,
            Some(_) => return Err(no(400, "how is stop or finish")),
        };
        let _one = lock(&PRESSING);
        let a = {
            // The agent is not removed between the look at it and the hold.
            let _file = lock(&agents_page::SAVING_ORG_FILES);
            let mut a = self.agent_meant(org, id, body["life"].as_i64())?;
            if a.paused.is_some() && !stop {
                return Ok(self.pause_shown(&a));
            }
            if a.paused.is_none() {
                let pause = agent_pause::Pause {
                    org: a.org.clone(),
                    agent: a.id.clone(),
                    life: a.life,
                    name: a.name.clone(),
                    since: now(),
                };
                self.db(|c| {
                    db::exec(
                        c,
                        "INSERT INTO agent_pauses (org, agent, life, name, since, person_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                        params![pause.org, pause.agent, pause.life, pause.name, pause.since, people::at_hand()],
                    )
                })?;
                a.paused = Some(pause);
            }
            a
        };
        let Some(pause) = a.paused.clone() else {
            return Err(no(500, "the pause was not kept"));
        };
        crate::test_hooks::wait(test_hook!("WORKROOM_TEST_PAUSED_HOLD"));
        // From here on none begins: what runs now is all there is.
        let runs = self.runs_as_agent(&a);
        let running = runs.len();
        let (stopped, not_stopped) = if stop {
            self.stop_for_pause(runs, &pause)
        } else {
            (Vec::new(), Vec::new())
        };
        self.end_ready_programs(&pause);
        self.rooms_let_go_of(&pause);
        self.happened(
            "person",
            "agent.pause",
            "agents",
            json!({"org": a.org, "id": a.id, "name": a.name, "how": if stop { "stop" } else { "finish" }, "running": running,
                "stopped": stopped, "not_stopped": not_stopped}),
        );
        self.pause_changed(org);
        let mut view = self.pause_shown(&a);
        view["ended"] = json!(stopped);
        view["not_stopped"] = json!(not_stopped
            .iter()
            .map(|t| json!({"task": t, "title": self.row("tasks", *t).map_or(Value::Null, |r| r["title"].clone())}))
            .collect::<Vec<_>>());
        Ok(view)
    }

    /// End these turns, all of them side by side. Gives the tasks of those that ended, and of those whose program still
    /// runs. One that ends for another reason already (the person stopped it) is neither.
    fn stop_for_pause(
        self: &Arc<Self>,
        runs: Vec<Runs>,
        pause: &agent_pause::Pause,
    ) -> (Vec<i64>, Vec<i64>) {
        let why = pause.why();
        let mut ending = Vec::new();
        let mut not_stopped = Vec::new();
        for r in runs {
            let live = lock(&self.live).get(&r.sid).cloned();
            match live {
                Some(live) => {
                    if self.end_by_workroom(&live, r.turn_id, &why, agent_pause::PAUSE) {
                        self.stop_turns_runs(r.task_id);
                        ending.push((r, live));
                    }
                }
                // Over in this very moment, or a turn nothing is known of here.
                None if self.turn(r.turn_id).is_ok_and(|t| t.state == "running") => {
                    not_stopped.push(r.task_id);
                }
                None => {}
            }
        }
        // Whether the program is gone. What it wrote is brought back after that, however long it takes.
        let still = |r: &Runs, live: &Live| {
            if test_hook!("WORKROOM_TEST_NOT_STOPPED").is_some_and(|t| t.parse() == Ok(r.task_id)) {
                return true;
            }
            let child = lock(&live.turn).as_ref().map(|h| h.child.clone());
            child.is_some_and(|c| {
                c.try_lock()
                    .map_or(true, |mut c| matches!(c.try_wait(), Ok(None)))
            })
        };
        let until = std::time::Instant::now() + ENDS_IN;
        while ending.iter().any(|(r, live)| still(r, live)) && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        // Their end is mostly saved a moment later: the answer then says no more that they run.
        let runs = |r: &Runs| self.turn(r.turn_id).is_ok_and(|t| t.state == "running");
        let until = std::time::Instant::now() + SAVED_IN;
        while ending.iter().any(|(r, live)| !still(r, live) && runs(r))
            && std::time::Instant::now() < until
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        let mut stopped = Vec::new();
        for (r, live) in ending {
            if still(&r, &live) {
                not_stopped.push(r.task_id);
            } else {
                stopped.push(r.task_id);
            }
        }
        (stopped, not_stopped)
    }

    /// The programs kept ready between turns for tasks whose agent is paused end (`warm.rs`).
    fn end_ready_programs(&self, pause: &agent_pause::Pause) {
        let ready: Vec<Arc<Live>> = lock(&self.live).values().cloned().collect();
        for live in ready {
            let its = lock(&live.warm).is_some()
                && self
                    .row("tasks", live.task_id)
                    .is_ok_and(|t| self.paused_on(&t, false).as_ref() == Some(pause));
            if its {
                self.warm_end(&live);
            }
        }
    }

    /// A team chat whose answer waited to start (its model server was off, say) goes on without the agent that is paused.
    fn rooms_let_go_of(self: &Arc<Self>, pause: &agent_pause::Pause) {
        let waiting = self.db(|c| {
            db::rows(
                c,
                "SELECT l.task_id FROM turn_line l JOIN rooms r ON r.current = l.task_id",
                [],
            )
        });
        for r in waiting.unwrap_or_default() {
            let task_id = int(&r, "task_id");
            let its = self
                .row("tasks", task_id)
                .is_ok_and(|t| self.paused_on(&t, false).as_ref() == Some(pause));
            if its && self.leave_line(task_id) {
                self.room_answer_paused(task_id, i64::MAX);
            }
        }
    }

    /// `POST /api/orgs/ORG/agents/ID/resume` with `{"how": "all"}`: the agent starts again, with everything it was stopped in
    /// and all that waited for it.
    pub fn resume_agent(self: &Arc<Self>, org: &str, id: &str, body: &Value) -> R<Value> {
        if !matches!(body["how"].as_str(), None | Some("all")) {
            return Err(no(400, "how is all"));
        }
        let _one = lock(&PRESSING);
        let a = self.agent_meant(org, id, body["life"].as_i64())?;
        let Some(pause) = a.paused.clone() else {
            return Err(no(409, format!("{} is not paused", a.name)));
        };
        let (stopped, waiting) = self.held_by(&pause);
        let tasks = |of: &[Value]| of.iter().map(|s| int(s, "task")).collect::<Vec<_>>();
        let (went_on, waited) = (tasks(&stopped), tasks(&waiting));
        // A cut turn that waits for its account's reset waits in the line from here on, which holds it as long: so it takes
        // its agent as the file is now, like the rest. Each goes to the front, so the oldest goes there first.
        let mut joins = waiting.clone();
        joins.sort_by_key(|w| int(w, "since"));
        for task in tasks(&joins) {
            self.cut_into_line(task)?;
        }
        // A turn that never began takes its agent as the file is now, its account included.
        let accounts: Vec<(i64, String)> = waited
            .iter()
            .filter_map(|&task_id| {
                let row = self.db(|c| {
                    db::one(
                        c,
                        "SELECT * FROM turn_line WHERE task_id = ?1 AND stopped = 0",
                        params![task_id],
                    )
                });
                let extra = composer::Extra::stored_in(&row.ok()??);
                self.runs_next(task_id, &extra, true)
                    .map(|(account, _)| (task_id, account))
            })
            .collect();
        self.db(|c| {
            let tx = db::write_tx(c)?;
            db::exec(
                &tx,
                "DELETE FROM agent_pauses WHERE org = ?1 AND agent = ?2 AND life = ?3",
                params![pause.org, pause.agent, pause.life],
            )?;
            for task in went_on.iter().chain(&waited) {
                db::exec(
                    &tx,
                    "UPDATE turn_line SET anew = 1 WHERE task_id = ?1",
                    params![task],
                )?;
                line_again::clear_in(&tx, *task)?;
            }
            for (task, account) in &accounts {
                db::exec(
                    &tx,
                    "UPDATE turn_line SET account = ?1 WHERE task_id = ?2",
                    params![account, task],
                )?;
            }
            // The last one first, so that the one stopped first is in front of all.
            for task in went_on.iter().rev() {
                turn_behind::to_the_front_in(&tx, *task)?;
            }
            tx.commit().map_err(|e| format!("database: {e}"))
        })?;
        // The line knows of it, and nothing of it has begun: a test ends Workroom here.
        crate::test_hooks::wait(test_hook!("WORKROOM_TEST_AGENT_AGAIN_HOLD"));
        self.happened(
            "person",
            "agent.resume",
            "agents",
            json!({"org": a.org, "id": a.id, "name": a.name, "how": "all", "went_on": went_on, "waited": waited,
                "paused_since": pause.since}),
        );
        self.pause_changed(org);
        self.line_soon();
        self.rooms_in_line();
        Ok(self.pause_shown(&Agent { paused: None, ..a }))
    }

    /// The pages read again who is paused, and what waits for it.
    fn pause_changed(&self, org: &str) {
        self.line_changed();
        self.emit(0, 0, "state", json!({"org": org}));
    }

    // ------------------------------------------------------------------ the agent as it is after the pause

    /// Before a turn that a pause held starts: the task takes its agent as the file is now. A task keeps a copy of its
    /// agent from when it was made (docs/agents.md), and the file may have been changed while the agent was paused, which
    /// can be why it was. What a person picked for the task stays: its model, thinking level, mode and account. A turn that
    /// was stopped (`goes_on`) goes on in its conversation, so it stays on the account that has it. Said on the task, once.
    /// Gives the account, where it is another one from here on.
    pub(super) fn agent_anew(&self, task_id: i64, goes_on: bool) -> Option<String> {
        let row = self.row("tasks", task_id).ok()?;
        let dir = self.dir_of_row(&row).ok()?;
        let org = self.org_of_task(task_id);
        let of = |kind: &str| self.agent_of_kind(&dir, kind).map(|a| a.id);
        let on = row["kind"].as_str().unwrap_or("");
        let stays = |name: &str, on: &str| {
            format!(
                "{name} runs on another account now. This turn goes on on {}, which has its conversation, with {name}'s instructions as they are now.",
                self.account_name(on)
            )
        };
        let step = self.step_now(&row)["agent"]
            .as_str()
            .unwrap_or("")
            .to_string();
        if Self::on_own_workflow(&row) && !step.is_empty() {
            // The start reads its file anyway.
            let a = agents_page::named_agent(&org, &step).ok()?;
            let on = of(on)?;
            if goes_on
                && row["named_agent"] == step.as_str()
                && of(a.runs_as()).is_some_and(|now| now != on)
                && !self.stays_on(&row, &step)
            {
                self.keep_on_account(&row);
                self.tell(task_id, 0, &stays(&a.name, &on));
            }
            return None;
        }
        let kept = who_runs::own_in(&row);
        let had = kept.clone().unwrap_or_else(|| who_runs::who_in(&row));
        let get = |k: &str| had.get(k).map_or("", String::as_str);
        let id = get("named_agent").to_string();
        if id.is_empty() {
            return None;
        }
        let version = self
            .db(|c| track::version_of(c, &org, &id, &json!(had)))
            .ok()??;
        let a = agents_page::named_agent(&org, &id).ok()?;
        a.check_here(&self.agents()).ok()?;
        let file = self.agent_file_now(&org, &a);
        // Another agent has the id now, or nothing of this one changed.
        if self.life_seen(&org, &id, false) != Some(version.life) || file == get("agent_file") {
            return None;
        }
        let was: Value = serde_json::from_str(&version.said).unwrap_or_default();
        let mut now_is = had.clone();
        for (key, value) in [
            ("agent_file", file),
            ("agent_name", a.name.clone()),
            ("agent_notes", a.instructions.clone()),
            ("agent_learned", a.learned.clone()),
            ("agent_skills", crate::agent_files::skills::told(&a.skills)),
            ("agent_tools", a.tools.join(",")),
            ("agent_messages", a.messages.clone()),
        ] {
            now_is.insert(key, value);
        }
        for (key, value) in [
            ("model", &a.model),
            ("effort", &a.effort),
            ("mode", &a.mode),
        ] {
            if was[key] == get(key) {
                now_is.insert(key, value.clone());
            }
        }
        let was_on = match was["account"].as_str().unwrap_or("") {
            "" => was["kind"].as_str().unwrap_or(""),
            account => account,
        };
        // The account goes with the file too, but where a person gave the task another one.
        let (had_on, to) = (of(get("kind")), self.agent_of_kind(&dir, a.runs_as()));
        let moves = to
            .as_ref()
            .filter(|to| Some(&to.id) != had_on.as_ref() && of(was_on) == had_on);
        let mut said = format!(
            "{} was changed while it was paused: this task goes on with it as it is now.",
            a.name
        );
        let mut moved = None;
        if let Some(to) = moves {
            if goes_on {
                said = format!("{said} {}", stays(&a.name, had_on.as_deref().unwrap_or("")));
                // Its model may be of the new account's program, which the old one does not know.
                if had_on
                    .as_deref()
                    .and_then(|on| self.agent_of_kind(&dir, on))
                    .map(|on| who_runs::program_of(&on))
                    != Some(who_runs::program_of(to))
                {
                    for key in ["model", "effort"] {
                        now_is.insert(key, get(key).to_string());
                    }
                }
            } else {
                let kind = if to.id == self.agent_for(&dir).id {
                    String::new()
                } else {
                    a.runs_as().to_string()
                };
                now_is.insert("kind", kind);
                now_is.insert("runs_program", who_runs::program_of(to));
                said = format!(
                    "{said} It runs on {} from here on, in a conversation of its own.",
                    self.account_name(&to.id)
                );
                moved = Some(to.id.clone());
            }
        }
        let written = if kept.is_some() {
            self.put_own_agent(&row, &now_is)
        } else {
            self.put_agent(&row, &now_is, moved.as_deref())
                .and_then(|_| {
                    if moved.is_some() {
                        let sid = int(&self.author_session(task_id)?, "id");
                        self.fresh_conversation(task_id, sid)
                            .map_err(|e| no(500, e))?;
                    }
                    Ok(())
                })
        };
        if let Err(e) = written {
            eprintln!(
                "workroom: task {task_id} goes on with its agent as it was: {}",
                e.text
            );
            return None;
        }
        self.tell(task_id, 0, &said);
        moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_that_goes_on_after_a_pause_is_told_so_and_a_command_stays_a_command() {
        let kept = not_kept::written_so_far(false, false);
        let asked = ["Which form?".to_string()];
        let told = told_again("mend the form", Access::Writes, kept, &asked);
        assert!(told.starts_with("The person paused you"), "{told}");
        assert!(told.contains("ask it again if you still need the answer: \"Which form?\""));
        assert!(told.contains("What you had written so far was kept."));
        assert!(told.ends_with("The request was:\n\nmend the form"));
        let lost = not_kept::written_so_far(true, true);
        let told = told_again("mend the form", Access::Writes, lost, &[]);
        assert!(told.contains("could not bring back all") && !told.contains("was kept"));
        let tried = told_again("try it", Access::Tries, kept, &[]);
        assert!(tried.contains("is gone with that copy") && !tried.contains("was kept"));
        assert_eq!(
            told_again("/compact ", Access::Writes, kept, &[]),
            "/compact"
        );
    }

    /// What a pause holds is listed in the order of the line, and pressed, the stopped turns stand in front, in a line that
    /// begins at 57 too. Turns that wait for a reset join the line as they always did: the oldest first, each to the front.
    #[test]
    fn start_again_lists_the_order_of_the_line_and_puts_the_stopped_turns_in_front() {
        use whose_move::tests::{at_rest, project, sql};
        let dir = testdir::TestDir::new("wr", "pause-line-order");
        let e = crate::engine::tests::engine_in(&dir, "[machine]\nturns = \"1\"\n");
        let p = project(&e);
        let [new, mend, stop_a, stop_b, old, late] =
            [(); 6].map(|()| at_rest(&e, p, "named_agent = 'nia'"));
        sql(
            &e,
            "DELETE FROM turns WHERE session_id IN (SELECT id FROM sessions WHERE task_id = ?1)",
            new,
        );
        for (t, pos, stopped) in [
            (new, 57, 0),
            (mend, 58, 0),
            (stop_a, 59, 7),
            (stop_b, 60, 8),
        ] {
            let row = format!(
                "INSERT INTO turn_line (task_id, session_id, pos, since, how, account, read_only, prompt, preface, request, by, \
                   principal, extra, again, chain, hop, stopped) \
                 SELECT task_id, id, {pos}, {pos}, 'turn', 'claude', 0, 'p', '', '', 'person', '', '{{}}', '', 0, 0, {stopped} \
                 FROM sessions WHERE task_id = ?1"
            );
            sql(&e, &row, t);
        }
        for (t, since) in [(late, 9), (old, 5)] {
            let row = format!(
                "INSERT INTO resume_after_limit (session_id, task_id, at, since, prompt, why, cut_turn) \
                 SELECT id, task_id, 1, {since}, 'go on', 'limit', 3 FROM sessions WHERE task_id = ?1"
            );
            sql(&e, &row, t);
        }
        sql(
            &e,
            "INSERT INTO agent_pauses (org, agent, life, name, since, person_id) VALUES ('default', 'nia', 0, 'Nia', ?1, '')",
            1,
        );
        let tasks = |of: &[Value]| of.iter().map(|w| int(w, "task")).collect::<Vec<_>>();
        let (stopped, waiting) = e.held_by(&e.agents_paused()[0]);
        assert_eq!(tasks(&stopped), [stop_a, stop_b]);
        assert_eq!(tasks(&waiting), [mend, new, old, late]);
        e.resume_agent("default", "nia", &json!({"how": "all", "life": 0}))
            .unwrap();
        let line: Vec<i64> = e.line_rows().into_iter().map(|(t, _)| t).collect();
        assert_eq!(line, [stop_a, stop_b, late, old, mend, new]);
        let pos = |t: i64| {
            let rows = e.line_rows();
            rows.iter()
                .find(|(of, _)| *of == t)
                .map(|(_, r)| int(r, "pos"))
        };
        assert!(pos(stop_a) < pos(stop_b) && pos(old) <= Some(0) && pos(new) == Some(57));
    }

    #[test]
    fn what_the_task_says_of_a_stopped_turn_names_the_agent_and_no_failure() {
        let why = "You paused Careful reviewer at 14:02";
        for said in [stopped_words(why), side_words(why)] {
            // The page cuts a turn's line at the first one.
            assert!(said.starts_with(why) && !said.contains(';') && !said.contains("fail"));
        }
    }
}
