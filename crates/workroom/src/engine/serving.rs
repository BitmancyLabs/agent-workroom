//! How many agents a model server of the person's own answers at once, and what agents and the person are told of it.
//!
//! A person with one model server (llama.cpp on their own machine, say) can still run several agents on it: a task's
//! agent that hands parts of its work to helpers of its own, or two tasks at the same time. The server decides how
//! many of their requests it answers at once (llama.cpp's `--parallel`, its slots); the rest wait their turn. With
//! one slot nine agents take turns, and each turn reads that agent's conversation again: in a real run on Qwen 4
//! (December 2026) a task's eight helpers spent three quarters of the server's time reading their conversations
//! again, and none ran beside another. Nothing said so, to the agent that started them or to the person watching.
//!
//! - **Asked of the server**: llama.cpp's `GET /props` says how many requests it answers at once (`total_slots`) and
//!   the room each gets (`n_ctx`, [`model_server::share_of`]). `model_server.rs` keeps the answer a while; another
//!   kind of server says nothing, and nothing is said.
//! - **The agent is told** the fact, beside where it runs ([`agent_note`]): that helpers it starts, and other tasks'
//!   agents on the same server, take turns with it. What it does with that is its own judgment and the person's
//!   notes: Workroom does not forbid helpers.
//! - **The person is told**, once a task, when its turn starts while other tasks' turns already use all the
//!   server answers at once ([`busy_words`]): the task will be slower than usual, and why.
//! - **Accounts** shows it on the server's row (`model_server::server_answers`'s `at_once` and `room`).

use agent::server::ModelServer;

use super::*;

/// How many requests a model server answers at once, and the room in tokens it gives each, when it says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::engine) struct Serving {
    pub at_once: u32,
    pub room: Option<u32>,
}

/// How the server serves its model, asked of it unless it was asked lately ([`model_server::props_lately`]). The
/// question takes at most a few seconds; call it outside every lock. None for a key account's provider, an HTTPS
/// server, or a server that does not say.
pub(in crate::engine) fn serving(server: &ModelServer) -> Option<Serving> {
    let said = model_server::props_lately(server)?;
    let (at_once, room) = model_server::share_of(&said)?;
    Some(Serving { at_once, room })
}

/// What an agent on such a server is told, beside where it runs.
pub(in crate::engine) fn agent_note(s: Serving) -> String {
    if s.at_once == 1 {
        "\n\nThe model you run on is served by the person's own model server, which answers one request at a time. \
         Helpers or sub-agents you start, and the agents of other tasks on the same server, take turns with you \
         instead of working beside you: splitting work among them does not make it faster, and each one reads its \
         own conversation again on its turn."
            .to_string()
    } else {
        format!(
            "\n\nThe model you run on is served by the person's own model server, which answers up to {} requests \
             at once. Helpers or sub-agents you start share that with you and with the agents of other tasks on the \
             same server: beyond {} at once, each waits its turn.",
            s.at_once, s.at_once
        )
    }
}

/// What the person is told when a task's turn starts while other tasks already use all the server answers at once:
/// `here` are those of its own organization, by number and title, and `elsewhere` is how many are in another one, whose
/// work is not told of here. `server` is the account as the person reads it.
pub(in crate::engine) fn busy_words(
    server: &str,
    s: Serving,
    here: &[(i64, String)],
    elsewhere: usize,
) -> String {
    let many = if s.at_once == 1 {
        "one agent at a time".to_string()
    } else {
        format!("{} agents at a time", s.at_once)
    };
    let mut list: Vec<String> = here
        .iter()
        .take(3)
        .map(|(id, title)| format!("#{id} {}", clip(title, 60)))
        .collect();
    let more = here.len() - list.len();
    if more > 0 {
        list.push(format!("{more} more"));
    }
    match elsewhere {
        0 => {}
        1 => list.push("one in another organization".into()),
        n => list.push(format!("{n} in other organizations")),
    }
    let last = list.pop().unwrap_or_default();
    let list = if list.is_empty() {
        last
    } else {
        format!("{} and {last}", list.join(", "))
    };
    let others = here.len() + elsewhere;
    let (tasks, them) = if others == 1 {
        ("task uses", "it")
    } else {
        ("tasks use", "them")
    };
    format!(
        "{server} answers {many}, and {others} other {tasks} it now ({list}): this task's agent takes turns with \
         {them}, so it will be slower than usual."
    )
}

impl Engine {
    /// What the task's agent is told of how its server serves its model; none for a quick chat, an account with a
    /// sign-in or a key, or a server that does not say.
    pub(in crate::engine) fn serving_note(&self, ctx: &TurnCtx) -> Option<String> {
        let agent = self.task_agent(ctx.task_id).ok()?;
        let server = agent.server.as_ref().filter(|s| s.key.is_none())?;
        serving(server).map(agent_note)
    }

    /// Tell the person, when a task's turn starts, that other tasks' turns already use all its model server answers
    /// at once, so its agent will take turns with them. Once a task.
    pub(in crate::engine) fn serving_notice(&self, ctx: &TurnCtx) {
        if ctx.read_only || !ctx.own_server {
            return;
        }
        let Ok(agent) = self.task_agent(ctx.task_id) else {
            return;
        };
        let Some(server) = agent.server.as_ref().filter(|s| s.key.is_none()) else {
            return;
        };
        let Some(s) = serving(server) else {
            return;
        };
        let told = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT COUNT(*) AS n FROM events WHERE task_id = ?1 AND kind = 'note' \
                     AND data LIKE '%\"server_busy\":true%'",
                    params![ctx.task_id],
                )
            })
            .ok()
            .flatten()
            .and_then(|r| r["n"].as_i64())
            .unwrap_or(0);
        if told > 0 {
            return;
        }
        let running = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT DISTINCT s.task_id AS task_id FROM turns t JOIN sessions s ON s.id = t.session_id \
                     WHERE t.state = 'running' AND s.task_id <> ?1 ORDER BY s.task_id",
                    params![ctx.task_id],
                )
            })
            .unwrap_or_default();
        let mine = model_server::server_key(server);
        let others: Vec<i64> = running
            .iter()
            .filter_map(|r| r["task_id"].as_i64())
            .filter(|id| {
                self.task_agent(*id)
                    .ok()
                    .and_then(|a| a.server.as_ref().map(model_server::server_key))
                    .is_some_and(|k| k == mine)
            })
            .collect();
        if others.len() < s.at_once as usize {
            return;
        }
        let Ok(placed) = self.placed() else {
            return;
        };
        let org = placed.of_task(ctx.task_id);
        let (here, elsewhere): (Vec<i64>, Vec<i64>) = others
            .into_iter()
            .partition(|id| placed.of_task(*id) == org);
        let here: Vec<(i64, String)> = here
            .into_iter()
            .map(|id| {
                let title = self.task(id).map(|t| t.title).unwrap_or_default();
                (id, title)
            })
            .collect();
        let words = busy_words(&self.account_name(&agent.id), s, &here, elsewhere.len());
        self.emit(
            ctx.task_id,
            ctx.sid,
            "note",
            json!({"text": words, "server_busy": true}),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_is_told_whether_helpers_run_beside_it() {
        let one = agent_note(Serving {
            at_once: 1,
            room: Some(131_072),
        });
        assert!(one.contains("one request at a time"), "{one}");
        assert!(one.contains("does not make it faster"), "{one}");
        let four = agent_note(Serving {
            at_once: 4,
            room: None,
        });
        assert!(four.contains("up to 4 requests at once"), "{four}");
        assert!(four.contains("beyond 4 at once"), "{four}");
    }

    #[test]
    fn the_person_is_told_who_shares_the_server() {
        let s = Serving {
            at_once: 1,
            room: None,
        };
        let one = busy_words("Qwen on this machine", s, &[(12, "Fix the menu".into())], 0);
        assert_eq!(
            one,
            "Qwen on this machine answers one agent at a time, and 1 other task uses it now (#12 Fix the menu): \
             this task's agent takes turns with it, so it will be slower than usual."
        );
        let many: Vec<(i64, String)> = (1..=5).map(|i| (i, format!("Task {i}"))).collect();
        let five = busy_words(
            "Local",
            Serving {
                at_once: 4,
                room: None,
            },
            &many,
            0,
        );
        assert!(
            five.starts_with("Local answers 4 agents at a time, and 5 other tasks use it now (#1 Task 1, #2 Task 2, #3 Task 3 and 2 more)"),
            "{five}"
        );
    }

    #[test]
    fn tasks_of_another_organization_are_only_counted() {
        let s = Serving {
            at_once: 1,
            room: None,
        };
        let one = busy_words("Local", s, &[], 1);
        assert!(
            one.contains("and 1 other task uses it now (one in another organization): "),
            "{one}"
        );
        let mixed = busy_words("Local", s, &[(12, "Fix the menu".into())], 2);
        assert!(
            mixed.contains(
                "and 3 other tasks use it now (#12 Fix the menu and 2 in other organizations): "
            ),
            "{mixed}"
        );
    }

    #[test]
    fn what_a_server_said_is_kept_a_while() {
        let server = ModelServer {
            scheme: agent::server::Scheme::Http,
            host: "127.0.0.1".into(),
            port: 9,
            model: "serving-test-model".into(),
            key: None,
            context_tokens: None,
        };
        let s = Serving {
            at_once: 2,
            room: Some(4096),
        };
        let said = json!({"total_slots": 2, "default_generation_settings": {"n_ctx": 4096}});
        model_server::said_before(&server, Duration::ZERO, Some(said.clone()));
        assert_eq!(
            serving(&server),
            Some(s),
            "a fresh answer is used, not asked"
        );
        // Past its age it is asked again: nothing answers on port 9, so nothing is known now.
        model_server::said_before(&server, Duration::from_secs(601), Some(said));
        assert_eq!(serving(&server), None);
    }
}
