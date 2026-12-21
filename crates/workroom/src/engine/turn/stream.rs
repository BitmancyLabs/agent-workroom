//! What a turn's program says while it runs: each line of its stream, and the control requests it asks.

use super::*;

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

impl Engine {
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
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        match v["type"].as_str().unwrap_or("") {
            "system" if v["subtype"] == "init" && !end.init_seen => {
                end.init_seen = true;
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
                    )
                });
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
                    format!(
                        "Agent started: {who}, model {model}, run by the program {program}, {how}."
                    )
                };
                // A program kept ready says it started with every message it is given: it did not, and the kept-ready
                // note already said what the turn waits for.
                if !end.kept {
                    self.emit(
                        task_id,
                        sid,
                        "note",
                        // The program has started and asks its model next: until a word of the model's comes, the
                        // turn waits for the model (on a server of the person's own, that server), which is all
                        // Workroom knows.
                        json!({"text": text,
                            "waiting": self.waiting_on(task_id, &ctx.prompt)}),
                    );
                }
            }
            // The model thinks, and its words are not shown (Claude Code says only how much, as it goes): the line
            // under the conversation says it is thinking, once a turn, so a long think is not read as a wait.
            "system" if v["subtype"] == "thinking_tokens" => {
                if !end.thinking_said {
                    end.thinking_said = true;
                    self.emit(task_id, sid, "status", json!({"thinking": true}));
                }
            }
            // The last word on the account's limit is what holds: a refusal that a later event lifts (the
            // account allowed again, or going on on paid overage) is no limit of the turn.
            "rate_limit_event" => end.limit = super::rest::limit_of(&v),
            "assistant" => {
                // Each call to the model may think again: said again, once for it.
                end.thinking_said = false;
                // A subagent's answers have a context of their own.
                if v["parent_tool_use_id"].is_null() {
                    if let Some(used) = composer::context_used(&v["message"]["usage"]) {
                        let model = v["message"]["model"].as_str().unwrap_or("").to_string();
                        end.model.clone_from(&model);
                        end.context = Some((used, model));
                    }
                }
                // Only the model's own messages say what the turn was made of: a subagent's are its own, and one
                // Claude Code wrote itself (`<synthetic>`: "No response requested.", an error's words) is no model's.
                let synthetic = v["message"]["model"] == SYNTHETIC;
                let own = v["parent_tool_use_id"].is_null() && !synthetic;
                for block in v["message"]["content"].as_array().into_iter().flatten() {
                    if own {
                        match block["type"].as_str().unwrap_or("") {
                            "text" if block["text"].as_str().unwrap_or("").trim().is_empty() => {
                                end.parts.saw("blank")
                            }
                            "text" => end.parts.saw("text"),
                            "thinking" | "redacted_thinking" => end.parts.saw("thinking"),
                            "tool_use" | "server_tool_use" => end.parts.saw("tool_use"),
                            _ => {}
                        }
                    }
                    match block["type"].as_str().unwrap_or("") {
                        "text" if synthetic => {
                            let text = block["text"].as_str().unwrap_or("").trim();
                            if !text.is_empty() {
                                self.emit(
                                    task_id,
                                    sid,
                                    "note",
                                    json!({"text": format!("Claude Code wrote, not the model: {}", clip(text, 2000))}),
                                );
                            }
                        }
                        "text" => {
                            let text = block["text"].as_str().unwrap_or("");
                            if !text.trim().is_empty() {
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
                            let text = block["thinking"].as_str().unwrap_or("");
                            if !text.trim().is_empty() {
                                self.emit(task_id, sid, "think", json!({"text": clip(text, 4000)}));
                            }
                        }
                        "tool_use" => {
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
            }
            "user" => {
                for block in v["message"]["content"].as_array().into_iter().flatten() {
                    if block["type"] != "tool_result" {
                        continue;
                    }
                    let text = match &block["content"] {
                        Value::String(s) => s.clone(),
                        Value::Array(parts) => parts
                            .iter()
                            .filter_map(|p| p["text"].as_str())
                            .collect::<Vec<_>>()
                            .join("\n"),
                        _ => String::new(),
                    };
                    self.emit(
                        task_id,
                        sid,
                        "tool_result",
                        json!({"id": block["tool_use_id"], "text": clip(&text, 3000), "is_error": block["is_error"].as_bool().unwrap_or(false)}),
                    );
                }
                // A tool call has ended: what the person wrote meanwhile goes in now, as Claude Code passes a
                // message typed while it works to the model once its tool calls end, within the same turn.
                if v["parent_tool_use_id"].is_null() {
                    self.steer(live, None);
                    self.steer_messages(live);
                }
            }
            "control_request" => self.on_control(live, ctx, &v),
            "control_response" if v["response"]["request_id"] == OFFER_REQUEST => {
                // The program's models and commands. Its account is not kept.
                let r = &v["response"]["response"];
                if v["response"]["subtype"] == "success" {
                    let offer = composer::claude_offer(r);
                    // A newer list than the one asked for at start (the program may have updated itself) is what
                    // a new task's menu shows from now on.
                    self.refresh_offer(task_id, &offer);
                    self.report(task_id, offer);
                }
            }
            "control_response" if v["response"]["request_id"] == CONTEXT_REQUEST => {
                if v["response"]["subtype"] == "success" {
                    if let Some(context) = composer::claude_context(&v["response"]["response"]) {
                        self.report(task_id, json!({"context": context}));
                    }
                }
                // Asked after this turn's answer, so this is its end. One that comes in a later turn is the late
                // answer of an earlier turn's ask, in a program kept since (`warm.rs`): it ends nothing.
                if end.result.is_some() {
                    self.close_after_result(live, ctx);
                }
            }
            "result" if is_placeholder_result(&v, &ctx.prompt) => {
                // Not this turn's answer: Claude Code settled something of its own first, with no model behind it
                // (on resuming a conversation whose last turn was stopped, it answers the notice of the helper
                // agents that stopped with it). Taking this as the end would close the program while the model still
                // works on the prompt, and the turn would end with no words. The answer comes in a later result.
                self.emit(
                    task_id,
                    sid,
                    "note",
                    json!({"text": "Claude Code settled something of its own first, without the model; waiting for the answer to this turn's prompt."}),
                );
            }
            "result" => {
                // Claude Code has more of the person's messages to answer, each its own answer in this turn.
                let more = v["queued_turn_count"].as_i64().unwrap_or(0) > 0;
                if !more {
                    *lock(&live.steerable) = None;
                }
                // What the last answer read and wrote, of the model's whole window: shown until the program says
                // how it counts.
                if let Some((used, model)) = end.context.take() {
                    let size = composer::context_size(&v["modelUsage"], &model);
                    self.report(task_id, json!({"context": {"used": used, "size": size}}));
                }
                self.emit(
                    task_id,
                    sid,
                    "result",
                    json!({
                        "subtype": v["subtype"], "is_error": v["is_error"], "text": clip(v["result"].as_str().unwrap_or(""), MAX_SAY_BYTES),
                        // On a model server of the person's own the program's cost is an estimate from another
                        // company's price list: it is not shown, and `no_cost` says why.
                        "cost_usd": v["total_cost_usd"].as_f64().filter(|_| !ctx.own_server).map(|t| turn_cost(t, end.result.as_ref()
                            .and_then(|r| r["total_cost_usd"].as_f64()).unwrap_or(ctx.cost_before))),
                        "no_cost": if ctx.own_server { super::budgets::SERVER_NO_COST } else { "" },
                        "num_turns": v["num_turns"], "duration_ms": v["duration_ms"],
                    }),
                );
                // What this answer used: a result's `usage` is of the one answer, so a turn with several adds up.
                super::budgets::add_claude_usage(end, &v);
                end.result = Some(v);
                if more {
                    return;
                }
                let ask = json!({"type": "control_request", "request_id": CONTEXT_REQUEST,
                    "request": {"subtype": "get_context_usage", "detail": "summary"}});
                if self.send(live, ctx, &ask).is_err() {
                    self.close_after_result(live, ctx);
                } else {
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
            }
            _ => {}
        }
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
