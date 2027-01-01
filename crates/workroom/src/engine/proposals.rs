//! An agent proposes a follow-up task; the person decides. The tool `propose_task`, on Workroom's own server
//! (`messages/`), keeps a proposal (a title, what the agent should do, and the project it names) for the person, in
//! Needs you. Nothing is made and nothing starts until the person presses Start there; Dismiss drops it.
//!
//! An agent reaches no other project this way. It may name one, by its name: that only says where the person may want
//! the task. Its answer is the same whether the name is a project of the person's or not, so it learns nothing of the
//! person's other projects, and the person picks the project at the start. The task is made as the New task form
//! makes one, by the person, with every check of a task of that project, and runs as that project's agent.
//!
//! In the record: `proposal.make` by the agent (its words in full, with their SHA-256), `proposal.accept` and
//! `proposal.dismiss` by the person.

use super::maker::Driver;
use super::*;

/// The longest title and prompt, in characters.
const MAX_TITLE: usize = 200;
const MAX_PROMPT: usize = 16_000;
/// How many proposals one turn may make, and how many of one item's may wait for the person.
const MAX_PER_TURN: i64 = 3;
const MAX_OPEN: i64 = 10;

/// The tool, as `tools/list` gives it.
pub(super) fn propose_tool() -> Value {
    json!({
        "name": "propose_task",
        "description": "Propose a follow-up task to the person: work you found that belongs in a task of its own. The person sees it and starts it, or dismisses it; nothing starts by itself, and you are not told which. Name a project only when the work belongs in another project than yours. Name a goal to ask another goal for the work: started, its answer comes back to you.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "title": {"type": "string", "description": format!("a short title, at most {MAX_TITLE} characters")},
                "prompt": {"type": "string", "description": format!("what the agent of that task should do, at most {MAX_PROMPT} characters")},
                "project": {"type": "string", "description": "the name of the project it belongs in, when that is not yours"},
                "goal": {"type": "string", "description": "the name of another goal of your organization to ask for this work, when it is that goal's to do: once the person starts it, it is a request, and its answer comes back to you as a message"},
                "wait": {"type": "boolean", "description": "with goal: whether your item waits for the answer (default true)"},
            },
            "required": ["title", "prompt"],
            "additionalProperties": false,
        },
    })
}

/// The call's words, trimmed, or why they cannot be kept: title, prompt, project named.
fn words_of(args: &Value) -> Result<(String, String, String), String> {
    let text = |key: &str| args[key].as_str().unwrap_or("").trim().to_string();
    let (title, prompt, project) = (text("title"), text("prompt"), text("project"));
    if title.is_empty() || title.chars().count() > MAX_TITLE || title.contains('\n') {
        return Err(format!("title: one line of 1 to {MAX_TITLE} characters"));
    }
    if prompt.is_empty() || prompt.chars().count() > MAX_PROMPT {
        return Err(format!("prompt: 1 to {MAX_PROMPT} characters"));
    }
    if project.chars().count() > MAX_TITLE || text("goal").chars().count() > MAX_TITLE {
        return Err(format!(
            "project and goal: at most {MAX_TITLE} characters each"
        ));
    }
    Ok((title, prompt, project))
}

/// What a coordinator chose for the task it proposed, from the proposal's row; null for nothing.
fn chosen_of(p: &Value) -> Value {
    p["chosen"]
        .as_str()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or(Value::Null)
}

impl Engine {
    /// `propose_task`: kept for the person, never made or started here.
    pub(super) fn propose_task(&self, task_id: i64, turn_id: i64, args: &Value) -> R<String> {
        self.propose(task_id, turn_id, args, None)
    }

    /// The same, for a project's coordinator (`of`): in its project, with what it chose for the task
    /// (`lead_choices.rs`), which the person's card shows and their Start puts into the task.
    pub(super) fn propose(
        &self,
        task_id: i64,
        turn_id: i64,
        args: &Value,
        of: Option<(i64, &Value)>,
    ) -> R<String> {
        let (title, prompt, named) = words_of(args).map_err(|e| no(400, e))?;
        // A goal it asks: kept as the agent named it; the person's Start finds it among the organization's goals.
        let goal = args["goal"].as_str().unwrap_or("").trim().to_string();
        let wait = args["wait"] != json!(false);
        if !goal.is_empty() && self.is_chat(task_id) {
            return Err(no(400, "a quick chat asks no goal"));
        }
        let (this_turn, open) = self.db(|c| {
            let n = |sql: &str, id: i64| {
                db::one(c, sql, params![id]).map(|r| r.and_then(|r| r["n"].as_i64()).unwrap_or(0))
            };
            Ok((
                n(
                    "SELECT COUNT(*) AS n FROM proposals WHERE from_turn = ?1",
                    turn_id,
                )?,
                n(
                    "SELECT COUNT(*) AS n FROM proposals WHERE from_task = ?1 AND state = 'open'",
                    task_id,
                )?,
            ))
        })?;
        if this_turn >= MAX_PER_TURN {
            return Err(no(
                429,
                format!("one turn proposes at most {MAX_PER_TURN} tasks"),
            ));
        }
        if open >= MAX_OPEN {
            return Err(no(
                429,
                format!("{MAX_OPEN} of this item's proposals wait for the person already"),
            ));
        }
        // Where the person may want it: the project named, when this organization has one by that name, else the item's
        // own. A quick chat has none of its own: the person picks.
        let task = self.task(task_id)?;
        let own = if self.is_chat(task_id) {
            0
        } else {
            task.project_id
        };
        let project = if let Some((id, _)) = of {
            id
        } else if named.is_empty() {
            own
        } else {
            let by_name = self.db(|c| {
                db::rows(
                    c,
                    "SELECT id FROM projects WHERE lower(name) = lower(?1) AND kind != ?2 ORDER BY id",
                    params![named, chats::CHATS],
                )
            })?;
            let placing = self.placed()?;
            by_name
                .iter()
                .filter_map(|r| r["id"].as_i64())
                .find(|id| placing.of_project(*id) == placing.of_task(task_id))
                .unwrap_or(own)
        };
        let chosen = of.map_or(Value::Null, |(_, chosen)| chosen.clone());
        let kept = match chosen.as_object() {
            Some(o) if !o.is_empty() => chosen.to_string(),
            _ => String::new(),
        };
        // What waits already is told of its own project alone, and only what was proposed there: an agent that names
        // another project learns nothing of it, not even that it is there, and reads no words from another one. So an
        // idea that named another project is not told either: it is in this one when there is none by that name.
        let its = self.row("projects", project).unwrap_or_default();
        let its_name = its["name"].as_str().unwrap_or("");
        let its_own = project == own && named.eq_ignore_ascii_case(its_name);
        let tells = of.is_some() || named.is_empty() || its_own;
        let same =
            |p: &Value| p["title"].as_str().unwrap_or("").to_lowercase() == title.to_lowercase();
        // Looked at and kept in one go: of two agents with one title at once, the second is told of the first.
        let (id, waiting) = self.db(|c| {
            let waiting = if tells {
                db::rows(
                    c,
                    // A quick chat has no project (0): it is told its own ideas, never another chat's.
                    "SELECT p.id, p.title FROM proposals p JOIN tasks t ON t.id = p.from_task \
                     WHERE p.state = 'open' AND p.project_id = ?1 AND p.project_named COLLATE NOCASE IN ('', ?3) \
                     AND (t.id = ?2 OR ?1 != 0 AND (t.project_id = ?1 OR t.lead_of = ?1)) ORDER BY p.id",
                    params![project, task_id, its_name],
                )?
            } else {
                Vec::new()
            };
            if waiting.iter().any(same) {
                return Ok((0, waiting));
            }
            let id = db::insert(
                c,
                "INSERT INTO proposals (from_task, from_turn, project_id, project_named, title, prompt, ts, goal, wait, chosen) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![task_id, turn_id, project, named, title, prompt, now(), goal, if wait { "1" } else { "" }, kept],
            )?;
            Ok((id, waiting))
        })?;
        if let Some(first) = waiting.iter().find(|p| same(p)) {
            return Err(no(
                409,
                format!(
                    "\u{201c}{title}\u{201d} waits for the person already, as #{}: do not propose it again. If yours is other work, give it a title that says so",
                    first["id"]
                ),
            ));
        }
        let sha = ledger::hex::sha256_hex(&prompt);
        self.note(
            task_id,
            &self.agent_actor(task_id),
            "proposal.make",
            json!({"proposal": id, "turn": turn_id, "title": title, "prompt": prompt, "sha256": sha,
                "project_named": named, "project": project, "goal": goal, "chosen": chosen}),
        );
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": if goal.is_empty() { format!("The agent proposed a task, \u{201c}{title}\u{201d}. It waits for you in Needs you: start it or dismiss it.") }
                else { format!("The agent proposes to ask the goal \u{201c}{goal}\u{201d} for \u{201c}{title}\u{201d}. It waits for you in Needs you: start it or dismiss it.") },
                "proposal": id}),
        );
        let mut said =
            format!("Proposed as #{id}. The person sees it and decides; nothing starts by itself.");
        if !waiting.is_empty() {
            said.push_str(" These ideas wait for the person already, so you need not propose one of them again:");
        }
        for p in &waiting {
            let title = p["title"].as_str().unwrap_or("");
            said.push_str(&format!(" #{} \u{201c}{title}\u{201d}.", p["id"]));
        }
        Ok(said)
    }

    /// The proposals that wait for the person, oldest first, each with the title of the item it came from, and what a
    /// coordinator chose for the task (`chosen`; null for nothing).
    pub(super) fn open_proposals(&self) -> Vec<Value> {
        let mut rows = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT p.id, p.uid, p.from_task, p.project_id, p.project_named, p.title, p.prompt, p.ts, p.goal, p.wait, p.chosen, t.title AS from_title \
                     FROM proposals p LEFT JOIN tasks t ON t.id = p.from_task WHERE p.state = 'open' ORDER BY p.id",
                    params![],
                )
            })
            .unwrap_or_default();
        for p in &mut rows {
            p["chosen"] = chosen_of(p);
        }
        rows
    }

    /// The person starts a proposed task: made as the New task form makes one (in `project_id` when the body names
    /// one, else the project the proposal names), and started unless the body says `"start": false`. A `title` or
    /// `prompt` in the body is the task's in place of the proposal's own; `driver` says who starts it, in the words of
    /// the header `Workroom-Driver`.
    pub fn accept_proposal(self: &Arc<Self>, id: i64, body: &Value) -> R<Value> {
        let mut p = self.row("proposals", id)?;
        for key in ["title", "prompt"] {
            if !body[key].is_null() {
                p[key] = body[key].clone();
            }
        }
        let driver = Driver::read(body["driver"].as_str().unwrap_or("")).map_err(|e| no(400, e))?;
        crate::test_hooks::wait(test_hook!("WORKROOM_TEST_SLOW_ACCEPT"));
        if p["state"] != "open" {
            return Err(no(
                409,
                format!(
                    "proposal {id} was {} already",
                    p["state"].as_str().unwrap_or("")
                ),
            ));
        }
        let project = body["project_id"]
            .as_i64()
            .or_else(|| p["project_id"].as_i64())
            .filter(|p| *p != 0)
            .ok_or_else(|| no(400, "choose the project the task belongs in"))?;
        let from = p["from_task"].as_i64().unwrap_or(0);
        let asked = p["goal"].as_str().unwrap_or("").trim().to_string();
        // An agent, workflow or goal is its organization's: in another one the same id is another, or none.
        let chosen = chosen_of(&p);
        let proposed_in = p["project_id"].as_i64().unwrap_or(0);
        // A coordinator hands a summary on within its project alone, whatever project the person picks on the card.
        // The tasks it starts after are of that project too.
        if project != proposed_in && !(chosen["summaries"].is_null() && chosen["after"].is_null()) {
            let was = self.row("projects", proposed_in)?;
            let what = if chosen["summaries"].is_null() {
                "the tasks it starts after are"
            } else {
                "the summaries that go with it are of tasks"
            };
            return Err(no(
                409,
                format!(
                    "{what} of {}, and stay in that project: start it there",
                    was["name"].as_str().unwrap_or("its project")
                ),
            ));
        }
        if project != proposed_in
            && ["agent", "workflow", "goal"]
                .iter()
                .any(|k| chosen[*k].is_string())
        {
            let was = self.row("projects", proposed_in)?;
            if self.org_of_project(&was) != self.org_of_project(&self.row("projects", project)?) {
                return Err(no(
                    409,
                    format!(
                        "the agent, workflow or goal it names is of the organization of {}: start it in a project of that organization",
                        was["name"].as_str().unwrap_or("its project")
                    ),
                ));
            }
        }
        // Taken first, then made: of two Starts at once (two tabs, a retry after a timeout) only the one that takes it
        // makes a task. Made the other way round, the loser was told "decided already" and left a task behind that
        // nobody asked for, its workflow's first actions run. A task that cannot be made gives the proposal back.
        let taken = self.db(|c| {
            db::exec(
                c,
                "UPDATE proposals SET state = 'accepted', decided_ts = ?1 WHERE id = ?2 AND state = 'open'",
                params![now(), id],
            )
        })?;
        if taken != 1 {
            return Err(no(409, format!("proposal {id} was decided already")));
        }
        let give_back = |e| self.offer_again(id, e);
        // A proposal that names a goal is a request to it: made by the person's Start, answered back to the item.
        let (task_id, request) = if asked.is_empty() {
            let words = json!({"project_id": project, "title": p["title"], "prompt": p["prompt"], "start": body["start"]});
            let (made, referred) = self
                .with_chosen(words, &chosen)
                .and_then(|(body, referred)| Ok((self.create_task(&body)?, referred)))
                .map_err(give_back)?;
            let made = made["id"].as_i64().unwrap_or(0);
            self.note_referred(made, "person", &referred);
            (made, Value::Null)
        } else {
            let goal = body["goal"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| self.goal_named(from, &asked));
            let r = self.make_request(from, &json!({"goal": goal, "project_id": project, "title": p["title"], "prompt": p["prompt"],
                "wait": p["wait"] == "1", "start": false}), "person").map_err(give_back)?;
            (r["task"].as_i64().unwrap_or(0), r["id"].clone())
        };
        self.db(|c| {
            db::exec(
                c,
                "UPDATE proposals SET task_made = ?1 WHERE id = ?2",
                params![task_id, id],
            )
        })?;
        self.happened(
            "person",
            "proposal.accept",
            &subject(task_id),
            json!({"proposal": id, "from": p["from_task"], "project": project, "task": task_id, "request": request}),
        );
        if driver != Driver::Person {
            self.keep_driver(task_id, &driver.kept(), "");
        }
        self.emit(0, 0, "state", json!({"proposal": id}));
        let started = if body["start"] == json!(false) {
            Value::Null
        } else if chosen["after"].is_array() {
            // It starts by itself after the tasks it names.
            json!("after")
        } else {
            match self.start_made(task_id, "person") {
                Ok(_) => json!(true),
                // Made, not started: the person starts it from the task, as any task that could not start.
                Err(e) => json!(e.text),
            }
        };
        // `id`, as the answer to making a task has it: the notice of a key names the task by it (`api/key_notice.rs`).
        Ok(
            json!({"ok": true, "id": task_id, "task": task_id, "started": started, "request": request}),
        )
    }

    /// The task of a proposal could not be made, for the reason `e`: it is open again. Gives what the person is told.
    fn offer_again(&self, id: i64, mut e: Refusal) -> Refusal {
        let open = self.save_soon(
            &format!("that proposal {id} is open again"),
            move |c| {
                let sql = "UPDATE proposals SET state = 'open', decided_ts = 0 \
                           WHERE id = ?1 AND state = 'accepted' AND task_made = 0";
                db::exec(c, sql, params![id])
            },
            move |eng| {
                eng.emit(0, 0, "state", json!({"proposal": id}));
            },
        );
        if !open {
            e.text += ". The proposal could not be given back yet either, so it can't be started now: Workroom goes on \
                       trying, and then it is offered to you again. If Workroom is stopped before that, it is not \
                       offered again.";
        }
        e
    }

    /// The person drops a proposal.
    pub fn dismiss_proposal(&self, id: i64) -> R<Value> {
        let p = self.row("proposals", id)?;
        let taken = self.db(|c| {
            db::exec(
                c,
                "UPDATE proposals SET state = 'dismissed', decided_ts = ?1 WHERE id = ?2 AND state = 'open'",
                params![now(), id],
            )
        })?;
        if taken != 1 {
            if p["state"] == "dismissed" {
                return Ok(json!({"ok": true, "already": true}));
            }
            return Err(no(
                409,
                format!(
                    "proposal {id} was {} already",
                    p["state"].as_str().unwrap_or("")
                ),
            ));
        }
        let from = p["from_task"].as_i64().unwrap_or(0);
        self.happened(
            "person",
            "proposal.dismiss",
            &subject(from),
            json!({"proposal": id, "title": p["title"]}),
        );
        self.emit(0, 0, "state", json!({"proposal": id}));
        Ok(json!({"ok": true}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_proposal_is_one_line_of_title_and_words_for_the_agent() {
        let (t, p, n) =
            words_of(&json!({"title": " Fix the login ", "prompt": "Look at it.\nThen fix it."}))
                .unwrap();
        assert_eq!(
            (t.as_str(), p.as_str(), n.as_str()),
            ("Fix the login", "Look at it.\nThen fix it.", "")
        );
        for bad in [
            json!({"prompt": "x"}),
            json!({"title": "x"}),
            json!({"title": "two\nlines", "prompt": "x"}),
            json!({"title": "x".repeat(MAX_TITLE + 1), "prompt": "x"}),
            json!({"title": "x", "prompt": "x".repeat(MAX_PROMPT + 1)}),
        ] {
            assert!(words_of(&bad).is_err(), "{bad}");
        }
        let tool = propose_tool();
        assert_eq!(tool["inputSchema"]["additionalProperties"], false);
        assert_eq!(tool["inputSchema"]["required"], json!(["title", "prompt"]));
    }
}
