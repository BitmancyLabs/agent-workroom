//! The person's side of a message to another project (`crossing.rs`): the card's facts, Allow, and Don't allow.
//!
//! Where it goes is Workroom's best guess, made anew each time the card is read, and nothing is guessed that is not
//! plain: one project of that name, and in it its coordinator, or else its one open task. The person's Allow names both,
//! and everything that may stand in the way is looked at again then, at both ends. Only the row of the ask, with the
//! words it was made with, becomes the message.
//!
//! Area: Team.

use super::*;

/// The ask as it waits, or why there is nothing to decide any more.
fn still_open(ask: &Value) -> R<()> {
    let was = match ask["state"].as_str().unwrap_or("") {
        "open" => return Ok(()),
        "allowed" => "was allowed already",
        "refused" => "was not allowed, already",
        _ => "was closed: its task was discarded",
    };
    Err(conflict(format!("this message {was}")))
}

/// Words of a name for looking it up in what an agent wrote: small letters, one space between them and around.
fn words(text: &str) -> String {
    let split = text.split(|c: char| !c.is_alphanumeric());
    let words: Vec<String> = split
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    format!(" {} ", words.join(" "))
}

/// The one project an agent's words can only mean: the one of that very name, else the one whose whole name is among the
/// words. None when there is none, or more than one.
fn meant(named: &str, projects: &[(i64, &str)]) -> Option<i64> {
    let the_one = |which: &dyn Fn(&str) -> bool| -> Vec<i64> {
        let all = projects.iter().filter(|(_, name)| which(name));
        all.map(|(id, _)| *id).collect()
    };
    let exact = the_one(&|name| plain(name) == plain(named));
    let said = words(named);
    let found = if exact.is_empty() {
        the_one(&|name| !words(name).trim().is_empty() && said.contains(&words(name)))
    } else {
        exact
    };
    match found[..] {
        [id] => Some(id),
        _ => None,
    }
}

impl Engine {
    /// Why the agent that asked may not send this now, whatever the destination: in the person's words.
    fn cannot_send(&self, ask: &Value) -> Option<String> {
        let from = ask["from_task"].as_i64().unwrap_or(0);
        let (send, receive) = self.may(from);
        let why = if let Some(why) = self.kept_in(from) {
            why
        } else if !send {
            "its agent does not send messages (its file says so)"
        } else if ask["needs_reply"] == json!(1) && !receive {
            "it asks for an answer, and no agent messages its agent (its file says so)"
        } else {
            return None;
        };
        Some(format!("No message goes from that task: {why}."))
    }

    /// Why the task `to` cannot be given this ask of the task `from`. Its limits are looked at as the sender's are
    /// ([`Engine::cannot_send`]): both ends are of one organization, but each project may be in a workspace of its own.
    fn cannot_take(
        &self,
        around: &Around,
        from: &Value,
        to: &Value,
        needs_reply: bool,
    ) -> Option<&'static str> {
        let id = |t: &Value| t["id"].as_i64().unwrap_or(0);
        let (a, b) = (id(from), id(to));
        let Some(home) = around.home(to).filter(|_| !self.is_side(b)) else {
            return Some("it is a quick chat or a side question");
        };
        // Where they are now, and where they were made: what a task of one organization knows stays there.
        if around.at.of_task(a) != around.at.of_task(b)
            || self.org_of_task(a) != self.org_of_task(b)
        {
            return Some("it is in another organization, or was made in one");
        }
        if around.home(from) == Some(home) {
            return Some("it is in the project the message comes from");
        }
        if let Some(why) = around.closed(home) {
            return Some(why);
        }
        if self.ended(to) {
            return Some("it has ended");
        }
        if to["archived_ts"].as_i64().unwrap_or(0) > 0 {
            return Some("it is archived");
        }
        if self.is_part(b) || self.is_unkept_attempt(b) {
            return Some(
                "it is one of several attempts at the same work, or a part of another task",
            );
        }
        if let Some(why) = self.kept_by_a_limit(b) {
            return Some(why);
        }
        let (send, receive) = self.may(b);
        if !receive {
            return Some("its agent is not messaged (its file says so)");
        }
        (needs_reply && !send)
            .then_some("its agent sends no messages, so it cannot answer (its file says so)")
    }

    /// The messages that wait for the person's yes to go to another project, oldest first: each with where it can go
    /// (`to`: the other projects of its organization, each with the tasks that can be given it), where Workroom thinks
    /// it goes, and what the person should know before they allow it.
    pub(in crate::engine) fn open_crossings(&self) -> Vec<Value> {
        let rows = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT c.id, c.uid, c.from_task, c.from_name, c.project_named, c.text, c.needs_reply, c.reply_to, \
                     c.hop, c.ts, t.title AS from_title \
                     FROM crossings c LEFT JOIN tasks t ON t.id = c.from_task WHERE c.state = 'open' ORDER BY c.id",
                    [],
                )
            })
            .unwrap_or_default();
        if rows.is_empty() {
            return rows;
        }
        let read = self.around().and_then(|around| {
            let tasks = self.db(|c| {
                db::rows(
                    c,
                    "SELECT * FROM seen_tasks WHERE state NOT IN ('merged', 'done', 'discarded') AND archived_ts = 0 ORDER BY id",
                    [],
                )
            })?;
            Ok((around, tasks))
        });
        rows.into_iter()
            .map(|mut ask| {
                let filled = match &read {
                    Ok((around, tasks)) => self.fill_card(&mut ask, around, tasks),
                    Err(e) => Err(no(e.status, e.text.clone())),
                };
                if let Err(e) = filled {
                    ask["why"] = json!(format!("Where it can go could not be read: {}.", e.text));
                    ask["to"] = json!([]);
                }
                ask
            })
            .collect()
    }

    /// What the card says of one ask beside its words.
    fn fill_card(&self, ask: &mut Value, around: &Around, tasks: &[Value]) -> R<()> {
        let from = self.row("tasks", ask["from_task"].as_i64().unwrap_or(0))?;
        let me = ask["from_task"].as_i64().unwrap_or(0);
        let needs_reply = ask["needs_reply"] == json!(1);
        let home = around.home(&from);
        let org = around.at.of_task(me);
        let mut others: Vec<i64> = around.projects.keys().copied().collect();
        others.retain(|p| Some(*p) != home && org.is_some() && around.at.of_project(*p) == org);
        others.sort_unstable();
        let mut open: HashMap<i64, Vec<Value>> = HashMap::new();
        for t in tasks {
            let Some(p) = around.home(t).filter(|p| others.contains(p)) else {
                continue;
            };
            if self.cannot_take(around, &from, t, needs_reply).is_none() {
                let lead = t["lead_of"].as_i64().unwrap_or(0) != 0;
                open.entry(p)
                    .or_default()
                    .push(json!({"id": t["id"], "title": t["title"], "lead": lead}));
            }
        }
        let to: Vec<Value> = others
            .iter()
            .map(|p| {
                let tasks = open.remove(p).unwrap_or_default();
                let why = match around.closed(*p) {
                    Some(why) => why,
                    None if tasks.is_empty() => "none of its open tasks can be given this message",
                    None => "",
                };
                json!({"project": p, "name": around.name(*p), "why": why, "tasks": tasks})
            })
            .collect();
        // Where it goes, as far as that is plain.
        let reply_to = ask["reply_to"].as_i64().unwrap_or(0);
        let (mut project, mut task, mut hint) = (0, 0, String::new());
        if reply_to != 0 {
            let asker = self
                .row("messages", reply_to)
                .and_then(|m| self.row("tasks", m["from_task"].as_i64().unwrap_or(0)))?;
            match self.cannot_take(around, &from, &asker, needs_reply) {
                None => {
                    project = around.home(&asker).unwrap_or(0);
                    task = asker["id"].as_i64().unwrap_or(0);
                }
                Some(why) => {
                    hint = format!("The task it answers cannot be given it: {why}.");
                }
            }
        } else {
            let names: Vec<(i64, &str)> = others.iter().map(|p| (*p, around.name(*p))).collect();
            let named = ask["project_named"].as_str().unwrap_or("");
            project = meant(named, &names).unwrap_or(0);
            let there = to.iter().find(|t| t["project"] == json!(project));
            let tasks = there.and_then(|t| t["tasks"].as_array());
            let tasks = tasks.map_or(&[][..], Vec::as_slice);
            task = match tasks {
                [only] => only["id"].as_i64().unwrap_or(0),
                all => all
                    .iter()
                    .find(|t| t["lead"] == json!(true))
                    .map_or(0, |t| t["id"].as_i64().unwrap_or(0)),
            };
        }
        if ask["hop"].as_i64().unwrap_or(0) >= MAX_HOPS {
            hint = format!(
                "{MAX_HOPS} messages in a row went from agent to agent before this one, each started by the one \
                 before. {hint}"
            );
        }
        ask["from_project"] = json!(home.unwrap_or(0));
        ask["from_project_name"] = json!(home.map_or("", |p| around.name(p)));
        ask["from_ended"] = json!(self.ended(&from));
        ask["needs_reply"] = json!(needs_reply);
        ask["why"] = json!(self.cannot_send(ask).unwrap_or_default());
        ask["hint"] = json!(hint.trim());
        ask["project_id"] = json!(project);
        ask["to_task"] = json!(task);
        ask["to"] = json!(to);
        Ok(())
    }

    /// The person allows one message to go to the task they picked: it becomes a message, and is given as any is.
    pub fn allow_crossing(self: &Arc<Self>, id: i64, body: &Value) -> R<Value> {
        let picked = |key: &str| body[key].as_i64().filter(|n| *n != 0);
        let (Some(project), Some(to)) = (picked("project_id"), picked("task")) else {
            return Err(no(
                400,
                "pick the project and the task whose agent is given the message",
            ));
        };
        let (m, ended) = self.cross(id, project, to)?;
        let (message, from) = (
            m["id"].as_i64().unwrap_or(0),
            m["from_task"].as_i64().unwrap_or(0),
        );
        self.asked_settled(id, from);
        self.maker_wrote(from, to);
        for (item, dir) in [(from, "out"), (to, "in")] {
            let mut shown = json!({"id": message, "from": from, "from_name": m["from_name"], "to": to,
                "text": clip(m["text"].as_str().unwrap_or(""), 4000), "needs_reply": m["needs_reply"] == json!(1),
                "reply_to": m["reply_to"], "state": "waiting", "why": ""});
            shown["dir"] = json!(dir);
            self.emit(item, 0, "message", shown);
        }
        let said = if ended {
            self.messages_to_ended(to);
            format!("item {to} ended before it was given the message")
        } else {
            self.deliver(message)
        };
        let state = self.row("messages", message)?["state"].clone();
        Ok(json!({"ok": true, "message": message, "state": state, "said": said}))
    }

    /// Look at everything again, write the person's yes, and make the message: all under one hold, so that a second press
    /// finds the ask decided. Gives the message, and whether its task has ended meanwhile.
    fn cross(&self, id: i64, project: i64, to: i64) -> R<(Value, bool)> {
        let _one = lock(&ONE_ASK);
        let ask = self.row("crossings", id)?;
        still_open(&ask)?;
        let number = |key: &str| ask[key].as_i64().unwrap_or(0);
        let from = number("from_task");
        let around = self.around()?;
        if let Some(why) = self.cannot_send(&ask) {
            return Err(conflict(why));
        }
        let task = self.row("tasks", to).map_err(named_in_body)?;
        let sender = self.row("tasks", from)?;
        let needs_reply = ask["needs_reply"] == json!(1);
        if let Some(why) = self.cannot_take(&around, &sender, &task, needs_reply) {
            return Err(conflict(format!(
                "task {to} cannot be given this message: {why}"
            )));
        }
        if around.home(&task) != Some(project) {
            return Err(conflict(format!(
                "task {to} is not in the project you picked"
            )));
        }
        let (pair, unread) = self.db(|c| pair_and_unread(c, from, to))?;
        if unread >= MAX_UNREAD {
            return Err(no(
                429,
                format!("task {to} has {MAX_UNREAD} messages waiting already"),
            ));
        }
        // Past the limits a message between two items is held for the person, whose Release starts its chain again. This
        // one is before them already: their yes is that release.
        let (chain, hop) = if number("hop") >= MAX_HOPS || pair >= PAIR_LIMIT {
            (0, 0)
        } else {
            (number("chain"), number("hop"))
        };
        // Sent somewhere else than to who asked, it is no answer there.
        let answered = number("reply_to");
        let answers = answered != 0
            && self
                .row("messages", answered)
                .is_ok_and(|m| m["from_task"] == json!(to));
        let reply_to = if answers { answered } else { 0 };
        let text = ask["text"].as_str().unwrap_or("");
        let sha = ledger::hex::sha256_hex(text);
        let not_sent = |e: String| {
            no(
                500,
                format!("the message was not sent: the record could not take it ({e})"),
            )
        };
        self.rec(
            "person",
            "message.allow",
            &subject(from),
            json!({"ask": id, "from": from, "to": {"project": project, "item": to}, "sha256": sha}),
        )
        .map_err(not_sent)?;
        // Held until the record has it: nothing gives a held message, also where Workroom stops here.
        let row = json!({"from_task": from, "from_turn": ask["from_turn"], "from_actor": ask["from_actor"],
            "from_name": ask["from_name"], "to_task": to, "text": text, "needs_reply": ask["needs_reply"],
            "reply_to": reply_to, "chain": chain, "hop": hop, "crossing": id, "state": "held",
            "why": "You allowed it, and Workroom stopped before it was sent: let it go or drop it."});
        let (message, ended) = self.db(|c| {
            let all = c.unchecked_transaction().map_err(|e| e.to_string())?;
            let made = write_message(c, &row)?;
            db::exec(
                c,
                "UPDATE crossings SET state = 'allowed', message = ?1, decided_ts = ?2, person_id = ?3, from_project = ?4 WHERE id = ?5",
                params![made.0, now(), people::at_hand(), around.home(&sender).unwrap_or(0), id],
            )?;
            all.commit().map_err(|e| e.to_string())?;
            Ok(made)
        })?;
        let sent = self.rec(
            ask["from_actor"].as_str().unwrap_or(""),
            "message.send",
            &subject(from),
            json!({"message": message, "ask": id, "from": {"item": from, "turn": ask["from_turn"], "name": ask["from_name"]},
                "to": {"item": to}, "needs_reply": needs_reply, "reply_to": reply_to,
                "chain": if chain == 0 { message } else { chain }, "hop": hop, "state": "waiting", "why": "",
                "text": text, "sha256": sha}),
        );
        if let Err(e) = sent {
            self.db(|c| {
                let all = c.unchecked_transaction().map_err(|e| e.to_string())?;
                db::exec(c, "DELETE FROM messages WHERE id = ?1", params![message])?;
                db::exec(
                    c,
                    "UPDATE crossings SET state = 'open', message = 0, decided_ts = 0, person_id = '' WHERE id = ?1",
                    params![id],
                )?;
                all.commit().map_err(|e| e.to_string())
            })?;
            return Err(not_sent(e));
        }
        self.db(|c| {
            db::exec(
                c,
                "UPDATE messages SET state = 'waiting', why = '' WHERE id = ?1 AND state = 'held'",
                params![message],
            )
        })?;
        Ok((self.row("messages", message)?, ended))
    }

    /// The person does not allow it: nobody gets it, and the agent that wrote it is told at its next turn.
    pub fn refuse_crossing(&self, id: i64) -> R<Value> {
        let from = {
            let _one = lock(&ONE_ASK);
            let ask = self.row("crossings", id)?;
            still_open(&ask)?;
            let from = ask["from_task"].as_i64().unwrap_or(0);
            self.rec(
                "person",
                "message.refuse",
                &subject(from),
                json!({"ask": id, "from": from}),
            )
            .map_err(|e| {
                no(
                    500,
                    format!("nothing was decided: the record could not take it ({e})"),
                )
            })?;
            self.settle_ask(id, "refused")?;
            from
        };
        self.asked_settled(id, from);
        Ok(json!({"ok": true}))
    }

    /// The asks of a task that was discarded are closed, in the record as Workroom's.
    pub(super) fn close_asks(&self, task_id: i64) {
        let open = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT c.id FROM crossings c JOIN tasks t ON t.id = c.from_task \
                     WHERE c.from_task = ?1 AND c.state = 'open' AND t.state = 'discarded' ORDER BY c.id",
                    params![task_id],
                )
            })
            .unwrap_or_default();
        for ask in open {
            let id = ask["id"].as_i64().unwrap_or(0);
            let closed = {
                let _one = lock(&ONE_ASK);
                self.settle_ask(id, "closed")
            };
            if closed.unwrap_or(0) == 0 {
                continue;
            }
            self.happened(
                "workroom",
                "message.ask_close",
                &subject(task_id),
                json!({"ask": id, "why": "its task was discarded"}),
            );
            self.asked_settled(id, task_id);
        }
    }

    fn settle_ask(&self, id: i64, state: &str) -> R<usize> {
        self.db(|c| {
            db::exec(
                c,
                "UPDATE crossings SET state = ?1, decided_ts = ?2, person_id = ?3 WHERE id = ?4 AND state = 'open'",
                params![state, now(), people::at_hand(), id],
            )
        })
    }

    /// The pages hear that an ask waits no more, and what the bell told of it is read.
    fn asked_settled(&self, id: i64, from: i64) {
        self.read_settled_notices(from);
        self.emit(0, 0, "state", json!({"crossing": id}));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_is_guessed_only_when_the_words_can_mean_one() {
        let all = [
            (1, "Printer"),
            (2, "Web shop"),
            (3, "web"),
            (4, "Notes"),
            (5, "notes"),
            (6, "***"),
        ];
        for (named, project) in [
            ("Printer", Some(1)),
            ("  printer ", Some(1)),
            ("the printer project", Some(1)),
            ("printers", None),
            ("web", Some(3)),
            // Two names are among the words, two projects have the name, none has it.
            ("the web shop", None),
            ("Notes", None),
            ("kitchen", None),
            ("", None),
        ] {
            assert_eq!(meant(named, &all), project, "{named:?}");
        }
    }
}
