//! Moving an item to another account as a turn of it starts: for a rest (`rest.rs`) or a kept part (`kept_for_me.rs`).
//!
//! - **A move whose turn was never written is undone** when Workroom starts: what the item was is kept until it is written.
//! - **An account that refuses a turn the kept part moved, for a reason of its own, is passed over** until that turn starts,
//!   leaves the line or Workroom restarts: the same start is made again with all it had. Any other refusal ends the start.

use super::*;
use crate::keys;

/// The key of the item's kept facts (`workflow_kept`) that says what it was before a move whose turn is not written yet.
const BEFORE: &str = "before_move";

/// The turn is written, or its start gave the item back.
pub(super) fn settled_in(c: &Connection, task_id: i64) -> Result<(), String> {
    let sql = "DELETE FROM workflow_kept WHERE task_id = ?1 AND kind = ?2";
    db::exec(c, sql, params![task_id, BEFORE]).map(|_| ())
}

impl Engine {
    pub(super) fn before_move(&self, task: &Value, session: &Value, to: &str) -> R<()> {
        let id = task["id"].as_i64().unwrap_or(0);
        let kept = json!({"task": task, "session": session, "to": to});
        self.db(|c| actions::flow_keep_in(c, id, BEFORE, &kept))
    }

    /// Before anything can start a turn: the moves that the last stop cut before their turn was there.
    pub(in crate::engine) fn undo_half_moves(&self) {
        let sql = "SELECT task_id AS id FROM workflow_kept WHERE kind = ?1";
        let rows = self.db(|c| db::rows(c, sql, params![BEFORE]));
        for task_id in rows.iter().flatten().filter_map(|r| r["id"].as_i64()) {
            let kept = self.flow_kept(task_id, BEFORE);
            // Else it was not moved yet, or runs as another by now.
            if kept["to"] == self.agent_id(task_id).as_str() {
                self.agent_back(&kept["task"], Some(&kept["session"]));
            }
            self.save_once("an undone move", |c| settled_in(c, task_id));
        }
    }

    /// Whether the refusal `why` is the account's own, by asking the account alone again: a budget of its own, or it can't
    /// run the turn. What cannot be told so (the sandbox, a project's budget) is not. With no words the turn only waits.
    pub(super) fn is_its_own(&self, task: &Value, account: &str, why: &Refusal) -> R<bool> {
        let row = self.task(task["id"].as_i64().unwrap_or(0))?;
        let project = self.project(row.project_id)?;
        let agent = self.agent_of_kind(project.folder(), account);
        let Some(agent) = agent.filter(|a| a.program.is_file()) else {
            return Ok(!why.text.is_empty());
        };
        let bound = agent.server.as_ref().and_then(keys::Bound::of);
        let key = |b| keys::for_place(&self.home, keys::Owner::Login(&agent.id), &b).err();
        let elsewhere = self.chat_may_use(&row, account).err().map(|e| e.text);
        let own = [bound.and_then(key), elsewhere, agent.program_problem()];
        let rests = format!("the account {} reached its", self.account_name(account));
        Ok(own.contains(&Some(why.text.clone()))
            || why.text.starts_with(&rests)
            // Of what refuses a start, only a budget says what a program can do about it.
            || why.api.is_some() && self.its_budgets_alone_stop(task, &agent)?)
    }

    /// Make a start, and again with all it had while the account the kept part moved it to refuses it.
    pub(super) fn passing_over(
        &self,
        sid: i64,
        extra: composer::Extra,
        start: impl Fn(composer::Extra) -> R<i64>,
    ) -> R<i64> {
        let task_id = self.row("sessions", sid)?["task_id"].as_i64().unwrap_or(0);
        if !self.in_line(task_id) {
            self.pass_over(task_id, None);
        }
        loop {
            let passed = self.passed_over(task_id).len();
            let out = start(extra.clone());
            if matches!(out, Ok(turn_line::IN_LINE | restart::HELD)) {
                return out;
            }
            // Not one that was taken out of the line meanwhile.
            let stands = !extra.from_line || self.in_line(task_id);
            let refused = self.passed_over(task_id).into_iter().nth(passed);
            let (Err(why), Some(next)) = (&out, refused.filter(|_| stands)) else {
                self.pass_over(task_id, None);
                return out;
            };
            let (name, why) = (self.account_name(&next), why.text.trim_end_matches('.'));
            self.tell(task_id, sid, &format!("This turn could not start as {name}: {why}. {name} is passed over until the turn starts."));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_is_passed_over_only_for_a_refusal_of_its_own() {
        let dir = testdir::TestDir::new("wr", "its-own");
        let login =
            |id: &str| format!("[accounts.{id}]\nkind = \"claude\"\nlogin_dir = \"~/{id}\"\n");
        let settings = format!("kinds = \"claude,b\"\n{}{}", login("b"), login("off"));
        let e = crate::engine::tests::engine_at_home(&dir, &settings);
        let id = e
            .db(|c| {
                let p = project_folder::for_a_test(c, "p", "/nonexistent/p")?;
                let sql = "INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (?1, 't', 'p', 'idle', 1)";
                let id = db::insert(c, sql, params![p])?;
                let sql = "INSERT INTO account_rest (account, until, kind, since) VALUES ('b', 9999999999, '', 1)";
                db::exec(c, sql, []).map(|_| id)
            })
            .unwrap();
        let task = e.row("tasks", id).unwrap();
        let passes =
            |account: &str, why: &str| e.is_its_own(&task, account, &no(409, why)).unwrap();
        let rests = e.rest_gate(id, "b").unwrap_err().text;
        assert!(passes("b", &rests), "it rests since");
        assert!(passes("off", "it is not offered here"));
        // It rests, and yet that is not why.
        assert!(!passes("b", "the session folder cannot be made"));
        assert!(!passes("b", "") && !passes("off", ""), "it only waits");
    }

    /// Also one that `agent.fallback` makes: both are kept in the same place before they are made.
    #[test]
    fn a_move_whose_turn_was_never_written_is_undone_and_what_was_chosen_since_stays() {
        let dir = testdir::TestDir::new("wr", "half-move");
        let settings = "kinds = \"claude,b,c\"\n[accounts.b]\nkind = \"claude\"\nlogin_dir = \"~/b\"\n[accounts.c]\nkind = \"claude\"\nlogin_dir = \"~/c\"\n";
        let e = crate::engine::tests::engine_at_home(&dir, settings);
        let made = |model: &str| {
            e.db(|c| {
                let p = project_folder::for_a_test(c, "p", &format!("/nonexistent/{model}"))?;
                let sql = "INSERT INTO tasks (project_id, title, prompt, state, created_ts, model) VALUES (?1, 't', 'p', 'idle', 1, ?2)";
                let t = db::insert(c, sql, params![p, model])?;
                let sql = "INSERT INTO sessions (task_id, role, agent, state, created_ts, agent_session) VALUES (?1, 'author', 'claude', 'idle', 1, 'old')";
                Ok((t, db::insert(c, sql, params![t])?))
            })
            .unwrap()
        };
        let moves = |(t, s): (i64, i64)| {
            let (task, session) = (e.row("tasks", t).unwrap(), e.row("sessions", s).unwrap());
            e.before_move(&task, &session, "b").unwrap();
            e.fall_back(t, "b").unwrap();
        };
        let (cut, written, again) = (made("one"), made("two"), made("three"));
        for item in [cut, written, again] {
            moves(item);
        }
        e.put_choice(cut.0, "model", "chosen").unwrap();
        e.db(|c| settled_in(c, written.0)).unwrap();
        e.fall_back(again.0, "c").unwrap();
        let stands = |(t, s): (i64, i64)| {
            let model = e.row("tasks", t).unwrap()["model"].clone();
            (
                e.agent_id(t),
                model,
                e.row("sessions", s).unwrap()["agent_session"].clone(),
            )
        };
        // Twice: a second start finds nothing left to undo.
        for _ in 0..2 {
            e.undo_half_moves();
            assert_eq!(
                stands(cut),
                ("claude".into(), json!("chosen"), json!("old"))
            );
            assert_eq!(stands(written), ("b".into(), json!("two"), json!("")));
            assert_eq!(stands(again), ("c".into(), json!("three"), json!("")));
        }
    }
}
