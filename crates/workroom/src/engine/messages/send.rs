//! send_message: a message checked, held or written, and a call that waits for its answer.

use super::*;

impl Engine {
    /// `send_message`: check it, keep it, record it, and give it to the recipient where it can be given.
    /// Gives what to say, and the answer a waiting call took, which is given once the program has it.
    pub(super) fn send_message(
        self: &Arc<Self>,
        caller: &Caller,
        args: &Value,
    ) -> R<(String, Option<Value>)> {
        // A token in it goes no further: not to the database, the record or the other agent. A message comes over
        // the MCP call, not the agent's output, which is where its program's words are taken out of.
        let text = agent::guards::redact(args["text"].as_str().unwrap_or("").trim()).into_owned();
        if text.is_empty() {
            return Err(no(400, "the message has no text"));
        }
        if text.chars().count() > MAX_CHARS {
            return Err(no(
                400,
                format!("a message is at most {MAX_CHARS} characters; say it in fewer"),
            ));
        }
        let needs_reply = args["needs_reply"].as_bool().unwrap_or(false);
        let reply_to = args["reply_to"].as_i64().unwrap_or(0);
        let (may_send, may_receive) = self.may(caller.task_id);
        if !may_send {
            return Err(no(
                403,
                "your agent does not send messages to other agents (its file says messages: receive)",
            ));
        }
        if needs_reply && !may_receive {
            return Err(no(
                400,
                "no agent messages yours (its file says messages: send), so it cannot ask for an answer; say it as a note",
            ));
        }
        // To another project only the person lets it (`crossing.rs`).
        let to = match self.goes(caller, args)? {
            Goes::Item(to) => to,
            Goes::Across => {
                let said = self.ask_across(caller, &text, needs_reply, args)?;
                return Ok((said, None));
            }
        };
        let wait = match &args["wait_seconds"] {
            Value::Null => 0,
            v => v
                .as_i64()
                .filter(|w| (0..=self.wait_most(caller.task_id)).contains(w))
                .ok_or_else(|| {
                    no(
                        400,
                        format!(
                            "wait_seconds is a whole number from 0 to {}",
                            self.wait_most(caller.task_id)
                        ),
                    )
                })?,
        };
        if wait > 0 && !needs_reply {
            return Err(no(
                400,
                "wait_seconds goes with needs_reply: a note has no answer to wait for",
            ));
        }
        if to == caller.task_id {
            return Err(no(400, "that is your own item"));
        }
        if !self.peers(caller.task_id)?.iter().any(|p| p["item"] == to) {
            return Err(no(
                404,
                format!("item {to} is not one you can message: list_peers shows the ones you can"),
            ));
        }
        // Its agent sends nothing (its file says `receive`): it would be started on a question it cannot answer.
        if needs_reply && !self.may(to).0 {
            return Err(no(
                400,
                format!("item {to}'s agent does not send messages (its file says messages: receive), so it cannot answer; send it as a note, without needs_reply"),
            ));
        }
        if reply_to != 0 {
            let answered = self.db(|c| {
                db::one(
                    c,
                    "SELECT id FROM messages WHERE id = ?1 AND to_task = ?2 AND from_task = ?3",
                    params![reply_to, caller.task_id, to],
                )
            })?;
            if answered.is_none() {
                return Err(no(
                    400,
                    format!("message {reply_to} is not one item {to} sent to you"),
                ));
            }
        }
        let (chain, hop) = self.chain_after(caller.turn_id)?;
        let counts = self.db(|c| {
            let (pair, unread) = pair_and_unread(c, caller.task_id, to)?;
            Ok((
                sent_in_turn(c, caller.turn_id)?,
                pair,
                unread,
                sent_already(c, caller.task_id, to, &text, chain, caller.turn_id)?,
            ))
        })?;
        let (this_turn, pair, unread, same) = counts;
        if this_turn >= MAX_PER_TURN {
            return Err(too_many_sent());
        }
        if same {
            return Err(no(409, format!("you sent item {to} this text already")));
        }
        if unread >= MAX_UNREAD {
            return Err(no(
                429,
                format!("item {to} has {MAX_UNREAD} messages waiting already"),
            ));
        }
        // Why it is held, twice: in the sending agent's words (its answer), and in the person's, which the message
        // keeps and the page and the bell show.
        let (told, held_why) =
            match held_words(hop >= MAX_HOPS, pair >= PAIR_LIMIT, caller.task_id, to) {
                Some((agent, person)) => (Some(agent), Some(person)),
                None => (None, None),
            };
        let state = if held_why.is_some() {
            "held"
        } else {
            "waiting"
        };
        // Whether the recipient waits in a call for this answer, asked before the answer is kept: once it is, the
        // call can take it, and stop waiting, at once.
        let for_a_call = reply_to != 0 && lock(&self.awaiting).awaits(to, reply_to);
        let row = json!({"from_task": caller.task_id, "from_turn": caller.turn_id, "from_actor": caller.actor,
            "from_name": caller.name, "to_task": to, "text": text, "needs_reply": needs_reply as i64,
            "reply_to": reply_to, "chain": chain, "hop": hop, "state": state,
            "why": held_why.clone().unwrap_or_default()});
        let (id, ended_since) = self.db(|c| write_message(c, &row))?;
        let chain = if chain == 0 { id } else { chain };
        self.rec(
            &caller.actor,
            "message.send",
            &subject(caller.task_id),
            json!({
                "message": id, "from": {"item": caller.task_id, "turn": caller.turn_id, "name": caller.name},
                "to": {"item": to}, "needs_reply": needs_reply, "reply_to": reply_to, "chain": chain, "hop": hop,
                "state": state, "why": held_why.clone().unwrap_or_default(),
                "text": text, "sha256": ledger::hex::sha256_hex(&text),
            }),
        )
        .map_err(|e| {
            let _ = self.db(|c| db::exec(c, "DELETE FROM messages WHERE id = ?1", params![id]));
            no(500, format!("the message was not sent: the record could not take it ({e})"))
        })?;
        if state != "held" {
            self.maker_wrote(caller.task_id, to);
        }
        let shown = json!({"id": id, "from": caller.task_id,"from_name": caller.name, "to": to, "text": clip(&text, 4000),
            "needs_reply": needs_reply, "reply_to": reply_to, "state": state, "why": held_why.clone().unwrap_or_default()});
        let mut out_event = shown.clone();
        out_event["dir"] = json!("out");
        self.emit(caller.task_id, 0, "message", out_event);
        let mut in_event = shown;
        in_event["dir"] = json!("in");
        self.emit(to, 0, "message", in_event);
        // The recipient ended after it was found among the peers, before the message was written: its messages were
        // closed as it ended, before this one was there. It is closed now, as they were, so that it does not wait for
        // good and the sender hears it.
        if ended_since {
            self.messages_to_ended(to);
            let state = self
                .row("messages", id)
                .map(|m| m["state"].clone())
                .unwrap_or(json!(state));
            return Ok((
                json!({"id": id, "state": state,
                    "said": format!("item {to} ended before it was given your message")})
                .to_string(),
                None,
            ));
        }
        if let Some(why) = held_why {
            let to_title = self.task(to).ok().map(|t| t.title).unwrap_or_default();
            self.notice(notices::Notice {
                key: format!("held-{id}"),
                kind: "held",
                task_id: to,
                room_id: 0,
                title: format!(
                    "A message from {} to “{to_title}” is held for you",
                    caller.name
                ),
                body: why,
            });
            return Ok((
                json!({"id": id, "state": "held", "said": told.unwrap_or_default()}).to_string(),
                None,
            ));
        }
        // A caller that waits for the answer waits from before the message is given: a recipient woken by it can
        // answer at once, and is told its answer goes to the waiting call only when the call waits by then.
        let begun = (wait > 0).then(|| lock(&self.awaiting).begin(caller.task_id, id, to));
        let said = self.deliver_answer(id, for_a_call);
        let state = self
            .row("messages", id)
            .map(|m| m["state"].clone())
            .unwrap_or(json!(state));
        if let Some(begun) = begun {
            // The call stays open for a short answer only; a longer wait is `wait_for`'s, which holds up no other call.
            let short = wait.min(HELD.as_secs() as i64);
            let (answer, mut why) = self.wait_for_reply(caller, id, to, short, begun);
            if wait > short && why.starts_with(NO_ANSWER) {
                why = format!(
                    "no answer yet, after {short} s. Do other work if you have any. To wait for it: wait_for with \
                     {{\"message\": {id}, \"seconds\": {}}}; without that it comes to you by itself, as a message",
                    wait - short
                );
            }
            let told = answer.as_ref().map(|m| self.told_all(&[m]));
            return Ok((
                json!({"id": id, "state": state, "said": said, "waited": why, "reply": told})
                    .to_string(),
                answer,
            ));
        }
        Ok((
            json!({"id": id, "state": state, "said": said}).to_string(),
            None,
        ))
    }

    /// Where what a coordinator says with a start or a sending back stands in the chain of its turn. Refused where that
    /// chain has its length already: such a message would be held for the person.
    pub(in crate::engine) fn lead_chain(&self, turn_id: i64) -> R<(i64, i64)> {
        let (chain, hop) = self.chain_after(turn_id)?;
        if hop >= MAX_HOPS {
            return Err(no(
                429,
                format!("{MAX_HOPS} messages in a row went from agent to agent, each started by the one before, so this is left to the person: tell them"),
            ));
        }
        Ok((chain, hop))
    }

    /// The words of a project's coordinator that start its task `to` again, or send it back (`actions/by_lead.rs`): a
    /// message like any other of its agent's, which waits for the turn that follows. `as_actor` is
    /// [`leads::RESTARTS`] or [`leads::SENDS_BACK`]. The caller writes to the record what was done with it.
    pub(in crate::engine) fn lead_message(
        &self,
        (lead, turn_id): (i64, i64),
        (chain, hop): (i64, i64),
        to: i64,
        text: &str,
        as_actor: &str,
    ) -> R<Value> {
        let name = self.name_on(lead);
        let row = json!({"from_task": lead, "from_turn": turn_id, "from_actor": as_actor, "from_name": name,
            "to_task": to, "text": text, "needs_reply": 0, "reply_to": 0, "chain": chain, "hop": hop,
            "state": "waiting", "why": ""});
        let (id, _) = self.db(|c| write_message(c, &row))?;
        self.maker_wrote(lead, to);
        for (item, dir) in [(lead, "out"), (to, "in")] {
            self.emit(
                item,
                0,
                "message",
                json!({"id": id, "from": lead, "from_name": name, "to": to, "text": clip(text, 4000),
                    "needs_reply": false, "reply_to": 0, "state": "waiting", "why": "", "dir": dir}),
            );
        }
        self.row("messages", id)
    }

    /// The chain a turn is on, when it was given a message, and how far along what it sends is.
    pub(super) fn chain_after(&self, turn_id: i64) -> R<(i64, i64)> {
        let row = self.db(|c| {
            db::one(
                c,
                "SELECT chain, hop FROM message_turns WHERE turn_id = ?1",
                params![turn_id],
            )
        })?;
        Ok(row.map_or((0, 0), |r| {
            (
                r["chain"].as_i64().unwrap_or(0),
                r["hop"].as_i64().unwrap_or(0) + 1,
            )
        }))
    }

    /// `send_message` with `wait_seconds`, and `wait_for` with a message: wait for the recipient's answer to message `id`, and give it to the caller
    /// as the call's result. Comes back sooner when the recipient waits for the person, has ended, or ended its turn
    /// with the message given and no answer, or when the recipient itself waits for an answer from the caller (each
    /// would otherwise wait for the other). Gives the answer, as the agent is told a message, and what ended the
    /// wait, in words. The answer is taken for the call, not yet given: it is given once the program has it
    /// ([`Engine::reply_sent`]).
    pub(super) fn wait_for_reply(
        &self,
        caller: &Caller,
        id: i64,
        to: i64,
        wait: i64,
        begun: Result<(), Vec<(i64, i64)>>,
    ) -> (Option<Value>, String) {
        // The recipient waits for the caller, itself or through others: none may wait for another for good. Begun
        // before the message was given (see the caller).
        if let Err(ring) = begun {
            return (None, not_waited(to, &ring));
        }
        let watch = self.reply_watch(caller, id, to);
        let out = wait_loop(&watch, Duration::from_secs(wait as u64), &PACE);
        lock(&self.awaiting).end(caller.task_id, id);
        // An answer that came as the wait ended is not lost: it waits for the caller's next step or turn.
        if out.0.is_none() {
            if let Some(live) = self
                .running_session(caller.task_id)
                .ok()
                .flatten()
                .and_then(|s| {
                    lock(&self.live)
                        .get(&s["id"].as_i64().unwrap_or(0))
                        .cloned()
                })
            {
                live.went_in(self.steer_messages(&live));
            }
        }
        out
    }

    /// One waiting call's look at the database, for [`wait_loop`].
    fn reply_watch<'a>(&'a self, caller: &'a Caller, id: i64, to: i64) -> ReplyWatch<'a> {
        ReplyWatch {
            engine: self,
            caller,
            id,
            to,
        }
    }

    /// Does this message start an idle recipient? One that asks for an answer, or answers one the recipient sent
    /// that asked.
    pub(super) fn wakes(&self, m: &Value) -> bool {
        // The answer to a request its item waits for (`requests.rs`) is what it waited for, as an answer is.
        // News for a project's coordinator starts it too, until the day's limit made it wait (`leads.rs`).
        if m["needs_reply"] == json!(1)
            || m["from_actor"] == "request:wait"
            || m["from_actor"] == leads::NEWS
            || leads::starts_again(m)
        {
            return true;
        }
        let reply_to = m["reply_to"].as_i64().unwrap_or(0);
        reply_to != 0
            && self.row("messages", reply_to).is_ok_and(|asked| {
                asked["needs_reply"] == json!(1)
                    && asked["from_task"] == m["to_task"]
                    && asked["to_task"] == m["from_task"]
            })
    }
}

/// Whether one item sent another this very text before, in the same chain or the same turn.
pub(super) fn sent_already(
    c: &Connection,
    from: i64,
    to: i64,
    text: &str,
    chain: i64,
    turn: i64,
) -> Result<bool, String> {
    let sql = "SELECT id FROM messages WHERE from_task = ?1 AND to_task = ?2 AND text = ?3 \
               AND (chain = ?4 AND ?4 != 0 OR from_turn = ?5) LIMIT 1";
    Ok(db::one(c, sql, params![from, to, text, chain, turn])?.is_some())
}

/// How many messages one item sent another in the last [`PAIR_WINDOW`], and how many wait or are held for that other.
pub(super) fn pair_and_unread(c: &Connection, from: i64, to: i64) -> Result<(i64, i64), String> {
    let row = db::one(
        c,
        "SELECT (SELECT COUNT(*) FROM messages WHERE from_task = ?1 AND to_task = ?2 AND created_ts >= ?3 AND state != 'dropped') AS pair, \
         (SELECT COUNT(*) FROM messages WHERE to_task = ?2 AND state IN ('waiting', 'held')) AS unread",
        params![from, to, now() - PAIR_WINDOW],
    )?
    .unwrap_or_default();
    let n = |key: &str| row[key].as_i64().unwrap_or(0);
    Ok((n("pair"), n("unread")))
}
