//! The start of a step's agent (`start_agent`): what refuses it, what the agent is told in its order, what is kept for a turn
//! that has to wait, and the begin of the turn. What is told is put together in `told_first.rs`, `told_shown.rs` and
//! `told_persons.rs`; who the agent is, and what follows its turn, is in `agents.rs`.
//!
//! Area: Workflow.

use super::told_first::{told_of_step, SoFar};
use super::told_persons::told_now;
use super::*;
use crate::workflows::RUN_CHECK;

impl Engine {
    /// Put the step's agent on the task and begin a turn, as a person's start or follow-up does. Whoever the step
    /// names is one of the organization's named agents as its file is now; a step that names none runs as the
    /// agent the task was made to run as. When no turn starts (its prompt file cannot be read, "Before you start"
    /// is not accepted, the turn is refused), the item's agent and its conversation are given back as they were:
    /// nothing of an agent that never ran stays on the item. The person's message is then the chain's again, as it was.
    pub(super) fn act_start_agent(
        self: &Arc<Self>,
        at: &At,
        chain: &mut Chain,
    ) -> Result<(), String> {
        let task = self.row("tasks", at.task_id).map_err(|r| r.text)?;
        if self.beside_needs_no_agent(at, chain, &task) {
            return Ok(());
        }
        // Asked before anything is put on the item.
        let why = |r: Refusal| format!("the step's agent could not be started: {}", r.text);
        self.needs_its_copies(&task, &at.actor).map_err(why)?;
        let session = self.author_session(at.task_id).ok();
        let said = chain.comment.clone();
        let started = self.start_step_agent(at, chain);
        if started.is_err() {
            self.agent_back(&task, session.as_ref());
            chain.comment = said;
        }
        started
    }

    pub(super) fn start_step_agent(
        self: &Arc<Self>,
        at: &At,
        chain: &mut Chain,
    ) -> Result<(), String> {
        let task_id = at.task_id;
        let task = self.row("tasks", task_id).map_err(|r| r.text)?;
        self.may_start_step(at)?;
        let org = self.org_of_task(task_id);
        let put = self.put_step_agent(&task, &at.step)?;

        let mut so_far = SoFar::default();
        let prompt = self.told_prompt(at, &org, &mut so_far.parts)?;
        let access = Access::of_step(&at.step);
        told_of_step(&at.step, access, &mut so_far.parts);
        let talk = self.told_conversation(at, &put, access, &mut so_far.parts)?;
        let told_item = talk.comes_back || talk.new;
        told_item_and_way(&task, told_item, chain, &mut so_far);
        let now_task = self.row("tasks", task_id).map_err(|r| r.text)?;
        let before_shown = so_far.parts.len();
        self.told_shown(at, &now_task, &mut so_far)?;
        self.words_of_the_cut_turn_first(task_id);
        self.told_earlier(task_id, &put, &talk, before_shown, &mut so_far.parts)?;
        // The person's reason for the outcome they chose by hand, when they gave one and no agent was told yet.
        let choice = self.flow_kept(task_id, "choice");
        let chose = outcomes::choice_told(&choice);
        let own = so_far.parts.len();
        let (mut extra, mut apart) = told_now(chain, chose.as_ref(), &mut so_far.parts);
        let persons = own..so_far.parts.len();
        // The item's text goes with what the person attached to it when it was made.
        if told_item {
            apart.extra = self.task_attached(task_id);
            extra.add(apart.extra.clone());
        }
        (extra.fresh, apart.extra.fresh) = (talk.long_ago, talk.long_ago);
        if so_far.parts.is_empty() {
            so_far.parts.push(go_on(&task));
        }
        told_outcomes(&at.step, &mut so_far.parts);

        let told = so_far.parts.join("\n\n");
        // Where the turn has to wait, it is kept without what the person said, which stays with the item until it begins.
        let mut told_sha = ledger::hex::sha256_hex(&told);
        let mut waits_sha = told_sha.clone();
        let mut ends = vec![told.len()];
        if !persons.is_empty() {
            so_far.parts.drain(persons);
            if own == 0 {
                so_far.parts.insert(0, go_on(&task));
            }
            apart.prompt = so_far.parts.join("\n\n");
            apart.chose = chose.clone();
            waits_sha = ledger::hex::sha256_hex(&apart.prompt);
            ends.push(apart.prompt.len());
            extra.apart = Some(Box::new(apart));
        }
        self.keep_shown_change(&now_task, &told, &ends, &so_far.changes);
        // The commit the turn starts on: its outcome will be about the work from here.
        let head = self.head_now(task_id);
        let turn = self.begin_step_turn(at, chain, talk.sid, &told, &head, extra)?;
        if matches!(turn, turn_line::IN_LINE | restart::HELD) {
            told_sha = waits_sha;
        } else if chose.is_some() {
            so_far.shown.push(self.choice_was_told(task_id, &choice));
        }
        let about = json!({"turn": turn, "session": talk.sid, "agent": named(&put, "named_agent"), "runs": self.agent_id(task_id),
            "new_conversation": talk.new,
            "prompt": prompt, "told_sha256": told_sha, "head": head, "shown": so_far.shown,
            "access": access.word()});
        self.step_turn_began(at, chain, &put, turn, about);
        Ok(())
    }

    /// What refuses the start before anything is done for it.
    fn may_start_step(&self, at: &At) -> Result<(), String> {
        let task_id = at.task_id;
        if self.running_session(task_id).map_err(|r| r.text)?.is_some() {
            return Err(
                "a turn is running in this item already, so the step's agent was not started: a turn is never started over another"
                    .into(),
            );
        }
        if beside::check_of(&at.step) == Some(RUN_CHECK) {
            self.needs_a_check(task_id)?;
        }
        Ok(())
    }

    /// Note that a turn of the workflow's is under way, and begin it. Where it is refused the note goes again.
    fn begin_step_turn(
        self: &Arc<Self>,
        at: &At,
        chain: &Chain,
        sid: i64,
        told: &str,
        head: &str,
        extra: composer::Extra,
    ) -> Result<i64, String> {
        let task_id = at.task_id;
        // Written before the turn starts: a Workroom that starts and finds it knows a turn of the workflow's was
        // under way, and runs nothing again.
        let step_id = at.step_id().to_string();
        let beside = self.beside_begins(at, chain);
        self.flow_put(task_id, |f| {
            f["waiting"] = json!("");
            f["why"] = json!("");
            f["running"] = json!({"action": "start_agent", "step": step_id, "since": now(), "head": head, "beside": beside});
        });
        // The step's agent is on the item and its turn is not in the line yet, where one of an earlier step may wait: a test
        // holds it here.
        crate::test_hooks::wait(test_hook!("WORKROOM_TEST_STEP_STARTS_HOLD"));
        self.begin_turn_with(sid, told, &at.actor, extra)
            .map_err(|refused| {
                self.flow_put(task_id, |f| f["running"] = Value::Null);
                format!("the step's agent could not be started: {}", refused.text)
            })
    }

    /// Told once, now that the turn has begun: the next agent is not told it again. Gives what the record says of it.
    fn choice_was_told(&self, task_id: i64, choice: &Value) -> Value {
        self.flow_keep(task_id, "choice", &json!({}));
        json!({"what": "choice", "word": choice["word"],
            "chars": choice["message"].as_str().unwrap_or("").chars().count()})
    }

    /// The turn has begun, or waits: that is logged, and the check beside it starts.
    fn step_turn_began(
        self: &Arc<Self>,
        at: &At,
        chain: &Chain,
        put: &AgentPut,
        turn: i64,
        about: Value,
    ) {
        let name = named(put, "agent_name");
        self.flow_log(
            at,
            chain,
            "start_agent",
            "started",
            &format!(
                "{} {}",
                match turn {
                    turn_line::IN_LINE => "waits in line to start",
                    restart::HELD => "starts, once Workroom has restarted,",
                    _ => "started",
                },
                if name.is_empty() {
                    "the task's agent".to_string()
                } else {
                    name
                }
            ),
            about,
        );
        // Workroom is about to restart, which would cut it: it runs once the agent has said its word.
        if turn != restart::HELD {
            self.beside_starts(at.task_id);
        }
    }
}

/// What the item's row says now of the agent put on it.
fn named(put: &AgentPut, k: &str) -> String {
    put.now_is.get(k).cloned().unwrap_or_default()
}

fn go_on(task: &Value) -> String {
    format!(
        "Go on with the item: {}",
        task["title"].as_str().unwrap_or("")
    )
}

/// The item, where the conversation may not have it, and then how it came here and what a command or a check said on the way.
fn told_item_and_way(task: &Value, told_item: bool, chain: &mut Chain, so_far: &mut SoFar) {
    let text = |k: &str| task[k].as_str().unwrap_or("").to_string();
    let parts = &mut so_far.parts;
    if told_item {
        parts.push(format!("The item: {}\n\n{}", text("title"), text("prompt")));
    }
    if let Some(came) = chain.came.take() {
        parts.push(came);
    }
    so_far.told_check = std::mem::take(&mut chain.told_check);
    so_far.told_command = chain.command.is_some() && !so_far.told_check;
    if let Some(command) = chain.command.take() {
        parts.push(command);
    }
}

/// The line for its outcome, where the step goes by one.
fn told_outcomes(step: &Value, parts: &mut Vec<String>) {
    let words = beside::agents_words(step);
    let asks = step["on"]["turn_end"]
        .as_array()
        .is_some_and(|a| a.iter().any(|x| x == "use_outcome"));
    if asks && !words.is_empty() {
        parts.push(format!(
            "When you are done, end your last message with one line of its own, `{OUTCOME_LINE}word`, where the word is one of: {}.",
            words.join(", ")
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An item in `step`, whose one turn ended so many minutes ago.
    fn rested(dir: &Path, step: &Value, minutes: i64) -> Arc<Engine> {
        // A second account of `agent.fallback`, for an item whose own one rests.
        let more = "kinds = \"claude,b\"\nfallback = \"claude,b\"\n[accounts.b]\nkind = \"claude\"\n[machine]\nturns = \"1\"\n";
        let e = crate::engine::tests::engine_in(dir, more);
        // Its folder is one git can read, else no turn of its starts.
        let made = std::process::Command::new("git")
            .args(["init", "-q"])
            .arg(dir)
            .status();
        assert!(made.unwrap().success());
        let facts = crate::consent::Facts::of_agents(&e.agents(), &e.home);
        e.accept_consent(&crate::consent::hash(&facts)).unwrap();
        let parsed = json!({"steps": [step]});
        let sql = format!(
            "INSERT INTO workflow_versions (sha, workflow, text, parsed, created_ts) VALUES ('w1', 'w', '', '{parsed}', 1); \
             INSERT INTO tasks (id, project_id, title, prompt, state, created_ts, workflow, workflow_sha, step, worktree) \
             VALUES (1, 1, 'Bread', 'About bread.', 'idle', 1, 'w', 'w1', 'build', '{}'); \
             INSERT INTO sessions (id, task_id, role, agent, state, created_ts, agent_session) VALUES (1, 1, 'author', 'claude', 'idle', 1, 'old'); \
             INSERT INTO turns (session_id, prompt, request, state, started_ts, ended_ts) VALUES (1, 'Cut.', 'No lard.', 'done', 1, {});",
            dir.display(),
            now() - minutes * 60
        );
        e.db(|c| {
            project_folder::for_a_test(c, "p", "/nonexistent/p")?;
            c.execute_batch(&sql).map_err(|e| e.to_string())
        })
        .unwrap();
        e
    }

    /// Each agent whose work of the step was saved is one who wrote it, whatever became of its turn, and one that came after
    /// them and wrote nothing takes nobody's place.
    #[test]
    fn nobody_who_wrote_in_a_step_checks_it_however_their_turn_ended() {
        let dir = testdir::TestDir::new("wr", "who-wrote");
        let e = rested(&dir, &json!({"id": "build", "name": "Build"}), 1);
        let on = |agent: &str| {
            let sql = "UPDATE tasks SET named_agent = ?1 WHERE id = 1";
            e.db(|c| db::exec(c, sql, params![agent])).unwrap();
        };
        for (agent, wrote) in [("one", true), ("two", true), ("one", true), ("idle", false)] {
            on(agent);
            e.keep_who_wrote(1, 1, wrote);
        }
        on("last");
        e.flow_keep_ran(1);
        let check = json!({"id": "check", "independent_of": ["build"]});
        let may = |agent: &str| {
            let who = who_runs::Who::from([("named_agent", agent.to_string())]);
            e.independent_check(1, &check, "", &who)
        };
        for agent in ["one", "two", "last"] {
            let why = may(agent).unwrap_err();
            assert!(why.contains("another agent than Build"), "{agent}: {why}");
        }
        assert_eq!(may("idle"), Ok(()));
        assert_eq!(e.flow_kept(1, "wrote:build").as_array().unwrap().len(), 2);
    }

    /// The step's turn waits in line, as the caller has taken the machine's one place: what its agent is told can be read.
    fn started(e: &Arc<Engine>, step: Value) -> Value {
        let at = At {
            task_id: 1,
            actor: "workflow:default/w".into(),
            workflow: "w".into(),
            sha: "w1".into(),
            parsed: json!({"steps": [step]}),
            step,
            trigger: "enter".into(),
        };
        let mut chain = Chain::new(Cause::person("move"));
        e.act_start_agent(&at, &mut chain).unwrap();
        let row = e.db(|c| db::one(c, "SELECT prompt, extra FROM turn_line", []));
        row.unwrap().expect("it waits in line")
    }

    #[test]
    fn an_agent_that_starts_anew_after_anothers_turn_is_told_the_persons_earlier_words() {
        // Known by its name, or, renamed since, as the one that wrote the work: that goes on only where a conversation is kept.
        for (minutes, conversation, known, earlier) in [
            (61, "own", "name", true),
            (59, "own", "name", true),
            (61, "new", "name", false),
            (61, "own", "wrote", true),
            (59, "own", "wrote", true),
            (59, "own", "goes on", false),
            (61, "own", "", false),
        ] {
            let dir = testdir::TestDir::new("wr", "back-again");
            let step = json!({"id": "build", "conversation": conversation, "on": {"enter": ["start_agent"]}});
            let e = rested(&dir, &step, minutes);
            let shown = e.speaker(1);
            let first = if known == "name" { &shown } else { "Planner" };
            if ["wrote", "goes on"].contains(&known) {
                let there = if known == "wrote" { "" } else { "old" };
                let wrote = json!({"agent": "", "ts": now() - minutes * 60, "conversation": there,
                    "account": e.agent_id(1), "program": "claude"});
                e.flow_keep(1, "wrote", &wrote);
            }
            for (kind, data) in [
                ("prompt", json!({"agent": first, "turn": 1})),
                ("answer", json!({"answers": {"Which oven?": "Big."}})),
                ("say", json!({"text": "Built."})),
                ("note", json!({"moved": {"message": "No lard."}})),
                ("prompt", json!({"agent": "Reviewer", "turn": 2})),
                ("say", json!({"text": "Fine."})),
                ("note", json!({"moved": {"message": "Shorter."}})), // this round's
            ] {
                e.emit(1, 1, kind, data);
            }
            let sql = "UPDATE tasks SET named_agent = 'reviewer', agent_name = 'Reviewer', own_agent = '{\"kind\": \"\"}'";
            e.db(|c| db::exec(c, sql, [])).unwrap();
            let _taken = e.place(2, "claude", true, &Default::default()).unwrap();
            let row = started(&e, step);
            let told = row["prompt"].as_str().unwrap();
            assert_eq!(told.contains(WROTE_IT), known == "goes on", "{told}");
            for words in ["the person answered: Big.", "No lard."] {
                let times = told.matches(words).count();
                assert_eq!(times, usize::from(earlier), "{words}: {told}");
            }
            assert!(told.contains("The item: Bread"), "{told}");
            for words in ["Shorter.", "Built.", "Fine.", OWN_LAST] {
                assert!(!told.contains(words), "{words}: {told}");
            }
            assert!(e.out_of_line(1).unwrap());
        }
    }

    #[test]
    fn a_new_conversation_cut_before_its_first_word_is_told_the_same_when_it_starts_again() {
        // Who had the turn before the cut one, if anyone. "rests": the turn's start empties the conversation, by a move.
        let cases = ["own own", "own new", "Reviewer own", " own", "own rests"];
        for (before, conversation) in cases.map(|c| c.split_once(' ').unwrap()) {
            let dir = testdir::TestDir::new("wr", "cut-anew");
            let step = json!({"id": "build", "conversation": conversation, "on": {"enter": ["start_agent"]}});
            let e = rested(&dir, &step, 61);
            let own = e.speaker(1);
            let moved = |said: &str| json!({"moved": {"message": said}});
            if !before.is_empty() {
                let agent = if before == "own" { &own } else { before };
                e.emit(1, 1, "note", moved("No lard."));
                e.emit(1, 1, "prompt", json!({"agent": agent, "turn": 1}));
                e.emit(1, 1, "say", json!({"text": "Built."}));
                e.flow_keep(1, "note", &json!({"turn": 1, "text": "Built."}));
                // A later turn that kept no note, as one that combines, and that a limit then cut.
                e.emit(1, 1, "prompt", json!({"agent": agent, "turn": 1}));
                e.emit(1, 1, "say", json!({"text": "Combined."}));
                e.emit(1, 1, "say", json!({"text": "At its limit."}));
                let refused = json!({"text": "At its limit.", "is_error": true});
                e.emit(1, 1, "result", refused);
                e.emit(1, 1, "note", moved("Shorter."));
            }
            // The step starts it anew, and the person stops it before its conversation has a name.
            e.emit(1, 1, "prompt", json!({"agent": own, "turn": 2}));
            let sql = match conversation {
                "rests" => "INSERT INTO account_rest (account, until, kind, since) VALUES ('claude', 9999999999, '', 1)",
                _ => "UPDATE sessions SET agent_session = ''",
            };
            e.db(|c| db::exec(c, sql, [])).unwrap();
            let _taken = e.place(2, "claude", true, &Default::default()).unwrap();
            let row = started(&e, step);
            let told = row["prompt"].as_str().unwrap();
            let earlier = !before.is_empty() && conversation != "new";
            for words in [PERSON_EARLIER, "No lard.", "Shorter."] {
                let times = told.matches(words).count();
                assert_eq!(times, usize::from(earlier), "{words}: {told}");
            }
            for words in [OWN_LAST, "Combined."] {
                let times = told.matches(words).count();
                let its_own = earlier && before == "own";
                assert_eq!(times, usize::from(its_own), "{words}: {told}");
            }
            assert!(!told.contains("Built.") && !told.contains("At its limit."));
            // What is told of a move tells the item too.
            assert_eq!(told.contains("The item: Bread"), conversation != "rests");
            assert!(e.out_of_line(1).unwrap());
        }
    }

    #[test]
    fn a_step_starts_the_same_agent_in_a_new_conversation_once_its_last_ended_an_hour_ago() {
        for (minutes, wrote) in [(61, "wrote"), (61, "other"), (59, "wrote")] {
            let dir = testdir::TestDir::new("wr", "starts-again");
            // One of them shows the last message anyway.
            let show = if wrote == "other" { "last_message" } else { "" };
            let step = json!({"id": "build", "show": [show], "on": {"enter": ["start_agent"]}});
            let e = rested(&dir, &step, minutes);
            // When the work was written is not the time that counts.
            e.flow_keep(1, wrote, &json!({"agent": "", "ts": 1}));
            // Two earlier rounds with words of the person, a cut turn started again, its answer, and this round's words.
            let asks = format!("{} Which oven?", "x".repeat(4000));
            let card = |said: &str, answers: Value| json!({"decision": said, "answers": answers});
            let two = json!({"Which flour?": "Rye.", "How long?": "An hour."});
            for (kind, data) in [
                ("prompt", json!({"by": "person", "text": "No lard."})),
                ("say", json!({"text": "Without lard."})),
                ("note", json!({"moved": {"message": "Shorter."}})),
                ("answer", card("allow", two)),
                ("answer", card("deny", json!({"Which nuts?": "None."}))),
                ("answer", json!({"tool": "Bash", "answers": {}})),
                ("note", json!({"text": "A note of Workroom's."})),
                ("prompt", json!({"by": "person", "turn": 1, "text": "Cut."})),
                ("say", json!({"text": format!("{asks}\nOUTCOME: ask")})),
                ("note", json!({"moved": {"message": "The big one."}})),
                ("answer", card("allow", json!({"Salt?": "A pinch."}))), // written down late
            ] {
                e.emit(1, 1, kind, data);
            }
            e.flow_keep(1, "note", &json!({"turn": 1, "text": asks}));
            for access in [Access::Reads, Access::Tries] {
                assert!(!e.ended_long_ago(1, 1, access).unwrap(), "as before");
            }
            let _taken = e.place(2, "claude", true, &Default::default()).unwrap();
            let row = started(&e, step);
            let anew = minutes > 60;
            let told = row["prompt"].as_str().unwrap();
            // The person's earlier words in their order, answers too, and its own last ones once, whoever tells them.
            let flour = "Asked \"Which flour?\", the person answered: Rye.";
            let long = "Asked \"How long?\", the person answered: An hour.";
            let salt = "Asked \"Salt?\", the person answered: A pinch.";
            let others = ["The item: Bread", "No lard.", "Shorter.", "Which oven?"];
            for words in others.into_iter().chain([flour, long, salt]) {
                let times = told.matches(words).count();
                assert_eq!(times, usize::from(anew), "{words}: {told}");
            }
            assert!(told.find("No lard.") <= told.find("Shorter."));
            assert!(told.find("Shorter.") <= told.find("Rye."));
            for words in "Cut.|Without lard.|Workroom's|The big one.|Which nuts?|Bash".split('|') {
                assert!(!told.contains(words), "{words}: {told}");
            }
            // One that did not write the work is not told that it did. Of a long last message the end is told.
            let its_own = anew && wrote == "wrote";
            for words in [WROTE_IT_EARLIER, OWN_LAST] {
                assert_eq!(told.contains(words), its_own, "{told}");
            }
            assert_eq!(told.contains(&"x".repeat(4000)), anew && !its_own);
            let kept = composer::Extra::whole_in(&row);
            assert_eq!(kept.fresh, anew, "its start, later, clears it");
            // Taken out of the line, it leaves the conversation there was: the next message goes on in it.
            assert!(e.out_of_line(1).unwrap());
            assert_eq!(e.row("sessions", 1).unwrap()["agent_session"], "old");
        }
    }
}
