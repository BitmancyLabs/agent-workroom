//! Messages given to their recipients: a wake of an idle agent, a running turn steered, a new turn's prompt, read_messages.

use super::*;

/// Whether a message is the answer to a request between goals (`requests.rs`): what its own item asked for, which no agent
/// can send. An agent's messages name it as `agent:ID`.
fn is_request(m: &Value) -> bool {
    matches!(m["from_actor"].as_str(), Some("request" | "request:wait"))
}

impl Engine {
    /// Give a waiting message to its recipient where it can be given now: into a Claude Code turn that is running,
    /// or by starting the recipient's agent when it is idle and the message wakes it. Otherwise it waits. Says what
    /// happened, in words for the sender.
    pub(in crate::engine) fn deliver(self: &Arc<Self>, id: i64) -> String {
        self.deliver_answer(id, false)
    }

    /// [`Engine::deliver`], for a message that answers one its recipient waited for in a call when it was sent
    /// (`for_a_call`). That call can take it before it is given here, as soon as it is kept: then the sender is told
    /// what it is told when the call still waits, not that it was given already.
    pub(super) fn deliver_answer(self: &Arc<Self>, id: i64, for_a_call: bool) -> String {
        let Ok(m) = self.row("messages", id) else {
            return "the message is gone".into();
        };
        if for_a_call && m["state"] == "delivered" {
            return awaited_words(m["to_task"].as_i64().unwrap_or(0));
        }
        if m["state"] != "waiting" {
            return format!("the message is {}", m["state"].as_str().unwrap_or(""));
        }
        let to = m["to_task"].as_i64().unwrap_or(0);
        if self.row("tasks", to).is_err() {
            return "the item is gone".into();
        }
        if !self.receives(to) && !is_request(&m) {
            return format!("item {to}'s agent takes no messages now; your message waits for an agent there that does");
        }
        if let Ok(Some(s)) = self.running_session(to) {
            let reply_to = m["reply_to"].as_i64().unwrap_or(0);
            let awaited = reply_to != 0 && lock(&self.awaiting).awaits(to, reply_to);
            let live = lock(&self.live)
                .get(&s["id"].as_i64().unwrap_or(0))
                .cloned();
            // The others that wait go into the turn as ever; an answer a call waits for is left to that call.
            let steered = live.map_or(0, |live| live.went_in(self.steer_messages(&live)));
            let given = self
                .row("messages", id)
                .is_ok_and(|m| m["state"] == "delivered");
            // Given since it was read above: the call may have taken it meanwhile, and then it waits no more.
            if awaited || (for_a_call && given) {
                return awaited_words(to);
            }
            if steered > 0 && given {
                return format!("given to item {to}'s agent in the turn it is working on now");
            }
            if self.paused_at_work(to).is_some() {
                return paused_words(to);
            }
            return if self.wakes(&m) {
                format!("item {to}'s agent is working; your message starts its next turn when this one ends")
            } else {
                format!("item {to}'s agent is working; it is given your message at its next turn")
            };
        }
        if !self.wakes(&m) {
            return format!("item {to}'s agent is given your message at its next turn, or when it reads its messages");
        }
        let in_line = || {
            if self.paused_in_line(to).is_some() {
                return paused_words(to);
            }
            if let Some(kept) = self.kept_in_line(to) {
                return format!(
                    "item {to} waits in line: the person keeps the rest of its account's plan for themselves; its agent \
                     starts by itself {}, and is given your message then. That is no error: do not send it again",
                    kept.starts()
                );
            }
            format!(
                "item {to} waits in line for room on its account or on the machine, or for a usage limit to reset; its agent \
                 starts by itself then, and is given your message. That is no error: do not send it again"
            )
        };
        if self.in_line(to) {
            return in_line();
        }
        match self.wake(to, false) {
            Ok(turn_line::IN_LINE) => in_line(),
            Ok(_) => format!("item {to}'s agent was idle and has started on your message"),
            Err(why) => format!("{why}; your message waits for its next turn"),
        }
    }

    /// Start a turn of the recipient's agent with every message that waits for it, when one of them wakes it and
    /// nothing holds the item. The messages are taken before the turn starts, so the turn's own start does not give
    /// them twice; the turn takes them, and their chain, as it is made ([`composer::Extra::woken`]); they are put
    /// back when it does not start, or waits in line for room ([`turn_line::IN_LINE`] in place of the turn's id).
    /// `from_line`: its place in that line has come, and it keeps it when a restart holds it back ([`restart::HELD`]).
    pub(in crate::engine) fn wake(
        self: &Arc<Self>,
        task_id: i64,
        from_line: bool,
    ) -> Result<i64, String> {
        let task = self.row("tasks", task_id).map_err(|e| e.text)?;
        if task["state"] == TaskState::New {
            return Err(format!("item {task_id} has not been started"));
        }
        if self.ended(&task) {
            return Err(format!("item {task_id} has ended"));
        }
        // That turn is given them: another one now would take its place, and what it was asked would be lost.
        if self.whole_waits(task_id) {
            return Err(format!("item {task_id}'s last turn was cut before its agent had begun, and starts by itself"));
        }
        // The next start wakes it (`flow_recover_waiting`).
        if self.starts_no_turns() {
            // Its place in line is kept.
            if from_line {
                return Ok(restart::HELD);
            }
            return Err(
                "Workroom is about to restart, and starts no agent until it has".to_string(),
            );
        }
        // The end of what follows its turn gives it its messages (`messages_after_turn`).
        if self.turn_to_follow(task_id) {
            return Err(format!("item {task_id}'s turn has not come to its end yet"));
        }
        // Read again, as it is at rest: its workflow may have asked the person since.
        let Ok(task) = self.row_at_rest(task_id) else {
            return Err(format!("item {task_id}'s workflow is acting on it"));
        };
        if !actions::Flow::of(&task).waiting_for_person().is_empty() {
            return Err(format!("item {task_id} waits for the person"));
        }
        // Its messages are given once it has gone on.
        if task_facts::waits_for_room(&task) {
            return Err(format!("item {task_id} waits for room in its workflow"));
        }
        // Where its project stands as news starts a coordinator, also one that waited in line: read before the news is.
        let look = self.lead_look(task_id);
        let waiting = self.given_now(task_id);
        if waiting.is_empty() && !self.receives(task_id) {
            return Err(format!("item {task_id}'s agent takes no messages now"));
        }
        if !waiting.iter().any(|m| self.wakes(m)) {
            return Err("nothing that wakes it waits".into());
        }
        let news = waiting.iter().find(|m| m["from_actor"] == leads::NEWS);
        let look = look.zip(news);
        let given = self.take_all(&waiting);
        if given.is_empty() {
            return Err("its messages were given meanwhile".into());
        }
        // The turn takes the messages' chain on as it is made, before it can run: a message its agent sends at once
        // must find it, or it would start a new chain and the hop limit would never hold.
        let extra = composer::Extra {
            messages: self.told_all(&given),
            woken: given.iter().map(|m| (*m).clone()).collect(),
            from_line,
            ..Default::default()
        };
        let woken_back = extra.woken_back.clone();
        let first = self.waking_message(&given)["id"].as_i64().unwrap_or(0);
        let text = self.started_by(&given);
        let started = self.author_session(task_id).and_then(|s| {
            acting::with_principal(&format!("message:{first}"), || {
                self.begin_turn_with(s["id"].as_i64().unwrap_or(0), &text, "workroom", extra)
            })
        });
        if matches!(started, Ok(turn_line::IN_LINE | restart::HELD) | Err(_)) {
            crate::test_hooks::wait(test_hook!("WORKROOM_TEST_WAKE_ENDS_HOLD"));
            self.save_untaken_unless_back(&given, &woken_back);
            // News whose start was refused is held, whoever asked for the start: the line, the end of a turn or the news.
            if let (Err(_), Some((_, message))) = (&started, &look) {
                self.lead_was_refused(task_id, message["id"].as_i64().unwrap_or(0), from_line);
            }
        } else if let Some((look, message)) = look {
            self.lead_woke(task_id, &look, message);
        }
        if let Err(e) = &started {
            self.consent_look_again(&e.text);
        }
        match started {
            Ok(turn) => Ok(turn),
            Err(e) => Err(format!(
                "item {task_id}'s agent could not be started: {}",
                e.text
            )),
        }
    }

    /// The oldest message in `given` that wakes its recipient, so a turn's principal names what started it rather than a
    /// non-waking message that waited ahead of it.
    pub(super) fn waking_message<'a>(&self, given: &'a [&'a Value]) -> &'a Value {
        given
            .iter()
            .copied()
            .find(|m| self.wakes(m))
            .unwrap_or(given[0])
    }

    /// What a turn that messages started is asked, in the conversation: which messages, and who sent them.
    fn started_by(&self, given: &[&Value]) -> String {
        let senders: Vec<String> = given
            .iter()
            .map(|m| {
                if leads::is_news(m) {
                    return "Workroom, with news of the project".to_string();
                }
                if m["crossing"] != json!(0) {
                    let project = self.project_it_came_from(m);
                    return format!("an agent of another project, “{}”", in_header(&project, ""));
                }
                format!(
                    "{} (item {})",
                    m["from_name"].as_str().unwrap_or(""),
                    m["from_task"]
                )
            })
            .collect();
        format!(
            "Started by {} from {}.",
            if given.len() == 1 {
                format!("message {}", given[0]["id"].as_i64().unwrap_or(0))
            } else {
                format!("{} messages", given.len())
            },
            senders.join(", ")
        )
    }

    /// Put messages taken for a turn that did not start back to wait, unless the line already put them back.
    pub(in crate::engine) fn save_untaken_unless_back(&self, given: &[&Value], back: &AtomicBool) {
        if !back.load(Ordering::SeqCst) {
            self.save_untaken_back(given);
        }
    }

    /// Put messages taken for a turn that did not start back to wait.
    fn save_untaken_back(&self, given: &[&Value]) {
        for m in given {
            let id = m["id"].as_i64().unwrap_or(0);
            self.save_once(&format!("that message {id} waits again"), |c| {
                untaken_back(c, id).map(|_| ())
            });
        }
    }

    /// The messages that wait for an item, oldest first. One from another project waits on, given to nobody, while its two
    /// ends are not in one organization: a project may have moved since the person allowed it, or asked for an answer. That
    /// no answer comes is said all the same.
    pub(in crate::engine) fn waiting_for(&self, task_id: i64) -> Vec<Value> {
        let mut waiting = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT * FROM messages WHERE to_task = ?1 AND state = 'waiting' ORDER BY id",
                    params![task_id],
                )
            })
            .unwrap_or_default();
        waiting.retain(|m| {
            let from = m["from_task"].as_i64().unwrap_or(0);
            let answers = is_request(m) && m["text"] != json!(requests::no_answer(from));
            m["crossing"] == json!(0) && !answers || self.same_org(from, task_id).unwrap_or(false)
        });
        waiting
    }

    /// Of the messages that wait for an item, those its agent is given: all where it is messaged, else only the answers
    /// to its own requests, whatever it says about other agents' messages.
    fn given_now(&self, task_id: i64) -> Vec<Value> {
        let mut waiting = self.waiting_for(task_id);
        if !self.receives(task_id) {
            waiting.retain(is_request);
        }
        waiting
    }

    /// Whether a message that waits for the item starts its agent, once nothing keeps it (`wake`).
    pub(in crate::engine) fn message_wakes(&self, task_id: i64) -> bool {
        self.given_now(task_id).iter().any(|m| self.wakes(m))
    }

    /// Several messages as one text for an agent.
    pub(super) fn told_all(&self, messages: &[&Value]) -> String {
        let ids: Vec<i64> = messages.iter().filter_map(|m| m["id"].as_i64()).collect();
        messages
            .iter()
            .map(|m| {
                if m["crossing"] != json!(0) {
                    return self.told_across(m);
                }
                if leads::is_news(m) {
                    let mut news = (*m).clone();
                    news["text"] = json!(self.news_told(m, &ids));
                    return told(&news, "");
                }
                let title = self
                    .row("tasks", m["from_task"].as_i64().unwrap_or(0))
                    .map(|t| t["title"].as_str().unwrap_or("").to_string())
                    .unwrap_or_default();
                told(m, &title)
            })
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// Messages were given to a turn: they are marked so, in the record, and the turn takes their chain on.
    pub(super) fn given(&self, task_id: i64, turn_id: i64, messages: &[&Value], how: &str) {
        self.taken_by_turn(turn_id, messages);
        for m in messages {
            self.told_given(task_id, turn_id, m, how);
        }
    }

    /// Take a waiting message to give it. False when it waits no more: another giving, or the person, was first.
    pub(super) fn take(&self, m: &Value) -> R<bool> {
        let taken = self.db(|c| {
            db::exec(
                c,
                "UPDATE messages SET state = 'delivered', delivered_ts = ?1 WHERE id = ?2 AND state = 'waiting'",
                params![now(), m["id"].as_i64().unwrap_or(0)],
            )
        })?;
        Ok(taken == 1)
    }

    /// Those of `waiting` that could be taken ([`Engine::take`]).
    fn take_all<'a>(&self, waiting: &'a [Value]) -> Vec<&'a Value> {
        waiting
            .iter()
            .filter(|m| self.take(m).unwrap_or(false))
            .collect()
    }

    /// Messages are the turn's: marked given to it, and the turn takes their chain on (the furthest hop). Nothing is
    /// said of it yet.
    fn taken_by_turn(&self, turn_id: i64, messages: &[&Value]) {
        for m in messages {
            let id = m["id"].as_i64().unwrap_or(0);
            let (chain, hop) = (
                m["chain"].as_i64().unwrap_or(0),
                m["hop"].as_i64().unwrap_or(0),
            );
            self.save_once(
                &format!("that message {id} was given to turn {turn_id}"),
                |c| {
                    db::exec(
                        c,
                        "UPDATE messages SET state = 'delivered', delivered_turn = ?1, delivered_ts = ?2 WHERE id = ?3",
                        params![turn_id, now(), id],
                    )?;
                    db::exec(
                        c,
                        "INSERT INTO message_turns (turn_id, chain, hop) VALUES (?1, ?2, ?3) \
                         ON CONFLICT (turn_id) DO UPDATE SET chain = excluded.chain, hop = excluded.hop \
                         WHERE excluded.hop >= message_turns.hop",
                        params![turn_id, chain, hop],
                    )
                    .map(|_| ())
                },
            );
        }
    }

    /// A message given to a turn, in the record and on both items' pages.
    fn told_given(&self, task_id: i64, turn_id: i64, m: &Value, how: &str) {
        let id = m["id"].as_i64().unwrap_or(0);
        self.note(
            task_id,
            "workroom",
            "message.deliver",
            json!({"message": id, "turn": turn_id, "how": how}),
        );
        self.tell_state(
            task_id,
            m,
            json!({"id": id, "state": "delivered", "how": how}),
        );
    }

    /// The messages a turn that is being made is given: those a wake took for it ([`composer::Extra::woken`]), then
    /// those that wait for the item, told before what started the turn. They are the turn's, chain and hop included,
    /// before it can run. That they were given is said by [`Engine::messages_told`] once the turn has started; if it
    /// does not start, [`Engine::messages_back`] puts them back to wait.
    pub(in crate::engine) fn messages_for_turn(
        &self,
        task_id: i64,
        turn_id: i64,
        extra: &mut composer::Extra,
    ) -> Vec<(Value, &'static str)> {
        let mut handed: Vec<(Value, &'static str)> = std::mem::take(&mut extra.woken)
            .into_iter()
            .map(|m| (m, "wake"))
            .collect();
        if let Some((told, waiting)) = self.messages_at_turn_start(task_id) {
            extra.messages = if extra.messages.is_empty() {
                told
            } else {
                format!("{}\n\n{told}", extra.messages)
            };
            handed.extend(waiting.into_iter().map(|m| (m, "turn_start")));
        }
        if let Some(told) = self.not_allowed_for_turn(task_id, turn_id) {
            extra.messages = if extra.messages.is_empty() {
                told
            } else {
                format!("{told}\n\n{}", extra.messages)
            };
        }
        let all: Vec<&Value> = handed.iter().map(|(m, _)| m).collect();
        self.taken_by_turn(turn_id, &all);
        handed
    }

    /// The turn [`Engine::messages_for_turn`] gave messages to has started: each giving is in the record.
    pub(in crate::engine) fn messages_told(
        &self,
        task_id: i64,
        turn_id: i64,
        handed: &[(Value, &'static str)],
    ) {
        for (m, how) in handed {
            self.told_given(task_id, turn_id, m, how);
        }
    }

    /// The turn [`Engine::messages_for_turn`] gave messages to did not start: they wait again, for the next turn,
    /// and the turn's chain is gone with it. Nothing was said of them.
    pub(in crate::engine) fn messages_back(&self, turn_id: i64) {
        self.save_once(
            &format!("that messages for turn {turn_id} wait again"),
            |c| cut_before::messages_back_in(c, turn_id, &[]),
        );
    }

    /// Give the messages that wait for a running Claude Code turn to it, as a person's message is given: it reads
    /// them in once its tool calls end. Returns how many went in.
    pub(in crate::engine) fn steer_messages(&self, live: &Live) -> usize {
        self.steer_messages_until(live, None)
    }

    /// The same for those that came up to the second `until`. None goes in before the turn's conversation has a name: a turn
    /// that is cut then starts again whole, with what it was started with (`cut_before.rs`).
    pub(in crate::engine) fn steer_messages_until(&self, live: &Live, until: Option<i64>) -> usize {
        let Some(ctx) = lock(&live.steerable).clone() else {
            return 0;
        };
        if ctx.resume.is_empty() && self.is_unnamed(ctx.sid) {
            return 0;
        }
        // A turn that is let finish while its agent is paused gets nothing new from another agent.
        if self.paused_at_work(ctx.task_id).is_some() {
            return 0;
        }
        // An answer a call of this turn waits for goes to that call, not into the turn.
        let waiting: Vec<Value> = {
            let awaiting = lock(&self.awaiting);
            self.given_now(ctx.task_id)
                .into_iter()
                .filter(|m| until.is_none_or(|ts| m["created_ts"].as_i64() <= Some(ts)))
                .filter(|m| !awaiting.awaits(ctx.task_id, m["reply_to"].as_i64().unwrap_or(0)))
                .collect()
        };
        let given = self.take_all(&waiting);
        if given.is_empty() {
            return 0;
        }
        let text = self.told_all(&given);
        let message = json!({"type": "user", "message": {"role": "user", "content": [{"type": "text", "text": text}]},
            "parent_tool_use_id": null});
        if let Err(why) = self.send(live, &ctx, &message) {
            // The turn is ending: the messages wait for the next one.
            for m in &given {
                let id = m["id"].as_i64().unwrap_or(0);
                self.save_once(&format!("that steered message {id} waits again"), |c| {
                    db::exec(
                        c,
                        "UPDATE messages SET state = 'waiting', delivered_ts = 0 WHERE id = ?1",
                        params![id],
                    )
                    .map(|_| ())
                });
            }
            eprintln!("workroom: a message could not go into the running turn: {why}");
            return 0;
        }
        self.given(ctx.task_id, ctx.turn_id, &given, "steer");
        given.len()
    }

    /// At the start of any turn: the messages that wait for the item are taken, to be told to its agent before
    /// what started the turn. Gives the text to put first and the messages, when there are any.
    fn messages_at_turn_start(&self, task_id: i64) -> Option<(String, Vec<Value>)> {
        let waiting = self.given_now(task_id);
        let given = self.take_all(&waiting);
        if given.is_empty() {
            return None;
        }
        let news = given.iter().all(|m| leads::is_news(m));
        let text = format!(
            "{}\n\n{}",
            if news {
                "Workroom had news of the project you coordinate while you were not working:"
            } else {
                "Other agents sent you messages while you were not working:"
            },
            self.told_all(&given)
        );
        Some((text, given.into_iter().cloned().collect()))
    }

    /// `read_messages`: every message that waits for the caller's item, given now.
    pub(super) fn read_messages(&self, caller: &Caller) -> R<String> {
        let waiting = self.given_now(caller.task_id);
        if waiting.is_empty() && !self.receives(caller.task_id) {
            return Ok(
                "No agent messages yours (its file says messages: send); none are given to it."
                    .into(),
            );
        }
        let mut given = Vec::new();
        let mut failed = None;
        for m in &waiting {
            match self.take(m) {
                Ok(true) => given.push(m),
                Ok(false) => {}
                Err(why) => failed = Some(why),
            }
        }
        // What was taken is told, also when another could not be: that one still waits, and is given later.
        if given.is_empty() {
            return failed.map_or_else(|| Ok("No messages wait for you.".into()), Err);
        }
        if let Some(why) = failed {
            eprintln!(
                "workroom: a message could not be read and waits on: {}",
                why.text
            );
        }
        self.given(caller.task_id, caller.turn_id, &given, "read");
        Ok(self.told_all(&given))
    }

    /// After a turn has ended on an item: a message that waits and wakes it starts its next turn, when nothing else
    /// started one.
    pub(in crate::engine) fn messages_after_turn(self: &Arc<Self>, task_id: i64) {
        if !matches!(self.running_session(task_id), Ok(None)) || self.in_line(task_id) {
            return;
        }
        if !self.receives(task_id) {
            // News kept as new across a restart while messaging is off must be held, or `leads_tick` never sees it
            // once messaging comes back.
            self.lead_hold_waiting(task_id);
        }
        let waiting = self.given_now(task_id);
        // News for a project's coordinator goes through its own look first (`leads.rs`): the check that something
        // changed since it last looked, and the day's limit. Any other message that wakes it takes the news along.
        if waiting
            .iter()
            .any(|m| self.wakes(m) && m["from_actor"] != leads::NEWS)
        {
            if let Err(why) = self.wake(task_id, false) {
                eprintln!("workroom: messages for item {task_id} wait: {why}");
            }
        } else if waiting.iter().any(|m| m["from_actor"] == leads::NEWS) {
            if let Some(p) = self.lead_project(task_id) {
                self.lead_soon(p["id"].as_i64().unwrap_or(0));
            }
        }
    }
}
