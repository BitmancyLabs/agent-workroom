//! What a task runs as, and what must go with a change of it: the one place that writes it.
//!
//! A task runs as an account, which is a login of an agent program. Its model and thinking level are names that
//! program gave, the list of them (`agent_report`) is what that program said it offers, and its conversation is kept by
//! the account it was had with. So a task that comes to run as something else loses, in the same step:
//!
//! - its conversation, whenever the account is another one;
//! - its model, thinking level and list too, when the program is another one. Between two accounts of one program it
//!   keeps them.
//!
//! Whoever moves a task says who it runs as from now on, and this file decides the rest: a person's move
//! (`runs_as.rs`), an account taken away (`account_users.rs`), an account that rests (`rest.rs`), a step of a workflow
//! and the way back from it (`actions/agents.rs`). A change of the settings moves tasks with nobody naming them (an
//! account becomes another program, a project's own agent is another one, on the page, with `workroom config` or in a
//! text editor): `runs_program` holds the program a task's choices were made for, and [`Engine::settle_programs`]
//! compares it with what the settings say now.
//!
//! No other file writes these columns; the test at the end reads the source for one that does.

use super::*;

/// What of an item's row says which agent runs it and how: what a step of its workflow puts on it, and what
/// `own_agent` keeps of the agent the item was made to run as.
pub(super) const WHO: [&str; 13] = [
    "kind",
    "named_agent",
    "agent_file",
    "agent_name",
    "agent_notes",
    "agent_learned",
    "agent_skills",
    "agent_tools",
    "agent_messages",
    "model",
    "effort",
    "mode",
    "runs_program",
];

/// The values of [`WHO`], of a row or of its `own_agent`.
pub(super) type Who = BTreeMap<&'static str, String>;

/// Who a task runs as from now on.
pub(super) struct RunsAs {
    /// The word its row holds: a kind's, an account's id, or empty for the project's own agent.
    pub(super) kind: String,
    /// The program, as [`program_of`] says it.
    pub(super) program: String,
    /// The account's id, as the task's conversations name it.
    pub(super) account: String,
}

impl RunsAs {
    pub(super) fn of(kind: &str, agent: &AgentEntry) -> RunsAs {
        RunsAs {
            kind: kind.to_string(),
            program: program_of(agent),
            account: agent.id.clone(),
        }
    }
}

/// Which program an agent is, as `runs_program` holds it: its kind's word. Two ACP agents of the settings' own
/// (`acp`) are one program only when they start the same file.
pub(super) fn program_of(agent: &AgentEntry) -> String {
    program_word(agent.kind.word(), &agent.program_named.to_string_lossy())
}

pub(super) fn program_word(kind: &str, program: &str) -> String {
    if kind == AgentKind::Acp.word() {
        format!("{kind}:{program}")
    } else {
        kind.to_string()
    }
}

/// A program of `runs_program`, for a person.
fn program_name(word: &str) -> String {
    match word.split_once(':') {
        Some((_, program)) if !program.is_empty() => format!("the program {program}"),
        _ => AgentKind::parse(Some(word)).map_or_else(|_| word.to_string(), |k| k.name().into()),
    }
}

fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or("").to_string()
}

pub(super) fn who_in(v: &Value) -> Who {
    WHO.iter().map(|k| (*k, text(v, k))).collect()
}

/// The agent a task was made to run as, where a step of its workflow has named another since.
pub(super) fn own_in(row: &Value) -> Option<Who> {
    serde_json::from_str::<Value>(row["own_agent"].as_str()?)
        .ok()
        .filter(Value::is_object)
        .map(|own| who_in(&own))
}

/// What is kept of that agent, with all that is kept beside it ([`STEPS_MODE`]).
fn own_kept(row: &Value) -> Option<serde_json::Map<String, Value>> {
    match serde_json::from_str(row["own_agent"].as_str()?).ok()? {
        Value::Object(own) => Some(own),
        _ => None,
    }
}

/// Beside the agent the task was made to run as: the mode the task was made with, once the person chose another one. A
/// step's agent whose page names no mode works in the task's, and not more freely than this one (`mode_for_a_step`).
const STEPS_MODE: &str = "steps_mode";

/// The mode of the two that lets an agent do less by itself.
fn asks_more<'a>(a: &'a str, b: &'a str) -> &'a str {
    let free = |mode: &str| match mode {
        "plan" => 0,
        "accept-edits" => 2,
        _ => 1,
    };
    if free(a) < free(b) {
        a
    } else {
        b
    }
}

/// Whether what a person chose goes on the task's row at once, and not only with what is kept of its own agent.
fn goes_on_the_row(row: &Value, key: &str, value: &str) -> bool {
    match key {
        _ if own_kept(row).is_none() => true,
        "mode" => asks_more(&text(row, key), value) == value,
        _ => !another_is_on(row),
    }
}

/// What the person would change with this choice: None when all of it is so already, else what it was.
pub(super) fn before_choice(row: &Value, key: &str, value: &str) -> Option<String> {
    let on = text(row, key);
    let was = match own_in(row) {
        Some(mut own) if key == "mode" || another_is_on(row) => own.remove(key).unwrap_or_default(),
        _ => on.clone(),
    };
    (was != value || goes_on_the_row(row, key, value) && on != value).then_some(was)
}

/// The mode of a step's agent whose own page names none: the one the task was made with, or the one a person chose since,
/// whichever lets it do less.
pub(super) fn mode_for_a_step(row: &Value) -> String {
    let Some(own) = own_kept(row) else {
        return text(row, "mode");
    };
    let said = |k: &str| own.get(k).and_then(Value::as_str);
    let now = said("mode").unwrap_or("");
    asks_more(said(STEPS_MODE).unwrap_or(now), now).to_string()
}

/// Whether a step's agent is on the task, and not the one it was made to run as.
pub(super) fn another_is_on(row: &Value) -> bool {
    own_in(row).is_some_and(|own| own.get("named_agent") != Some(&text(row, "named_agent")))
}

/// Put `to` in place of what `who` ran, which was the program `ran` (None: no longer known, so what was chosen for it
/// may be anything). Whether it is another program.
pub(super) fn put_on(who: &mut Who, to: &RunsAs, ran: Option<&str>) -> bool {
    let other = ran != Some(to.program.as_str());
    who.insert("kind", to.kind.clone());
    who.insert("runs_program", to.program.clone());
    if other {
        who.insert("model", String::new());
        who.insert("effort", String::new());
    }
    other
}

/// The values of `who` that `row` does not hold already.
fn changed(row: &Value, who: &Who) -> Vec<(&'static str, String)> {
    who.iter()
        .filter(|(k, v)| row[**k].as_str() != Some(v.as_str()))
        .map(|(k, v)| (*k, v.clone()))
        .collect()
}

/// Forget which version of its agent's file a task runs with, where an earlier Workroom, which knows nothing of versions,
/// took one of the turns after `after`, up to `to`: a step may have put another agent, or a newer file, on the task then.
pub(super) fn forget_file_version(c: &Connection, after: i64, to: i64) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE tasks SET agent_file = '' WHERE agent_file != '' AND id IN \
         (SELECT task_id FROM meter WHERE agent IS NULL AND turn_id > ?1 AND turn_id <= ?2)",
        params![after, to],
    )
    .map(|_| ())
}

/// Give the task `other`, made a moment after `first` and not started yet, all that `first` was made with: who runs it, and
/// the notes of its organization, workspace and goal (`trials.rs`).
pub(super) fn made_as(c: &Connection, first: i64, other: i64) -> Result<(), String> {
    let all = WHO.join(", ")
        + ", org_name, org_notes, workspace_name, workspace_notes, goal_name, goal_notes";
    db::exec(
        c,
        &format!(
            "UPDATE tasks SET ({all}) = (SELECT {all} FROM tasks WHERE id = ?1) WHERE id = ?2"
        ),
        params![first, other],
    )
    .map(|_| ())
}

/// What an attempt of a trial (`trials.rs`) is told of its agent's notes and skills, in place of what the agent has.
pub(super) fn tell_for_trial(
    c: &Connection,
    task_id: i64,
    notes: &str,
    skills: &str,
) -> Result<(), String> {
    db::exec(
        c,
        "UPDATE tasks SET agent_learned = ?1, agent_skills = ?2 WHERE id = ?3",
        params![notes, skills, task_id],
    )
    .map(|_| ())
}

impl Engine {
    pub(super) fn dir_of_row(&self, row: &Value) -> R<String> {
        let project = self.project(row["project_id"].as_i64().unwrap_or(0))?;
        Ok(project.folder().to_string())
    }

    /// The program `who` ran: as kept, else (a row from before it was kept) as the settings say now.
    pub(super) fn program_ran(&self, dir: &str, who: &Who) -> Option<String> {
        let get = |k: &str| who.get(k).map_or("", String::as_str);
        Some(get("runs_program").to_string())
            .filter(|p| !p.is_empty())
            .or_else(|| self.agent_of_kind(dir, get("kind")).map(|a| program_of(&a)))
    }

    /// Write `set` on the task's row and, with `account`, have its conversations begin anew as that account.
    fn write_who(&self, task_id: i64, set: &[(&str, String)], account: Option<&str>) -> R<()> {
        self.write_who_if(task_id, set, account, None).map(|_| ())
    }

    /// The same, with `still` only where the task runs as that row says yet and no turn of it runs. Whether it was
    /// written.
    fn write_who_if(
        &self,
        task_id: i64,
        set: &[(&str, String)],
        account: Option<&str>,
        still: Option<&Value>,
    ) -> R<bool> {
        self.db(|c| {
            let tx = db::write_tx(c)?;
            if let Some(row) = still {
                let same = db::one(
                    &tx,
                    "SELECT id FROM tasks WHERE id = ?1 AND kind = ?2 AND runs_program = ?3 \
                     AND (?4 = 0 OR own_agent = ?5) \
                     AND NOT EXISTS (SELECT 1 FROM sessions WHERE task_id = ?1 AND state = 'running')",
                    params![
                        task_id,
                        text(row, "kind"),
                        text(row, "runs_program"),
                        set.iter().any(|(key, _)| *key == "own_agent"),
                        text(row, "own_agent")
                    ],
                )?;
                if same.is_none() {
                    return Ok(false);
                }
            }
            for (key, value) in set {
                db::exec(
                    &tx,
                    &format!("UPDATE tasks SET {key} = ?1 WHERE id = ?2"),
                    params![value, task_id],
                )?;
            }
            if let Some(account) = account {
                // A conversation is kept by the account it was had with: another one starts a new one.
                db::exec(
                    &tx,
                    "UPDATE sessions SET agent_session = '', agent_cost = '', agent = ?1 WHERE task_id = ?2",
                    params![account, task_id],
                )?;
            }
            tx.commit().map_err(|e| format!("database: {e}"))?;
            Ok(true)
        })
    }

    /// The task of `row` runs as `to` from its next turn on. `task`: what runs it now; `own`: the agent it was made to
    /// run as, which a step that names none gives it back to. `mode`, where the move changes that too. Whether it is
    /// another program.
    pub(super) fn run_task_as(
        &self,
        row: &Value,
        to: &RunsAs,
        parts: (bool, bool),
        mode: Option<&str>,
    ) -> R<bool> {
        self.run_task_if(row, to, parts, mode, None)
    }

    /// [`Engine::run_task_as`], with `still` as [`Engine::write_who_if`] takes it: false also where that wrote nothing.
    fn run_task_if(
        &self,
        row: &Value,
        to: &RunsAs,
        (task, own): (bool, bool),
        mode: Option<&str>,
        still: Option<&Value>,
    ) -> R<bool> {
        let dir = self.dir_of_row(row)?;
        let mut set = Vec::new();
        let mut own_other = false;
        if let (Some(mut who), Some(mut kept)) = (own_in(row).filter(|_| own), own_kept(row)) {
            let ran = self.program_ran(&dir, &who);
            own_other = put_on(&mut who, to, ran.as_deref());
            kept.extend(who.into_iter().map(|(k, v)| (k.to_string(), json!(v))));
            // A move that takes the mode along (to an account that may change no file) never frees the task's own agent:
            // the row's mode may be that of the page of a step's agent, which can be the very same agent.
            if let Some(mode) = mode.filter(|_| !another_is_on(row)) {
                let now = kept["mode"].as_str().unwrap_or("").to_string();
                kept.insert("mode".into(), json!(asks_more(&now, mode)));
            }
            set.push(("own_agent", Value::Object(kept).to_string()));
        }
        let id = row["id"].as_i64().unwrap_or(0);
        if !task {
            return Ok(self.write_who_if(id, &set, None, still)? && own_other);
        }
        let mut who = who_in(row);
        let ran = self.program_ran(&dir, &who);
        let other = put_on(&mut who, to, ran.as_deref());
        // Only what this decides: `row` may be a part of the row.
        who.retain(|k, _| ["kind", "runs_program", "model", "effort"].contains(k));
        set.extend(changed(row, &who));
        if let Some(mode) = mode {
            set.push(("mode", asks_more(&text(row, "mode"), mode).to_string()));
        }
        if other {
            set.push(("agent_report", String::new()));
        }
        let anew = other || row["kind"] != to.kind.as_str();
        let written = self.write_who_if(id, &set, anew.then_some(to.account.as_str()), still)?;
        Ok(written && other)
    }

    /// Put on the item the agent of a step, all of it (`who`), running as `account`. Whether it is another program
    /// than ran last.
    pub(super) fn put_agent(&self, row: &Value, who: &Who, account: Option<&str>) -> R<bool> {
        let dir = self.dir_of_row(row)?;
        let to = who.get("runs_program").filter(|p| !p.is_empty());
        let other = to.is_some() && self.program_ran(&dir, &who_in(row)).as_ref() != to;
        let mut set = changed(row, who);
        if other {
            set.push(("agent_report", String::new()));
        }
        let id = row["id"].as_i64().unwrap_or(0);
        self.write_who(id, &set, account.filter(|_| other))?;
        Ok(other)
    }

    /// The agent the item was made to run as is `who` from here on, while a step has another on it.
    pub(super) fn put_own_agent(&self, row: &Value, who: &Who) -> R<()> {
        let Some(mut own) = own_kept(row) else {
            return Ok(());
        };
        own.extend(who.iter().map(|(k, v)| (k.to_string(), json!(v))));
        let own = Value::Object(own).to_string();
        self.write_who(row["id"].as_i64().unwrap_or(0), &[("own_agent", own)], None)
    }

    /// The task runs without its named agent from here on: that one's instructions, notes, skills, tools and word on
    /// messages go with it. The account, the model, the thinking level and the mode stay.
    pub(super) fn leave_agent(&self, row: &Value) -> R<()> {
        let without = |mut who: Who| {
            for (key, value) in &mut who {
                if key.starts_with("agent_") || *key == "named_agent" {
                    value.clear();
                }
            }
            who
        };
        if let Some(own) = own_in(row) {
            self.put_own_agent(row, &without(own))?;
        }
        self.put_agent(row, &without(who_in(row)), None).map(|_| ())
    }

    /// Keep the agent the item was made to run as, before a step puts another on it.
    pub(super) fn keep_own_agent(&self, row: &Value) -> R<()> {
        let own = json!(who_in(row)).to_string();
        self.write_who(row["id"].as_i64().unwrap_or(0), &[("own_agent", own)], None)
    }

    /// Give an item back the agent its row named, and its conversation, as they were before a start that failed.
    /// What a person chose while that start was under way stays chosen.
    pub(in crate::engine) fn agent_back(&self, task: &Value, session: Option<&Value>) {
        let id = task["id"].as_i64().unwrap_or(0);
        let had = own_in(task).unwrap_or_else(|| who_in(task));
        let now = self.row("tasks", id).unwrap_or(Value::Null);
        // With one agent alone the row says it. The start itself may have taken a model away there, for another program.
        let kept = own_in(&now);
        let has = kept.clone().unwrap_or_else(|| who_in(&now));
        let chosen: Vec<(&str, String)> = ["model", "effort", "mode"]
            .iter()
            .filter(|k| !now.is_null() && (own_in(task).is_some() || !has[**k].is_empty()))
            .map(|k| (*k, has[k].clone()))
            .filter(|(k, v)| had.get(k) != Some(v))
            .collect();
        let set: Vec<(&str, String)> = WHO
            .iter()
            .chain(&["own_agent", "agent_report"])
            .map(|k| (*k, text(task, k)))
            .collect();
        let _ = self.write_who(id, &set, None);
        if !chosen.is_empty() && kept.is_some() && own_in(task).is_none() {
            let _ = self.keep_own_agent(task);
        }
        for (key, value) in &chosen {
            let _ = self.put_choice(id, key, value);
        }
        if let Some(s) = session {
            let _ = self.db(|c| {
                db::exec(
                    c,
                    "UPDATE sessions SET agent_session = ?1, agent_cost = ?2, agent = ?3 WHERE id = ?4",
                    params![
                        text(s, "agent_session"),
                        text(s, "agent_cost"),
                        text(s, "agent"),
                        s["id"].as_i64().unwrap_or(0)
                    ],
                )
            });
        }
    }

    /// Another agent than the one that ran last does not go on in that one's conversation: the session's next
    /// turn starts a new one, as the account that agent runs with.
    pub(in crate::engine) fn fresh_conversation(
        &self,
        task_id: i64,
        sid: i64,
    ) -> Result<(), String> {
        let agent_id = self.agent_id(task_id);
        self.db(|c| {
            db::exec(
                c,
                "UPDATE sessions SET agent_session = '', agent_cost = '', agent = ?1 WHERE id = ?2",
                params![agent_id, sid],
            )
        })
        .map(|_| ())
        .map_err(|r| r.text)
    }

    /// The session goes on in a conversation it had before another agent took the item over (`writer.rs`).
    pub(super) fn take_up_conversation(
        &self,
        sid: i64,
        conversation: &str,
        cost: &str,
        account: &str,
    ) -> R<()> {
        self.db(|c| {
            db::exec(
                c,
                "UPDATE sessions SET agent_session = ?1, agent_cost = ?2, agent = ?3 WHERE id = ?4",
                params![conversation, cost, account, sid],
            )
        })
        .map(|_| ())
    }

    /// The conversations the task had with the account `id` are forgotten. How many there were.
    pub(super) fn forget_conversations(&self, task_id: i64, id: &str) -> usize {
        self.forget_writers_conversation(task_id, id);
        self.db(|c| {
            db::exec(
                c,
                "UPDATE sessions SET agent_session = '', agent_cost = '' WHERE task_id = ?1 AND agent = ?2 AND agent_session != ''",
                params![task_id, id],
            )
        })
        .unwrap_or(0)
    }

    /// The model, thinking level or mode a person chose for the task. It is kept with the agent the task was made to
    /// run as, which a step gives the task back to with all that was kept (`put_step_agent`). The row says what the
    /// agent on the task runs with, as its page may have it: so only a mode that asks more is put there too, and a freer
    /// one waits for the next turn of the task's own agent.
    pub(super) fn put_choice(&self, task_id: i64, key: &str, value: &str) -> R<()> {
        let row = self.row("tasks", task_id)?;
        let mut set = Vec::new();
        if let Some(mut own) = own_kept(&row) {
            if key == "mode" && own.get(STEPS_MODE).is_none() {
                own.insert(
                    STEPS_MODE.into(),
                    own.get("mode").cloned().unwrap_or(Value::Null),
                );
            }
            own.insert(key.into(), json!(value));
            set.push(("own_agent", Value::Object(own).to_string()));
        }
        if goes_on_the_row(&row, key, value) {
            set.push((key, value.to_string()));
        }
        self.write_who(task_id, &set, None)
    }

    /// The person approved the plan of the agent that is on the task, which leaves plan mode. Where a step put it
    /// there, that says nothing of the mode the task's own agent has.
    pub(super) fn put_out_of_plan(&self, task_id: i64) -> R<()> {
        let row = self.row("tasks", task_id)?;
        let mut set = vec![("mode", "ask".to_string())];
        if let Some(mut own) = own_kept(&row).filter(|_| !another_is_on(&row)) {
            for k in ["mode", STEPS_MODE] {
                if own.get(k).is_some_and(|mode| mode == "plan") {
                    own.insert(k.into(), json!("ask"));
                }
            }
            set.push(("own_agent", Value::Object(own).to_string()));
        }
        self.write_who(task_id, &set, None)
    }

    /// What the task's agent says it offers.
    pub(super) fn put_report(&self, task_id: i64, report: String) -> R<()> {
        self.write_who(task_id, &[("agent_report", report)], None)
    }

    /// The tasks whose program is another one in the settings than their choices were made for: they are cleared as by
    /// any move, and the person is told on the task. Every open one, or `only` one before and after its turn. A
    /// task whose turn runs or starts is left for its end, and one whose agent is turned off until it runs again.
    ///
    /// It takes the line's lock and more (the note on `Engine`), so its caller holds none but `starting`.
    pub(super) fn settle_programs(&self, only: Option<i64>) {
        self.settle(only, None);
    }

    /// The settings were read anew, by someone who may hold any lock: every task is settled in a thread, which holds
    /// none. A turn that starts before it is through settles its own task first.
    pub(super) fn settle_soon(&self) {
        let Some(me) = self.me.get().and_then(std::sync::Weak::upgrade) else {
            return;
        };
        let started = std::thread::Builder::new()
            .name("settle-programs".into())
            .spawn(move || me.settle_programs(None));
        if let Err(e) = started {
            eprintln!(
                "workroom: the settings changed, and what each task runs as is settled only at its next turn: {e}"
            );
        }
    }

    /// The person made the account `id` another program (`program`, as [`program_word`] says it), which `task_id` may
    /// run as: settled now also where nobody is offered the account, as when the program is not installed yet.
    pub(super) fn settle_switched(&self, task_id: i64, id: &str, program: &str) {
        self.settle(Some(task_id), Some((id, program)));
    }

    fn settle(&self, only: Option<i64>, switched: Option<(&str, &str)>) {
        let starting: Vec<i64> = match only {
            Some(_) => vec![],
            None => self.starting.under_way().iter().map(|s| s.0).collect(),
        };
        let projects = project_folder::ROWS;
        let rows = self.db(|c| {
            db::rows(
                c,
                &format!("SELECT t.id, t.project_id, t.kind, t.model, t.effort, t.runs_program, t.own_agent, p.path, \
                 (SELECT COUNT(*) FROM sessions s WHERE s.task_id = t.id AND s.agent_session != '') AS talks \
                 FROM tasks t JOIN {projects} p ON p.id = t.project_id \
                 WHERE CASE WHEN ?1 = 0 THEN t.state NOT IN ('merged', 'done', 'discarded') ELSE t.id = ?1 END \
                 AND NOT EXISTS (SELECT 1 FROM sessions s WHERE s.task_id = t.id AND s.state = 'running')"),
                params![only.unwrap_or(0)],
            )
        });
        for row in rows.unwrap_or_default() {
            let id = row["id"].as_i64().unwrap_or(0);
            if starting.contains(&id) {
                continue;
            }
            if let Err(e) = self.settle_program(&row, switched) {
                eprintln!(
                    "workroom: what task {id} runs as could not be settled: {}",
                    e.text
                );
            }
        }
    }

    fn settle_program(&self, row: &Value, switched: Option<(&str, &str)>) -> R<()> {
        let dir = row.folder().to_string();
        // What the settings run now, where the row holds another program or none yet.
        let now_runs = |kind: &str, held: &str| {
            let offered = self.agent_of_kind(&dir, kind).map(|a| RunsAs::of(kind, &a));
            let said = switched
                .filter(|(id, _)| *id == kind)
                .map(|(id, program)| RunsAs {
                    kind: id.to_string(),
                    program: program.to_string(),
                    account: id.to_string(),
                });
            offered.or(said).filter(|to| to.program != held)
        };
        if let Some(own) = own_in(row) {
            if let Some(to) = now_runs(&own["kind"], &own["runs_program"]) {
                self.run_task_if(row, &to, (false, true), None, Some(row))?;
            }
        }
        let (kind, held) = (text(row, "kind"), text(row, "runs_program"));
        let Some(to) = now_runs(&kind, &held) else {
            return Ok(());
        };
        // Another settling, a person's move or a turn may have come since the row was read: that one stands then, and
        // nothing is said twice.
        if self.run_task_if(row, &to, (true, false), None, Some(row))? {
            self.say_settled(row, &to, &held);
        }
        Ok(())
    }

    /// The person is told what a change of the settings took from the task, where it took something.
    fn say_settled(&self, row: &Value, to: &RunsAs, held: &str) {
        let id = row["id"].as_i64().unwrap_or(0);
        self.line_moved(id, &to.account);
        let (old, new) = (program_name(held), program_name(&to.program));
        let talks = row["talks"].as_i64().unwrap_or(0);
        let mut chosen = serde_json::Map::new();
        for key in ["model", "effort"] {
            let was = text(row, key);
            if !was.is_empty() {
                chosen.insert(key.into(), json!({"from": was, "to": ""}));
            }
        }
        // An account the person chose for the task is said also when there was nothing to take.
        if to.kind.is_empty() && talks == 0 && chosen.is_empty() {
            return;
        }
        let mut said = if to.kind.is_empty() {
            format!("Your settings now run this task as {new}.")
        } else {
            format!("The account {} now runs {new}.", to.account)
        };
        if talks > 0 {
            said += &format!(
                " {new} cannot pick up the conversation {old} had here, so the next turn starts a new one: what was \
                 said stays on this page, but the agent is not told it."
            );
            self.note(
                id,
                "workroom",
                "session.started_afresh",
                json!({"account": to.account, "from": old, "to": new, "sessions": talks}),
            );
        }
        if !chosen.is_empty() {
            said += &format!(
                " The model and thinking level were {old}'s, so they are the new program's defaults."
            );
            chosen.insert(
                "why".into(),
                json!(format!("the settings run it as {new}, not {old}")),
            );
            self.note(id, "workroom", "task.config", Value::Object(chosen));
        }
        self.emit(id, 0, "note", json!({"text": said}));
    }

    /// A turn that ran as `ran` has ended. Where the task was given another account or program meanwhile (its account
    /// was removed, the settings changed), what the turn wrote since of its conversation and its list goes too.
    pub(super) fn who_after_turn(&self, task_id: i64, ran: &RunsAs) {
        self.settle_programs(Some(task_id));
        // One that is turned off may be turned on again, and goes on where it was.
        let Ok(agent) = self.agent_of_task(task_id) else {
            return;
        };
        let now = RunsAs::of("", &agent);
        let same = now.program == ran.program;
        if (same && now.account == ran.account)
            || !matches!(self.running_session(task_id), Ok(None))
        {
            return;
        }
        let set: &[(&str, String)] = if same {
            &[]
        } else {
            &[("agent_report", String::new())]
        };
        let _ = self.write_who(task_id, set, Some(&now.account));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_script::{name_in_source, sources};

    /// Each statement of `source` that writes a column this file owns, as `(table, columns)`. A statement whose
    /// table or column is put in when it runs counts as writing them: it cannot be told.
    fn writes(source: &str) -> Vec<(String, Vec<String>)> {
        const SESSIONS: [&str; 3] = ["agent", "agent_session", "agent_cost"];
        // One line, without the marks that carry a string on.
        let flat = source.replace("\\\n", " ");
        let flat = flat.split_whitespace().collect::<Vec<_>>().join(" ");
        let owned = |table: &str, column: &str| {
            column.contains('{')
                || (table != "sessions"
                    && (WHO.contains(&column) || ["own_agent", "agent_report"].contains(&column)))
                || (table != "tasks" && SESSIONS.contains(&column))
        };
        let mut out = Vec::new();
        for (word, insert) in [("UPDATE ", false), ("INTO ", true)] {
            for (at, _) in flat.match_indices(word) {
                let rest = &flat[at + word.len()..];
                let (table, rest) = rest.split_once(' ').unwrap_or((rest, ""));
                if !["tasks", "sessions"].contains(&table) && !table.starts_with('{') {
                    continue;
                }
                let columns: Vec<String> = if insert {
                    let inner = rest.strip_prefix('(').and_then(|r| r.split(')').next());
                    inner
                        .unwrap_or("")
                        .split(',')
                        .map(|c| c.trim().to_string())
                        .collect()
                } else {
                    let Some(set) = rest.strip_prefix("SET ") else {
                        continue;
                    };
                    let set = set.split(['"', ';']).next().unwrap_or("");
                    let set = set.split(" WHERE ").next().unwrap_or("");
                    // Commas between columns, not those inside a function's brackets.
                    let mut depth = 0;
                    set.split(|ch| {
                        depth += i32::from(ch == '(') - i32::from(ch == ')');
                        ch == ',' && depth == 0
                    })
                    .map(|part| part.split('=').next().unwrap_or("").trim().to_string())
                    .collect()
                };
                let mine: Vec<String> = columns.into_iter().filter(|c| owned(table, c)).collect();
                if !mine.is_empty() {
                    out.push((table.to_string(), mine));
                }
            }
        }
        out
    }

    #[test]
    fn a_write_of_who_runs_a_task_is_seen_however_it_is_written() {
        for sql in [
            "UPDATE tasks SET kind = ?1 WHERE id = ?2",
            "UPDATE tasks SET note = '', \\\n   effort = CASE WHEN ?1 THEN '' ELSE effort END WHERE id = ?2",
            "UPDATE tasks SET note = MAX(a, b), model = ''",
            "UPDATE tasks SET {key} = ?1 WHERE id = ?2",
            "UPDATE {table} SET agent_session = '' WHERE id = ?1",
            "UPDATE sessions SET agent = ?1 WHERE id = ?2",
            "INSERT INTO tasks (project_id, title, model) VALUES (1, 't', 'opus')",
        ] {
            assert_eq!(writes(&format!("x(\"{sql}\")")).len(), 1, "{sql}");
        }
        for sql in [
            "UPDATE tasks SET state = 'idle', note = 'model = opus' WHERE kind = ?1",
            "UPDATE sessions SET state = 'idle' WHERE agent = ?1",
            "UPDATE projects SET kind = ?1 WHERE id = ?2",
            "SELECT model FROM tasks",
        ] {
            assert_eq!(writes(&format!("x(\"{sql}\")")), vec![], "{sql}");
        }
    }

    /// What a task runs as is written here and nowhere else. A new place that moves a task calls
    /// [`Engine::run_task_as`] or [`Engine::put_agent`], which clear what must go with it.
    #[test]
    fn no_other_file_writes_who_runs_a_task() {
        // A new row, and the program that runs telling its own conversation's id and cost.
        let allowed: [(&str, &str, &[&str]); 9] = [
            ("engine/new_task.rs", "tasks", &WHO),
            // A side question's row, as its task runs, and its conversation, which begins as a copy of the task's.
            ("engine/aside.rs", "tasks", &WHO),
            (
                "engine/aside.rs",
                "sessions",
                &["agent", "agent_session", "agent_cost"],
            ),
            (
                "engine/from_message.rs",
                "sessions",
                &["agent_session", "agent_cost"],
            ),
            ("engine/tasks.rs", "sessions", &["agent"]),
            ("engine/acp.rs", "sessions", &["agent_session"]),
            ("engine/turn/stream.rs", "sessions", &["agent_session"]),
            ("engine/turn/count.rs", "sessions", &["agent_cost"]),
            (
                "engine/turn/finish.rs",
                "sessions",
                &["agent_session", "agent_cost"],
            ),
        ];
        let mut folders = sources();
        let (mut files, mut seen, mut wrong) = (0, HashSet::new(), Vec::new());
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                    continue;
                }
                let name = name_in_source(&path);
                if !name.ends_with(".rs")
                    || name.ends_with("tests.rs")
                    // A file of a tests folder is a file of tests, as tests.rs is.
                    || name.contains("/tests/")
                    || name.ends_with("who_runs.rs")
                    // Whole tables of a database nobody has open, with no engine there: what a task may do is taken
                    // over from the present database for the same agent only.
                    || name == "database/put_back.rs"
                {
                    continue;
                }
                files += 1;
                let source = std::fs::read_to_string(&path).unwrap();
                // A file's own tests, at its end, make the rows they need.
                let source = source.split("#[cfg(test)]\nmod ").next().unwrap();
                for (table, columns) in writes(source) {
                    let of = allowed.iter().find(|(f, t, _)| *f == name && *t == table);
                    if of.is_some_and(|(_, _, may)| {
                        columns.iter().all(|c| may.contains(&c.as_str()))
                    }) {
                        seen.insert((name.clone(), table));
                    } else {
                        wrong.push(format!("{name}: {table}.{}", columns.join(", ")));
                    }
                }
            }
        }
        assert!(files > 100, "the source was read ({files} files)");
        assert_eq!(
            seen.len(),
            allowed.len(),
            "each exception is still one: {seen:?}"
        );
        assert!(
            wrong.is_empty(),
            "only engine/who_runs.rs writes what a task runs as, so that nothing of the old program stays on it; \
             call it from: {wrong:#?}"
        );
    }

    /// A Workroom whose tasks can run as Claude Code (the project's own, and the accounts `a` and `b`), as Copilot CLI
    /// (`cop`) and as two ACP programs (`one`, `two`), with a project.
    fn engine(dir: &testdir::TestDir) -> (Arc<Engine>, i64) {
        let file = dir.join("settings.toml");
        let account = |id: &str, kind: &str, program: &str| {
            let login = match kind {
                "acp" => String::new(),
                _ => format!("login_dir = \"{}\"\n", dir.join("me").join(id).display()),
            };
            format!("[accounts.{id}]\nkind = \"{kind}\"\nprogram = \"{program}\"\n{login}")
        };
        let settings = [
            "[agent]\nprogram = \"/bin/true\"\nkinds = \"a,b,cop,one,two\"\n".to_string(),
            account("a", "claude", "/bin/true"),
            account("b", "claude", "/bin/true"),
            account("cop", "copilot", "/bin/true"),
            account("one", "acp", "/bin/true"),
            account("two", "acp", "/bin/false"),
        ];
        std::fs::write(&file, settings.concat()).unwrap();
        let settings = crate::settings::Settings::load_from(Some(file)).unwrap();
        let eng = crate::engine::tests::engine_with(dir, &settings, Some(&dir.join("me")));
        let project = eng
            .db(|c| project_folder::for_a_test(c, "p", "/tmp/no-such-proj"))
            .unwrap();
        (eng, project)
    }

    /// A task that has talked with `kind`, with a model and thinking level chosen.
    fn talked(eng: &Engine, project: i64, kind: &str, program: &str) -> i64 {
        eng.db(|c| {
            let id = db::insert(
                c,
                "INSERT INTO tasks (project_id, title, prompt, state, kind, runs_program, model, effort, agent_report, created_ts) \
                 VALUES (?1, 't', 'p', 'idle', ?2, ?3, 'opus', 'high', '{\"models\":[]}', 1)",
                params![project, kind, program],
            )?;
            db::insert(
                c,
                "INSERT INTO sessions (task_id, role, agent, agent_session, state, created_ts) VALUES (?1, 'author', ?2, 'talk', 'idle', 1)",
                params![id, if kind.is_empty() { "claude" } else { kind }],
            )?;
            Ok(id)
        })
        .unwrap()
    }

    /// `kind model effort list conversation account`, `-` for an empty one.
    fn shown(eng: &Engine, id: i64) -> String {
        let row = eng.row("tasks", id).unwrap();
        let s = eng.author_session(id).unwrap();
        [
            text(&row, "kind"),
            text(&row, "model"),
            text(&row, "effort"),
            text(&row, "agent_report"),
            text(&s, "agent_session"),
            text(&s, "agent"),
        ]
        .map(|v| if v.is_empty() { "-".into() } else { v })
        .join(" ")
    }

    #[test]
    fn a_move_to_another_program_clears_what_the_first_one_named() {
        let dir = testdir::TestDir::new("wr", "who-runs");
        let (eng, project) = engine(&dir);
        let to =
            |word: &str| RunsAs::of(word, &eng.agent_of_kind("/tmp/no-such-proj", word).unwrap());
        let go = |id: i64, word: &str| {
            let row = eng.row("tasks", id).unwrap();
            eng.run_task_as(&row, &to(word), (true, true), None)
                .unwrap()
        };
        // Another account of the same program: only the conversation is new.
        let t = talked(&eng, project, "a", "claude");
        assert!(!go(t, "b"));
        assert_eq!(shown(&eng, t), "b opus high {\"models\":[]} - b");
        // Another program, and a start that fails afterwards: all of it comes back.
        let (row, s) = (eng.row("tasks", t).unwrap(), eng.author_session(t).unwrap());
        assert!(go(t, "cop"));
        assert_eq!(shown(&eng, t), "cop - - - - cop");
        eng.agent_back(&row, Some(&s));
        assert_eq!(shown(&eng, t), "b opus high {\"models\":[]} - b");
        // Two agents of the kind `acp` are two programs when they start different files.
        let t = talked(&eng, project, "one", "");
        assert!(go(t, "two"));
        assert_eq!(shown(&eng, t), "two - - - - two");
        // The agent a workflow gives the task back to is moved with it, its model too.
        let t = talked(&eng, project, "a", "claude");
        eng.keep_own_agent(&eng.row("tasks", t).unwrap()).unwrap();
        go(t, "cop");
        let own = own_in(&eng.row("tasks", t).unwrap()).unwrap();
        assert_eq!(
            (
                own["kind"].as_str(),
                own["model"].as_str(),
                own["runs_program"].as_str()
            ),
            ("cop", "", "copilot")
        );
    }

    /// What a person chooses for an item is the item's: a step that put its own agent there does not take it along, and
    /// the item's own agent has it when it takes over again, also where it had taken over already.
    #[test]
    fn a_choice_outlives_the_agent_a_step_put_on_the_item() {
        let dir = testdir::TestDir::new("wr", "who-choice");
        let (eng, project) = engine(&dir);
        let t = talked(&eng, project, "a", "claude");
        let row = |k: &str| text(&eng.row("tasks", t).unwrap(), k);
        let given_back = || {
            let task = eng.row("tasks", t).unwrap();
            eng.put_step_agent(&task, &json!({"id": "ready"})).unwrap();
        };
        let said = |view: &Value| {
            let notes = view["events"].as_array().unwrap().iter().rev();
            let last = notes
                .map(|e| &e["data"])
                .find(|d| d["config"] == json!(true));
            last.unwrap()["text"].as_str().unwrap().to_string()
        };
        let set = |body: Value| said(&eng.set_config(t, &body).unwrap());
        eng.keep_own_agent(&eng.row("tasks", t).unwrap()).unwrap();
        eng.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET named_agent = 'reader', agent_name = 'Reader', model = 'big', effort = '', mode = 'ask' WHERE id = ?1",
                params![t],
            )
        })
        .unwrap();
        let words = set(json!({"model": "small", "effort": "low"}));
        assert_eq!(
            (row("model"), row("effort")),
            ("big".into(), String::new()),
            "what ran is said as it was"
        );
        assert!(
            words.contains("the item's own agent") && words.contains("Reader keeps"),
            "{words}"
        );
        let words = set(json!({"mode": "plan"}));
        assert!(
            words.contains("never works more freely than this"),
            "{words}"
        );
        given_back();
        assert_eq!(
            (row("named_agent"), row("model"), row("effort"), row("mode")),
            (String::new(), "small".into(), "low".into(), "plan".into())
        );
        // With the item's own agent on it again there is one agent, and nothing to tell apart.
        let words = set(json!({"model": "smaller"}));
        assert!(!words.contains("own agent"), "{words}");
        assert_eq!(row("model"), "smaller");
        given_back();
        assert_eq!(row("model"), "smaller");
        // Its plan approved, it is out of plan mode for good.
        eng.leave_plan_mode(t).unwrap();
        given_back();
        assert_eq!(row("mode"), "ask");
        // A step's agent whose own page says plan first: approving its plan is no choice for the item.
        set(json!({"mode": "accept-edits"}));
        eng.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET named_agent = 'reader', mode = 'plan' WHERE id = ?1",
                params![t],
            )
        })
        .unwrap();
        eng.leave_plan_mode(t).unwrap();
        assert_eq!(row("mode"), "ask");
        given_back();
        assert_eq!(row("mode"), "accept-edits");
    }

    /// A choice of the mode never lets another agent than the item's own do more: not the step's agent that is on it now,
    /// nor one that comes later and whose page names no mode. One that asks more holds for them all.
    #[test]
    fn a_freer_mode_is_the_items_own_agents_and_a_stricter_one_is_everybodys() {
        let dir = testdir::TestDir::new("wr", "who-freer");
        let (eng, project) = engine(&dir);
        let t = talked(&eng, project, "a", "claude");
        let row = || eng.row("tasks", t).unwrap();
        let set = |mode: &str| drop(eng.set_config(t, &json!({"mode": mode})).unwrap());
        let on = |agent: &str, mode: &str| {
            eng.db(|c| {
                db::exec(
                    c,
                    "UPDATE tasks SET named_agent = ?1, mode = ?2 WHERE id = ?3",
                    params![agent, mode, t],
                )
            })
            .unwrap()
        };
        // The mode of the row, of a step's agent with none of its own, and of the item's own agent.
        let modes = || {
            let own = own_in(&row()).unwrap();
            [
                text(&row(), "mode"),
                mode_for_a_step(&row()),
                own["mode"].clone(),
            ]
            .join(" ")
        };
        on("", "ask");
        eng.keep_own_agent(&row()).unwrap();
        on("reader", "ask");
        set("accept-edits");
        assert_eq!(modes(), "ask ask accept-edits");
        set("plan");
        assert_eq!(modes(), "plan plan plan");
        set("ask");
        assert_eq!(modes(), "plan ask ask");
        // Also when it is chosen while the item's own agent is on it, and after a move to another account.
        on("", "ask");
        set("accept-edits");
        assert_eq!(
            modes(),
            "ask ask accept-edits",
            "from its next turn, as is said"
        );
        on("", "accept-edits");
        let b = RunsAs::of("b", &eng.agent_of_kind("/tmp/no-such-proj", "b").unwrap());
        eng.run_task_as(&row(), &b, (true, true), None).unwrap();
        assert_eq!(modes(), "accept-edits ask accept-edits");
        // A step may name the very agent the item was made as, whose page says edits go ahead: that is the step's alone. A
        // move takes nothing of it along, and a stricter mode picked for the item is taken though the row has it already.
        set("plan");
        on("", "accept-edits");
        eng.run_task_as(&row(), &b, (true, true), None).unwrap();
        assert_eq!(modes(), "accept-edits plan plan");
        eng.run_task_as(&row(), &b, (true, true), Some("ask"))
            .unwrap();
        assert_eq!(
            modes(),
            "ask plan plan",
            "to an account that may change no file"
        );

        set("accept-edits");
        on("", "ask");
        set("ask");
        assert_eq!(modes(), "ask ask ask");
        on("", "plan");
        set("accept-edits");
        assert_eq!(
            modes(),
            "plan ask accept-edits",
            "nor does the turn that runs become freer"
        );
        // Its plan approved, a task made to plan first is out of plan mode for its steps' agents too.
        let t3 = talked(&eng, project, "a", "claude");
        eng.put_choice(t3, "mode", "plan").unwrap();
        eng.keep_own_agent(&eng.row("tasks", t3).unwrap()).unwrap();
        eng.put_choice(t3, "mode", "plan").unwrap();
        eng.put_out_of_plan(t3).unwrap();
        assert_eq!(mode_for_a_step(&eng.row("tasks", t3).unwrap()), "ask");
        // One that may edit freely from the start: its step's agents may too, until a person says less.
        let t2 = talked(&eng, project, "a", "claude");
        let row2 = || eng.row("tasks", t2).unwrap();
        eng.put_choice(t2, "mode", "accept-edits").unwrap();
        eng.keep_own_agent(&row2()).unwrap();
        assert_eq!(mode_for_a_step(&row2()), "accept-edits");
        eng.put_choice(t2, "mode", "ask").unwrap();
        assert_eq!(mode_for_a_step(&row2()), "ask");
    }

    /// A start that fails gives the item back as it was, but what the person chose while it was under way.
    #[test]
    fn a_choice_made_while_a_start_fails_is_kept() {
        let dir = testdir::TestDir::new("wr", "who-start");
        let (eng, project) = engine(&dir);
        let t = talked(&eng, project, "a", "claude");
        let row = || eng.row("tasks", t).unwrap();
        for before in ["first", "later"] {
            // The first step that names an agent, and one after another had been there already.
            if before == "later" {
                eng.keep_own_agent(&row()).unwrap();
            }
            let was = row();
            eng.keep_own_agent(&was).unwrap();
            eng.db(|c| {
                db::exec(
                    c,
                    "UPDATE tasks SET named_agent = 'reader', model = 'big', mode = 'ask' WHERE id = ?1",
                    params![t],
                )
            })
            .unwrap();
            eng.set_config(t, &json!({"mode": "plan", "model": before}))
                .unwrap();
            eng.agent_back(&was, None);
            assert_eq!(
                [
                    text(&row(), "named_agent"),
                    text(&row(), "mode"),
                    text(&row(), "model")
                ],
                ["", "plan", before]
            );
        }
        // The first start that a step's agent takes: what the item was made with is still known, so a freer mode chosen
        // meanwhile is not that agent's.
        let t = talked(&eng, project, "a", "claude");
        let row = || eng.row("tasks", t).unwrap();
        eng.put_choice(t, "mode", "ask").unwrap();
        let was = row();
        eng.keep_own_agent(&was).unwrap();
        eng.put_choice(t, "mode", "accept-edits").unwrap();
        eng.agent_back(&was, None);
        let own = own_in(&row()).unwrap()["mode"].clone();
        assert_eq!(
            (own, mode_for_a_step(&row())),
            ("accept-edits".into(), "ask".into())
        );
        // An item with one agent alone, whose start moved it to an account that has another program.
        let t = talked(&eng, project, "a", "claude");
        let row = || eng.row("tasks", t).unwrap();
        let was = row();
        let cop = RunsAs::of(
            "cop",
            &eng.agent_of_kind("/tmp/no-such-proj", "cop").unwrap(),
        );
        eng.run_task_as(&was, &cop, (true, false), None).unwrap();
        eng.put_choice(t, "mode", "plan").unwrap();
        eng.agent_back(&was, None);
        assert_eq!(
            [
                text(&row(), "kind"),
                text(&row(), "model"),
                text(&row(), "mode")
            ],
            ["a", "opus", "plan"]
        );
        // With nothing chosen meanwhile, it is as it was.
        let was = row();
        eng.agent_back(&was, None);
        assert_eq!(who_in(&row()), who_in(&was));
    }

    /// What an agent was told of its notes and skills is on its own page: neither answer of a task holds it, nor
    /// where a step of its workflow put another agent on it. The rest of the agent it was made to run as stays.
    #[test]
    fn no_answer_holds_the_notes_and_skills_an_agent_was_told() {
        let dir = testdir::TestDir::new("wr", "who-learned");
        let (eng, project) = engine(&dir);
        let t = talked(&eng, project, "a", "claude");
        let learn = |words: &str| {
            eng.db(|c| {
                db::exec(
                    c,
                    "UPDATE tasks SET agent_name = 'Ada', agent_learned = ?1, agent_skills = ?1 WHERE id = ?2",
                    params![words, t],
                )
            })
            .unwrap()
        };
        learn("puffin words");
        eng.keep_own_agent(&eng.row("tasks", t).unwrap()).unwrap();
        learn("walrus words");
        assert!(text(&eng.row("tasks", t).unwrap(), "own_agent").contains("puffin"));
        let state = eng.state_read().unwrap().0;
        for task in [&eng.task_view(t).unwrap()["task"], &state["tasks"][0]] {
            let said = task.to_string();
            assert!(
                !said.contains("puffin") && !said.contains("walrus"),
                "{said}"
            );
            let own = own_in(task).unwrap();
            assert_eq!(
                (own["agent_name"].as_str(), own["model"].as_str()),
                ("Ada", "opus")
            );
        }
    }

    /// A settling works from rows it read a moment ago: a person's move, another settling or a turn that came since
    /// stands.
    #[test]
    fn a_settling_leaves_a_task_that_was_moved_meanwhile() {
        let dir = testdir::TestDir::new("wr", "who-meanwhile");
        let (eng, project) = engine(&dir);
        let cop = RunsAs::of(
            "cop",
            &eng.agent_of_kind("/tmp/no-such-proj", "cop").unwrap(),
        );
        let settle = |row: &Value| {
            eng.run_task_if(row, &cop, (true, false), None, Some(row))
                .unwrap()
        };
        let t = talked(&eng, project, "a", "claude");
        let read = eng.row("tasks", t).unwrap();
        // A turn began.
        let turn = |state: &str| {
            eng.db(|c| {
                db::exec(
                    c,
                    "UPDATE sessions SET state = ?1 WHERE task_id = ?2",
                    params![state, t],
                )
            })
            .unwrap()
        };
        turn("running");
        assert!(!settle(&read));
        assert_eq!(shown(&eng, t), "a opus high {\"models\":[]} talk a");
        turn("idle");
        // The person moved it.
        let b = RunsAs::of("b", &eng.agent_of_kind("/tmp/no-such-proj", "b").unwrap());
        eng.run_task_as(&read, &b, (true, true), None).unwrap();
        assert!(!settle(&read));
        assert_eq!(shown(&eng, t), "b opus high {\"models\":[]} - b");
        // Nothing came between; and the second of two that read the same row has nothing to say.
        let read = eng.row("tasks", t).unwrap();
        assert!(settle(&read));
        assert!(!settle(&read));
        assert_eq!(shown(&eng, t), "cop - - - - cop");
    }

    #[test]
    fn a_change_of_the_settings_moves_the_tasks_it_is_about() {
        let dir = testdir::TestDir::new("wr", "who-settles");
        let (eng, project) = engine(&dir);
        // Its choices were made for Copilot CLI, and the settings run Claude Code now, as the project's own agent.
        let moved = talked(&eng, project, "", "copilot");
        // The same program still; one from before the program was kept; one whose turn runs.
        let same = talked(&eng, project, "a", "claude");
        let old = talked(&eng, project, "a", "");
        let busy = talked(&eng, project, "", "copilot");
        let running = |state: &str| {
            eng.db(|c| {
                db::exec(
                    c,
                    "UPDATE sessions SET state = ?1 WHERE task_id = ?2",
                    params![state, busy],
                )
            })
            .unwrap()
        };
        running("running");
        // An account that nobody is offered, made another program on the page.
        let off = talked(&eng, project, "off", "claude");
        eng.settle_programs(None);
        assert_eq!(
            shown(&eng, off),
            "off opus high {\"models\":[]} talk off",
            "turned off, it waits"
        );
        eng.settle_switched(off, "off", "pi");
        assert_eq!(shown(&eng, off), "off - - - - off");
        assert_eq!(shown(&eng, moved), "- - - - - claude");
        let kept = "a opus high {\"models\":[]} talk a";
        assert_eq!(shown(&eng, same), kept);
        assert_eq!(shown(&eng, old), kept);
        assert_eq!(eng.row("tasks", old).unwrap()["runs_program"], "claude");
        assert_eq!(
            shown(&eng, busy),
            "- opus high {\"models\":[]} talk claude",
            "a turn that runs keeps what it runs with"
        );
        running("idle");
        eng.who_after_turn(
            busy,
            &RunsAs {
                kind: String::new(),
                program: "copilot".into(),
                account: "copilot".into(),
            },
        );
        assert_eq!(shown(&eng, busy), "- - - - - claude");
        let notes = eng
            .db(|c| {
                db::rows(
                    c,
                    "SELECT data FROM events WHERE task_id = ?1 AND kind = 'note'",
                    params![moved],
                )
            })
            .unwrap();
        assert!(
            notes.len() == 1
                && notes[0]["data"].as_str().unwrap().contains(
                    "Your settings now run this task as Claude Code. Claude Code cannot pick up the conversation GitHub Copilot CLI had here"
                ),
            "{notes:?}"
        );
    }
}
