//! What the agent of a step is told first as it starts (`start_agent.rs`): the step's prompt file, that the step only reads,
//! the check beside it, which conversation it goes on in, and the item.
//!
//! Area: Workflow.

use super::*;

/// What the agent is told so far, as the steps of its start hand it on.
#[derive(Default)]
pub(super) struct SoFar {
    /// What the agent is told, part after part.
    pub parts: Vec<String>,
    /// What the step asked to have added, as the record has it.
    pub shown: Vec<Value>,
    /// Where the item's change stands in what is told, for a start again after a restart (`shown_change.rs`).
    pub changes: Vec<Value>,
    /// The turns whose note `since_last` tells. The note of a turn is told once in a start.
    pub told_turns: Vec<Value>,
    /// The check that led here in this same run of actions was told already.
    pub told_check: bool,
    /// A command that led here in this same run of actions was told already.
    pub told_command: bool,
}

/// What is known of the conversation the agent's turn goes on in.
pub(super) struct Talk {
    /// The session of the item's author, whose conversation it is.
    pub sid: i64,
    /// The agent goes on in its own conversation, where it wrote the work a short while ago.
    pub comes_back: bool,
    /// The same agent, whose conversation is too old to go on in: a new one too, once the turn begins (`Extra::fresh`).
    pub long_ago: bool,
    /// It had the item before and its conversation is empty, whatever the reason.
    pub back_anew: bool,
    /// The turn begins a new conversation.
    pub new: bool,
}

impl Engine {
    /// What the agent is told: the step's prompt file as it is now, kept under its hash. Gives which file it was.
    pub(super) fn told_prompt(
        &self,
        at: &At,
        org: &str,
        parts: &mut Vec<String>,
    ) -> Result<Value, String> {
        let Some(path) = at.step["prompt"].as_str() else {
            return Ok(Value::Null);
        };
        let root = crate::orgs::root()
            .ok_or("there is no settings folder, so the step's prompt cannot be read")?;
        let file = crate::workflows::prompt_in(&crate::orgs::folder_of(&root, org), org, path)?;
        let said = std::fs::read_to_string(&file)
            .map_err(|e| format!("prompt {path:?} cannot be read: {e}"))?;
        let sha = ledger::hex::sha256_hex(&said);
        let new = self
            .db(|c| {
                db::exec(
                    c,
                    "INSERT OR IGNORE INTO workflow_prompts (sha, org, path, text, created_ts) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![sha, org, path, said, now()],
                )
            })
            .map_err(|r| r.text)?;
        if new > 0 {
            // The record gets each text once, in full: what an agent was told is there to read.
            self.rec(
                &at.actor,
                "workflow.prompt",
                &format!("workflow/{org}/{}", at.workflow),
                json!({"org": org, "path": path, "sha": sha, "text": said}),
            )
            .map_err(|e| {
                let _ = self.db(|c| db::exec(c, "DELETE FROM workflow_prompts WHERE sha = ?1", params![sha]));
                format!("the step's prompt could not be written to the record ({e}), so the agent was not started")
            })?;
        }
        if !said.trim().is_empty() {
            parts.push(said.trim().to_string());
        }
        Ok(json!({"path": path, "sha": sha}))
    }

    /// Which conversation the agent goes on in, and what it is told of that.
    pub(super) fn told_conversation(
        &self,
        at: &At,
        put: &AgentPut,
        access: Access,
        parts: &mut Vec<String>,
    ) -> Result<Talk, String> {
        let task_id = at.task_id;
        let get = |k: &str| put.now_is.get(k).cloned().unwrap_or_default();
        let sid = self
            .worktree_and_session(task_id, &at.actor)
            .map_err(|r| r.text)?;
        // Another agent than the one that ran last does not go on in that one's conversation, but in its own where it
        // wrote the work a short while ago. It is told the item all the same: a program that cannot find that
        // conversation starts a new one.
        if put.switched || at.step["conversation"] == crate::workflows::CONVERSATION_NEW {
            self.fresh_conversation(task_id, sid)?;
        }
        // Or the kept part of a plan moves it: its start settles the conversation (`turn/moving.rs`).
        let goes_on = self.step_goes_on(task_id, &at.actor);
        let back = put.switched && !goes_on;
        let comes_back = back && self.comes_back(task_id, sid).map_err(|r| r.text)?;
        if comes_back {
            parts.push(WROTE_IT.to_string());
        }
        // The same agent, whose conversation is too old to go on in: a new one too, once the turn begins (`Extra::fresh`).
        let old = self.ended_long_ago(task_id, sid, access);
        let long_ago = !put.switched && !goes_on && old.map_err(|r| r.text)?;
        if long_ago && self.flow_kept(task_id, writer::WROTE)["agent"] == get("named_agent") {
            parts.push(WROTE_IT_EARLIER.to_string());
        }
        // It had the item before and its conversation is empty, whatever the reason: another agent's turn lay between, or the
        // turn that began it was cut before its first word. Or the turn's start empties it, by a move to another account,
        // which tells the item itself.
        let moves = goes_on || !put.switched && self.fallback_to(task_id).is_some();
        let session = self.row("sessions", sid).map_err(|r| r.text)?;
        let empty = session["agent_session"].as_str().unwrap_or("").is_empty();
        let back_anew = (empty || moves)
            && !access.keeps_nothing()
            && at.step["conversation"] != crate::workflows::CONVERSATION_NEW
            && self.was_here(task_id).map_err(|r| r.text)?;
        let new = long_ago || empty;
        Ok(Talk {
            sid,
            comes_back,
            long_ago,
            back_anew,
            new,
        })
    }
}

/// What the step's agent may do in this turn, and what runs beside it.
pub(super) fn told_of_step(step: &Value, access: Access, parts: &mut Vec<String>) {
    // A step that only reads says so to its agent each time, whichever conversation this turn goes on in. One that
    // lets it try things says so with every turn, also one a person's message starts (`tell_first`).
    if access.read_only() {
        parts.push(
            "This step only reads the work: your working folder is read-only in this turn, nothing you write is kept, and nothing is committed. Say what you found in your last message."
                .to_string(),
        );
    }
    if let Some(check) = beside::check_of(step) {
        parts.push(beside::told(check));
    }
}
