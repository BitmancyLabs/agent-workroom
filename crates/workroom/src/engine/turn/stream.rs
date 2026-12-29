//! What a turn's program says while it runs: each line of its stream, and the control requests it asks.

use super::*;
use std::time::Instant;

/// The model name Claude Code gives a message it wrote itself, with no model behind it.
const SYNTHETIC: &str = "<synthetic>";

/// A result that cannot be the answer to `prompt`: a success with no model turn and no words, to a prompt that is not
/// one of Claude Code's own commands (`/compact`, ...), which are answered without the model. Any prompt of words is
/// answered by the model at least once, so such a result is of something Claude Code settled on its own before it.
pub(in crate::engine) fn is_placeholder_result(v: &Value, prompt: &str) -> bool {
    v["subtype"] == "success"
        && !v["is_error"].as_bool().unwrap_or(false)
        && v["num_turns"].as_i64() == Some(0)
        && v["result"].as_str().unwrap_or("").trim().is_empty()
        && !prompt.trim_start().starts_with('/')
}

/// What a block of one of the model's messages is, for what the turn was made of (`TurnEnd::parts`): nothing for a kind
/// that says nothing about it.
fn part_of(block: &Value) -> Option<&'static str> {
    match block["type"].as_str()? {
        "text" if block["text"].as_str().unwrap_or("").trim().is_empty() => Some("blank"),
        "text" => Some("text"),
        "thinking" | "redacted_thinking" => Some("thinking"),
        "tool_use" | "server_tool_use" => Some("tool_use"),
        _ => None,
    }
}

/// The words a tool call gave back, as the model is given them.
fn tool_result_text(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|p| p["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// The blocks of a message of the stream.
fn blocks_of(v: &Value) -> impl Iterator<Item = &Value> {
    v["message"]["content"].as_array().into_iter().flatten()
}

impl Engine {
    /// One line of the program's stream: kept as a frame, then read by what kind of message it is.
    pub(in crate::engine) fn on_line(
        &self,
        live: &Arc<Live>,
        ctx: &TurnCtx,
        line: &str,
        end: &mut TurnEnd,
    ) {
        if line.trim().is_empty() {
            return;
        }
        end.heard = true;
        // Before anything is stored or shown: a sign-in token an agent printed goes no further than this line.
        let line = &*redact(line);
        self.frame(ctx, "in", line);
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            self.emit(
                ctx.task_id,
                ctx.sid,
                "raw",
                json!({"text": clip(line, 2000)}),
            );
            return;
        };
        match v["type"].as_str().unwrap_or("") {
            "system" if v["subtype"] == "init" && !end.init_seen => {
                self.on_init(ctx, &v, end);
                if ctx.resume.is_empty() {
                    self.what_waited_goes_in(live, ctx);
                }
            }
            "system" if v["subtype"] == "thinking_tokens" => self.on_hidden_thinking(ctx, end),
            // The last word on the account's limit is what holds: a refusal that a later event lifts (the
            // account allowed again, or going on on paid overage) is no limit of the turn.
            "rate_limit_event" => {
                end.limit = super::rest::limit_of(&v);
                if let Some(of) = &end.plan_of {
                    self.plan_in_turn(of, &v);
                }
            }
            "assistant" => self.on_assistant(ctx, &v, end),
            "user" => self.on_tool_results(live, ctx, &v, end),
            "control_request" => self.on_control(live, ctx, &v),
            "control_response" if v["response"]["request_id"] == OFFER_REQUEST => {
                self.on_offer(ctx, &v)
            }
            "control_response" if v["response"]["request_id"] == CONTEXT_REQUEST => {
                self.on_context(live, ctx, &v, end)
            }
            "control_response" if self.on_total(ctx, &v, end) => {}
            // Not this turn's answer: Claude Code settled something of its own first, with no model behind it
            // (on resuming a conversation whose last turn was stopped, it answers the notice of the helper
            // agents that stopped with it). Taking this as the end would close the program while the model still
            // works on the prompt, and the turn would end with no words. The answer comes in a later result.
            "result" if is_placeholder_result(&v, &ctx.prompt) => self.tell(
                ctx.task_id,
                ctx.sid,
                "Claude Code settled something of its own first, without the model; waiting for the answer to this turn's prompt.",
            ),
            "result" => self.on_result(live, ctx, v, end),
            _ => {}
        }
    }

    /// The program is there, and says what it runs as.
    fn on_init(&self, ctx: &TurnCtx, v: &Value, end: &mut TurnEnd) {
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        end.init_seen = true;
        end.plan_of = self.plan_of_turn(ctx);
        self.report(
            task_id,
            json!({"model_now": v["model"], "mode_now": v["permissionMode"]}),
        );
        let id = v["session_id"].as_str().unwrap_or("");
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE sessions SET agent_session = ?1 WHERE id = ?2",
                params![id, sid],
            )?;
            // From here on a turn that is cut goes on in it.
            if id.is_empty() {
                return Ok(());
            }
            cut_before::named_in(c, task_id)
        });
        // A program kept ready says it started with every message it is given: it did not, and the kept-ready
        // note already said what the turn waits for.
        if end.kept {
            return;
        }
        let how = if ctx.resume.is_empty() {
            "a new conversation"
        } else {
            "its conversation resumed"
        };
        // Named as the person named it ("Qwen 4 on this machine"), with the program that runs it said apart
        // from the name: "Qwen 4 on this machine (Claude Code …)" read as Qwen running on Claude.
        let who = self.account_name(&self.agent_id(task_id));
        let program = format!(
            "{} {}",
            AgentKind::Claude.name(),
            v["claude_code_version"].as_str().unwrap_or("")
        );
        let program = program.trim_end();
        let model = v["model"].as_str().unwrap_or("?");
        let text = if who == AgentKind::Claude.name() {
            format!("Agent started: {program}, model {model}, {how}.")
        } else {
            format!("Agent started: {who}, model {model}, run by the program {program}, {how}.")
        };
        self.emit(
            task_id,
            sid,
            "note",
            // The program has started and asks its model next: until a word of the model's comes, the turn waits for
            // the model (on a server of the person's own, that server), which is all Workroom knows.
            json!({"text": text, "waiting": self.waiting_on(task_id, &ctx.prompt)}),
        );
    }

    /// The turn's new conversation has its name: what waited for that goes into the turn, in the order it came. That is
    /// other agents' messages, and those the person asked to send now.
    fn what_waited_goes_in(&self, live: &Live, ctx: &TurnCtx) {
        if self.is_unnamed(ctx.sid) {
            return;
        }
        let sql = "SELECT id, created_ts FROM queued WHERE task_id = ?1 AND now = 1 ORDER BY created_ts, id";
        let now = self.db(|c| db::rows(c, sql, params![ctx.task_id]));
        for m in now.unwrap_or_default() {
            live.went_in(self.steer_messages_until(live, m["created_ts"].as_i64()));
            live.went_in(self.steer(live, m["id"].as_i64()));
        }
        live.went_in(self.steer_messages(live));
    }

    /// The model thinks, and its words are not shown (Claude Code says only how much, as it goes): the line under the
    /// conversation says it is thinking, once a call to the model, so a long think is not read as a wait.
    fn on_hidden_thinking(&self, ctx: &TurnCtx, end: &mut TurnEnd) {
        if !end.thinking_said {
            end.thinking_said = true;
            self.emit(ctx.task_id, ctx.sid, "status", json!({"thinking": true}));
        }
    }

    /// A message of the model's, a subagent's, or one Claude Code wrote itself.
    fn on_assistant(&self, ctx: &TurnCtx, v: &Value, end: &mut TurnEnd) {
        // Each call to the model may think again: said again, once for it.
        end.thinking_said = false;
        let message = &v["message"];
        let subagent = !v["parent_tool_use_id"].is_null();
        // One Claude Code wrote itself ("No response requested.", an error's words) is no model's.
        let synthetic = message["model"] == SYNTHETIC;
        // A subagent's answers have a context of their own.
        if !subagent {
            if let Some(used) = offers::context_used(&message["usage"]) {
                let model = message["model"].as_str().unwrap_or("").to_string();
                end.model.clone_from(&model);
                end.context = Some((used, model));
            }
        }
        if !synthetic {
            self.call_went_by(ctx, message, end);
        }
        for block in blocks_of(v) {
            // Only the model's own messages say what the turn was made of.
            if !subagent && !synthetic {
                if let Some(part) = part_of(block) {
                    end.parts.saw(part);
                }
            }
            // What a program kept ready says before it read the prompt is none of this turn's.
            if block["type"] == "tool_use" && !end.asking.early {
                let who = v["parent_tool_use_id"].as_str().unwrap_or("");
                end.rounds.claude_calls(who, block, Instant::now());
            }
            self.on_block(ctx, block, synthetic, end);
        }
    }

    /// Show one block of a message: words, thinking or a tool call. Blank words are not shown.
    fn on_block(&self, ctx: &TurnCtx, block: &Value, synthetic: bool, end: &mut TurnEnd) {
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        let words = |key: &str| block[key].as_str().filter(|t| !t.trim().is_empty());
        match block["type"].as_str().unwrap_or("") {
            "text" => {
                let Some(text) = words("text") else {
                    return;
                };
                if synthetic {
                    let said = clip(text.trim(), 2000);
                    self.tell(
                        task_id,
                        sid,
                        &format!("Claude Code wrote, not the model: {said}"),
                    );
                } else {
                    end.said = text.to_string();
                    self.emit(
                        task_id,
                        sid,
                        "say",
                        json!({"text": clip(text, MAX_SAY_BYTES)}),
                    );
                }
            }
            "thinking" => {
                if let Some(text) = words("thinking") {
                    self.emit(task_id, sid, "think", json!({"text": clip(text, 4000)}));
                }
            }
            "tool_use" => {
                let name = block["name"].as_str().unwrap_or("");
                if let Some(place) = web::own_place(name, &block["input"]) {
                    let id = block["id"].as_str().unwrap_or("");
                    end.own_web.insert(id.to_string(), place);
                }
                self.emit(
                    task_id,
                    sid,
                    "tool",
                    json!({"id": block["id"], "name": block["name"], "input": clip_value(&block["input"], 3000)}),
                );
            }
            _ => {}
        }
    }

    /// What tool calls gave back.
    fn on_tool_results(&self, live: &Arc<Live>, ctx: &TurnCtx, v: &Value, end: &mut TurnEnd) {
        let mut steps = Vec::new();
        for block in blocks_of(v).filter(|b| b["type"] == "tool_result") {
            let went_in = live.messages_in.load(Ordering::SeqCst);
            steps.push(end.rounds.claude_answer(block, went_in, Instant::now()));
            let asked = end
                .own_web
                .remove(block["tool_use_id"].as_str().unwrap_or(""));
            if let Some(place) = asked.filter(|_| block["is_error"] != true) {
                self.outside_came(ctx.task_id, note_origins::Outside::Web, &place);
            }
            let text = tool_result_text(&block["content"]);
            self.emit(
                ctx.task_id,
                ctx.sid,
                "tool_result",
                json!({"id": block["tool_use_id"], "text": clip(&text, 3000), "is_error": block["is_error"].as_bool().unwrap_or(false)}),
            );
        }
        // A tool call has ended: what the person wrote meanwhile goes in now, as Claude Code passes a
        // message typed while it works to the model once its tool calls end, within the same turn.
        if v["parent_tool_use_id"].is_null() {
            let went_in = self.steer(live, None) + self.steer_messages(live);
            // Told something just now, it may do otherwise: the count begins anew.
            if live.went_in(went_in) > 0 {
                return;
            }
        }
        for step in steps {
            self.after_round(live, ctx, step, end);
        }
    }

    /// The program's models and commands. Its account is not kept.
    fn on_offer(&self, ctx: &TurnCtx, v: &Value) {
        let answer = &v["response"];
        if answer["subtype"] != "success" {
            return;
        }
        let offer = offers::claude_offer(&answer["response"]);
        // A newer list than the one asked for at start (the program may have updated itself) is what a new task's
        // menu shows from now on.
        self.refresh_offer(ctx.task_id, &offer);
        self.report(ctx.task_id, offer);
    }

    /// How full the conversation is, as the program counts it: the answer to `ask_context`.
    fn on_context(&self, live: &Arc<Live>, ctx: &TurnCtx, v: &Value, end: &TurnEnd) {
        let answer = &v["response"];
        if answer["subtype"] == "success" {
            if let Some(context) = offers::claude_context(&answer["response"]) {
                self.report(ctx.task_id, json!({"context": context}));
            }
        }
        // Asked after this turn's answer, so this is its end. One that comes in a later turn is the late
        // answer of an earlier turn's ask, in a program kept since (`warm.rs`): it ends nothing.
        if end.result.is_some() {
            self.close_after_result(live, ctx);
        }
    }

    /// An answer to the turn's prompt, or to a message of the person's that went in while the turn ran: the last of them
    /// ends the turn.
    fn on_result(&self, live: &Arc<Live>, ctx: &TurnCtx, v: Value, end: &mut TurnEnd) {
        // To a message of the turn before, or to work the program did by itself after it.
        if end.asking.early {
            return;
        }
        // Claude Code has more of the person's messages to answer, each its own answer in this turn.
        let more = v["queued_turn_count"].as_i64().unwrap_or(0) > 0;
        if !more {
            *lock(&live.steerable) = None;
        }
        // What the last answer read and wrote, of the model's whole window: shown until the program says
        // how it counts.
        if let Some((used, model)) = end.context.take() {
            let size = offers::context_size(&v["modelUsage"], &model);
            self.report(
                ctx.task_id,
                json!({"context": {"used": used, "size": size}}),
            );
        }
        // What this answer used: what the turn has used now, less what it had at its answer before.
        let answered = if end.result.is_some() {
            end.answer_cost
        } else {
            0.0
        };
        end.count.answered(&v);
        Self::total_said(end);
        let so_far = end.count.used().0;
        end.answer_cost = so_far.unwrap_or(answered);
        // On another server than its own sign-in's the program's cost is an estimate from another company's price
        // list: it is not shown, and `no_cost` says why.
        let cost = so_far
            .filter(|_| ctx.no_price.is_empty() && v["total_cost_usd"].is_number())
            .map(|used| (used - answered).max(0.0));
        let no_cost = ctx.no_price;
        self.emit(
            ctx.task_id,
            ctx.sid,
            "result",
            json!({
                "subtype": v["subtype"], "is_error": v["is_error"], "text": clip(v["result"].as_str().unwrap_or(""), MAX_SAY_BYTES),
                "cost_usd": cost, "no_cost": no_cost, "num_turns": v["num_turns"], "duration_ms": v["duration_ms"],
            }),
        );
        end.result = Some(v);
        self.used_so_far(ctx, end);
        if !more {
            self.ask_context(live, ctx);
        }
    }

    /// Ask the program how full the conversation is, its last word in the turn: its input closes when it has answered,
    /// or after `CONTEXT_WAIT_MS` when it does not.
    fn ask_context(&self, live: &Arc<Live>, ctx: &TurnCtx) {
        let ask = json!({"type": "control_request", "request_id": CONTEXT_REQUEST,
            "request": {"subtype": "get_context_usage", "detail": "summary"}});
        if self.send(live, ctx, &ask).is_err() {
            self.close_after_result(live, ctx);
            return;
        }
        // Decided now, for this turn: a program that is kept goes on into later turns, whose input a late
        // close of this one's must never reach.
        let keeps = live.may_park.load(Ordering::SeqCst) == ctx.turn_id;
        let (live, input, turn) = (live.clone(), turn_input(live), ctx.turn_id);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(CONTEXT_WAIT_MS));
            if keeps {
                live.park.fetch_max(turn, Ordering::SeqCst);
            } else if let Some(input) = input {
                close_turn_input(&live, input);
            }
        });
    }

    /// The turn is over: closing the program's input lets it end. One that stays anyway is ended after a grace
    /// period, so a turn always ends. A turn whose program may be kept ready asks for that instead, and the turn's
    /// reader decides, from how the turn went, whether it is kept or its input is closed after all (`run_agent`).
    pub(in crate::engine) fn close_after_result(&self, live: &Arc<Live>, ctx: &TurnCtx) {
        if live.may_park.load(Ordering::SeqCst) == ctx.turn_id {
            live.park.fetch_max(ctx.turn_id, Ordering::SeqCst);
        } else {
            close_input(live);
        }
    }

    /// The agent asks to use a tool. A rule or the role answers at once; otherwise a person is asked in the page.
    pub(in crate::engine) fn on_control(&self, live: &Arc<Live>, ctx: &TurnCtx, v: &Value) {
        let request_id = v["request_id"].as_str().unwrap_or("").to_string();
        let req = &v["request"];
        if req["subtype"] != "can_use_tool" {
            let refuse = json!({"type": "control_response", "response": {"subtype": "error", "request_id": request_id,
                "error": "Workroom does not handle this request"}});
            let _ = self.send(live, ctx, &refuse);
            return;
        }
        // Decided as an ACP agent's request is, by the one gate (`gate.rs`).
        let asked = gate::asked_of_claude(&request_id, req);
        let input = asked.input.clone();
        // A service's tool is decided where its call arrives, for every kind of agent alike (`services/`).
        if self.asked_here(live, &asked.tool) {
            let _ = self.send(live, ctx, &allow_response(&request_id, input));
            return;
        }
        self.gate_permission(live, &ctx.gate(), asked, &|allowed, why| {
            let response = if allowed {
                allow_response(&request_id, input.clone())
            } else {
                deny_response(&request_id, why)
            };
            let _ = self.send(live, ctx, &response);
        });
    }
}
