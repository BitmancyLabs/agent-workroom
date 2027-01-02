//! Attempts at one piece of work, with a real engine over real folders: what is refused before the choice and after it, in
//! which words, and what the choice does. With agents at work: `tests/flow_tries.py` and `tests/flow_tries_cut.py`.

use super::*;
use crate::engine::finish_line::tests::{place, Place};

/// `n` tasks at rest, each with work of its own, as the attempts at one piece of work.
fn attempts(p: &Place, n: i64) -> (i64, Vec<i64>) {
    let tasks: Vec<i64> = (1..=n)
        .map(|i| p.task("a.txt", &format!("attempt {i}\n")))
        .collect();
    let base = p.e.row("tasks", tasks[0]).unwrap()["base_sha"].clone();
    let id = tried_as(p, &tasks, base.as_str().unwrap());
    (id, tasks)
}

fn tried_as(p: &Place, tasks: &[i64], base: &str) -> i64 {
    p.e.db(|c| {
        let id = db::insert(
            c,
            "INSERT INTO tries (project_id, title, base_sha, created_ts) VALUES (?1, 't', ?2, 1)",
            params![p.project, base],
        )?;
        for (place, task) in (1i64..).zip(tasks) {
            db::exec(
                c,
                "INSERT INTO attempts (task_id, try_id, place) VALUES (?1, ?2, ?3)",
                params![task, id, place],
            )?;
        }
        Ok(id)
    })
    .unwrap()
}

/// A task that has not begun.
fn unbegun(p: &Place) -> i64 {
    p.e.db(|c| {
        db::insert(
            c,
            "INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (?1, 't', 'p', 'new', 1)",
            params![p.project],
        )
    })
    .unwrap()
}

fn refused<T>(said: R<T>, with: &str) {
    match said {
        Ok(_) => panic!("not refused; expected: {with}"),
        // The words of the refusal are not printed: they can name an account.
        Err(e) => assert!(
            e.status == 409 && e.text.contains(with),
            "refused with other words than: {with}"
        ),
    }
}

#[test]
fn the_page_of_the_work_gets_all_of_each_attempt_with_long_ones_cut() {
    let p = place("tries-page", false);
    let (id, t) = attempts(&p, 2);
    p.works(t[1], "big.txt", &"a line of the letter\n".repeat(5_000));
    p.e.db(|c| {
        let session = db::insert(
            c,
            "INSERT INTO sessions (task_id, role, agent, state, created_ts) VALUES (?1, 'author', 'claude', 'idle', 1)",
            params![t[1]],
        )?;
        db::insert(
            c,
            "INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (1, ?1, ?2, 'say', ?3)",
            params![t[1], session, json!({"text": "é".repeat(5_000)}).to_string()],
        )?;
        db::insert(
            c,
            "INSERT INTO meter (turn_id, task_id, started_ts, state, account, kind, model, cost_usd, no_cost) \
             VALUES (77, ?1, 1, 'done', 'claude', 'claude', 'one', 0.5, '')",
            params![t[1]],
        )
    })
    .unwrap();
    let view = p.e.try_view(p.project, id).unwrap();
    let (short, long) = (&view["attempts"][0], &view["attempts"][1]);
    assert_eq!(view["prompt"], "p");
    assert_eq!(short["changes"]["files"][0]["path"], "a.txt");
    assert_eq!(short["changes"]["files"][0]["add"], 1);
    assert_eq!(short["changes"]["files"][0]["del"], 1);
    assert_eq!(short["said"], "");
    assert!(
        short["used"]["cost_usd"].is_null() && short["used"]["tokens"].is_null(),
        "what is not known is no 0"
    );
    assert_eq!(long["said"].as_str().unwrap().chars().count(), 4_000);
    assert_eq!(long["said_cut"], true);
    assert_eq!(long["changes"]["cut"], true);
    assert!(long["changes"]["patch"].as_str().unwrap().len() <= 61_000);
    assert_eq!(long["changes"]["add"], 5_001, "all of it is counted");
    assert_eq!(long["used"]["cost_usd"], 0.5);
    assert_eq!(
        p.e.try_view(p.project + 1, id).err().map(|e| e.status),
        Some(404),
        "not by the address of another project"
    );
}

/// Each order comes up in some of many draws, and nothing is lost: with three, one of the six is missing from 600 draws
/// about once in 10^46 runs.
#[test]
fn the_order_drawn_is_any_of_them_and_loses_nobody() {
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..600 {
        let mut all = ["a", "b", "c"];
        mixed(&mut all).unwrap();
        seen.insert(all);
    }
    let whole = seen.iter().all(|all| {
        let mut sorted = *all;
        sorted.sort_unstable();
        sorted == ["a", "b", "c"]
    });
    assert!(seen.len() == 6 && whole, "{seen:?}");
}

#[test]
fn whether_it_is_hidden_is_true_or_false() {
    let p = place("tries-hide", false);
    for hide in [json!("yes"), json!(1), json!([])] {
        let body = json!({"title": "t", "prompt": "p", "hide": hide, "attempts": [{"kind": "claude"}, {"kind": "claude"}]});
        let said = p.e.create_try(p.project, &body).err().unwrap();
        assert!(
            said.status == 400 && said.text.starts_with("hide is true or false"),
            "refused with other words"
        );
    }
    assert!(p.e.row("tries", 1).is_err(), "nothing was made");
}

#[test]
fn who_does_what_is_hidden_until_it_is_shown_or_chosen_and_never_again() {
    let p = place("tries-hidden", false);
    let hide = |id: i64| p.set("UPDATE tries SET hidden = 1 WHERE id = ?1", id);
    let (id, _) = attempts(&p, 2);
    let names = |v: &Value| {
        ["agent", "used"].map(|key| {
            v["attempts"]
                .as_array()
                .unwrap()
                .iter()
                .all(|a| !a[key].is_null())
        })
    };
    let view = p.e.try_view(p.project, id).unwrap();
    assert_eq!((names(&view), &view["hidden"]), ([true; 2], &json!(false)));
    hide(id);
    let view = p.e.try_view(p.project, id).unwrap();
    assert_eq!((names(&view), &view["hidden"]), ([false; 2], &json!(true)));
    let said = p.e.show_who(p.project, id).unwrap();
    assert_eq!([&said["hidden"], &said["was_hidden"]], [&json!(false); 2]);
    assert_eq!(names(&p.e.try_view(p.project, id).unwrap()), [true; 2]);
    // The choice shows it too, and the page can say that it was hidden.
    let (id, t) = attempts(&p, 2);
    hide(id);
    p.e.keep_attempt(p.project, id, &json!({"task": t[1]}))
        .unwrap_or_else(|_| panic!("not kept"));
    let view = p.e.try_view(p.project, id).unwrap();
    assert_eq!(
        (names(&view), &view["hidden"], &view["was_hidden"]),
        ([true; 2], &json!(false), &json!(true))
    );
}

/// What one attempt has used gives away who does it: the bell warns of its budget with no amount while that is hidden.
#[test]
fn a_budget_warns_of_a_hidden_attempt_without_what_it_used() {
    let p = place("tries-budget", false);
    let file = p.dir.join("settings.toml");
    std::fs::write(
        &file,
        "[agent]\nprogram = \"/bin/true\"\n[budgets.each]\nscope = \"item\"\nmeasure = \"usd\"\nlimit = 10\nperiod = \"total\"\nwarn_at = 50\n",
    )
    .unwrap();
    let settings = crate::settings::Settings::load_from(Some(file)).unwrap();
    let e = crate::engine::tests::engine_with(&p.dir, &settings, None);
    let (id, t) = attempts(&p, 2);
    p.set("UPDATE tries SET hidden = 1 WHERE id = ?1", id);
    let told = |turn: i64, task: i64| {
        e.db(|c| {
            db::exec(
                c,
                "INSERT INTO meter (turn_id, task_id, started_ts, state, account, kind, model, cost_usd, no_cost) \
                 VALUES (?1, ?2, 1, 'done', 'claude', 'claude', 'one', 7.25, '')",
                params![turn, task],
            )
        })
        .unwrap();
        let agent = e.agent_of_task(task).unwrap();
        let pass = e.budget_gate(&e.row("tasks", task).unwrap(), &agent, "person", None);
        e.budget_passed(&pass.unwrap_or_else(|_| panic!("the budget is not used up")));
        let bell = "SELECT title, body FROM notices WHERE task_id = ?1 AND kind = 'budget'";
        let row = e
            .db(|c| db::one(c, bell, params![task]))
            .unwrap()
            .expect("a notice");
        format!("{}. {}", row["title"], row["body"])
    };
    let hidden = told(77, t[0]);
    assert!(
        hidden.contains("The budget for each work item has reached its warning")
            && !hidden.contains(['$', '%', '7']),
        "{hidden}"
    );
    // Shown, it says all of it, as for any task.
    e.show_who(p.project, id).unwrap();
    let shown = told(78, t[1]);
    assert!(
        shown.contains("is 72% used") && shown.contains("$7.25 of $10.00"),
        "{shown}"
    );
}

/// What the person is told under a failed check names only what they can do: before the choice nothing is sent to the
/// attempt's agent, and it is not given to another.
#[test]
fn a_failed_check_of_an_attempt_says_that_it_can_be_sent_once_it_is_kept() {
    let p = place("tries-check-said", false);
    let own = p.task("b.txt", "of its own\n");
    let (_, t) = attempts(&p, 2);
    // The last thing said, after a check of Workroom's own failed.
    let said = |task: i64| {
        let at = p.e.row("tasks", task).unwrap()["worktree"].clone();
        let head = worktree::head(Path::new(at.as_str().unwrap())).unwrap();
        p.e.after_failed_check(
            (task, check_fix::Which::Full),
            ("workroom", &head),
            ("failed", "it ended with 1"),
            "make test",
            "",
        );
        let last =
            p.e.db(|c| {
                db::one(
                    c,
                    "SELECT data FROM events WHERE task_id = ?1 AND kind = 'note' ORDER BY id DESC LIMIT 1",
                    params![task],
                )
            });
        last.unwrap().unwrap()["data"].as_str().unwrap().to_string()
    };
    let once = "You can send it to the agent once you have kept this attempt.";
    let no_way = |s: &str| s.contains("Switch this task") || s.contains("press Send it");
    for task in [own, t[0]] {
        p.e.db(|c| {
            db::insert(
                c,
                "INSERT INTO turns (session_id, prompt, state, outcome, started_ts) \
                 SELECT id, 'p', 'failed', 'You are not logged in. Please run /login', 1 FROM sessions WHERE task_id = ?1",
                params![task],
            )
        })
        .unwrap();
        let account = said(task);
        // What was said is not printed here: it names an account.
        assert!(account.contains("is not signed in"), "why it was not sent");
        assert_eq!(
            (account.contains(once), no_way(&account)),
            (task != own, task == own),
            "what the person can do, for an attempt and for a task of its own"
        );
        // Its turn ended well after all, and the check failed as often as the project sends it back.
        p.e.db(|c| {
            db::exec(
                c,
                "UPDATE turns SET state = 'done', outcome = '' WHERE session_id IN (SELECT id FROM sessions WHERE task_id = ?1)",
                params![task],
            )?;
            for n in 1..=2 {
                let sent = json!({"by": "workroom", "text": format!("{} {n}", check_fix::FIX_OPENING)});
                db::insert(
                    c,
                    "INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (1, ?1, 0, 'prompt', ?2)",
                    params![task, sent.to_string()],
                )?;
            }
            Ok(())
        })
        .unwrap();
        let rounds = said(task);
        assert!(rounds.contains("2 times in a row"), "{rounds}");
        assert_eq!(
            (rounds.contains(once), no_way(&rounds)),
            (task != own, task == own),
            "{rounds}"
        );
    }
}

/// How often the record's writer was given this action.
fn recorded(p: &Place, id: i64) -> i64 {
    p.e.row("tries", id).unwrap()["recorded"].as_i64().unwrap()
}

#[test]
fn before_the_choice_an_attempt_is_not_finished_sent_on_or_moved() {
    let p = place("tries-gates", false);
    let (_, t) = attempts(&p, 2);
    let first = "one of 2 attempts at the same work. Choose the one to keep first";
    refused(
        p.finish(t[0]),
        &format!("Not finished: this task is {first}"),
    );
    refused(p.e.update_by(t[0], "person"), "Not updated: this task");
    refused(
        p.e.prompt_from_person(t[0], &json!({"text": "go on"})),
        "Not sent: this task",
    );
    refused(
        p.e.set_runs_as(t[0], &json!({"runs_as": "claude"})),
        "Not given to another agent",
    );
    refused(
        p.e.set_config(t[0], &json!({"model": "other"})),
        "Not changed",
    );
    let other = p.task("b.txt", "other\n");
    refused(
        p.e.add_link(other, &json!({"task": t[0], "as": "blocked_by"}), "person"),
        "Not linked",
    );
    refused(
        p.e.after_of_new_task(p.project, &json!([t[0]])),
        "Not made to start after",
    );
    assert_eq!(p.e.fallback_from("claude", t[0]), None);
    // An agent is given its tools in a turn: with none, neither has this one, whatever the task is.
    let turn = "INSERT INTO turns (session_id, prompt, state, started_ts) \
                SELECT id, 'p', 'running', 1 FROM sessions WHERE task_id = ?1";
    p.set(turn, t[0]);
    p.set(turn, other);
    assert!(p.e.newest_for(t[0]).is_none() && p.e.newest_for(other).is_some());
    let over = "UPDATE turns SET state = 'done' \
                WHERE session_id IN (SELECT id FROM sessions WHERE task_id = ?1)";
    p.set(over, t[0]);
    p.set(over, other);
    assert_eq!(p.read("a.txt"), "one\n", "nothing of it went in");
    p.finish(other).unwrap();
}

#[test]
fn the_one_that_is_kept_is_a_task_like_any_other_and_the_others_are_gone() {
    let p = place("tries-keep", false);
    let (id, t) = attempts(&p, 3);
    let view =
        p.e.keep_attempt(p.project, id, &json!({"task": t[1]}))
            .unwrap();
    assert_eq!(
        (&view["state"], &view["kept_task"]),
        (&json!("kept"), &json!(t[1]))
    );
    let rows: Vec<&Value> = view["attempts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| &a["own_row"])
        .collect();
    assert_eq!(
        rows,
        [&json!(false), &json!(true), &json!(false)],
        "which of them a list shows"
    );
    assert_eq!(
        (p.state(t[0]), p.state(t[1]), p.state(t[2])),
        ("discarded".into(), "idle".into(), "discarded".into())
    );
    // Even brought back by hand, another one is refused in words that say where the work goes on, and behind them by
    // the database.
    p.e.db(|c| {
        db::exec(
            c,
            "UPDATE tasks SET state = 'idle' WHERE id = ?1",
            params![t[0]],
        )
    })
    .unwrap();
    refused(
        p.finish(t[0]),
        &format!("another attempt at the same work was kept, task {}", t[1]),
    );
    let past = p.e.db(|c| {
        db::exec(
            c,
            "INSERT INTO finish_line (task_id, project_id, pos, since, run, state, seen) VALUES (?1, ?2, 1, 1, 1, 'waits', 'c')",
            params![t[0], p.project],
        )
    });
    assert!(past
        .unwrap_err()
        .text
        .contains("another attempt at this work"));
    p.finish(t[1]).unwrap();
    p.wait("the kept one is in", || p.state(t[1]) == "merged");
    assert_eq!(p.read("a.txt"), "attempt 2\n");
}

#[test]
fn of_two_keeps_at_one_moment_one_wins() {
    let p = place("tries-two-keeps", false);
    let (id, t) = attempts(&p, 2);
    let gate = std::sync::Barrier::new(2);
    let said: Vec<R<Value>> = std::thread::scope(|s| {
        let both: Vec<_> = t
            .iter()
            .map(|&task| {
                let (gate, p) = (&gate, &p);
                s.spawn(move || {
                    gate.wait();
                    p.e.keep_attempt(p.project, id, &json!({ "task": task }))
                })
            })
            .collect();
        both.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert_eq!(said.iter().filter(|r| r.is_ok()).count(), 1);
    let kept = p.e.row("tries", id).unwrap()["kept_task"].as_i64().unwrap();
    let lost = if kept == t[0] { t[1] } else { t[0] };
    assert_eq!(
        (p.state(kept), p.state(lost)),
        ("idle".into(), "discarded".into())
    );
}

#[test]
fn a_choice_is_made_once_and_only_among_its_own_attempts() {
    let p = place("tries-once", false);
    let (id, t) = attempts(&p, 2);
    let other = p.task("b.txt", "x\n");
    assert_eq!(
        p.e.keep_attempt(p.project, id, &json!({"task": other}))
            .unwrap_err()
            .status,
        404
    );
    assert_eq!(
        p.e.keep_attempt(p.project + 1, id, &json!({"task": t[0]}))
            .unwrap_err()
            .status,
        404
    );
    p.e.keep_no_attempt(p.project, id).unwrap();
    assert_eq!(
        (p.state(t[0]), p.state(t[1])),
        ("discarded".into(), "discarded".into())
    );
    refused(
        p.e.keep_no_attempt(p.project, id),
        "none of these attempts was kept",
    );
    refused(p.e.start_try(p.project, id), "none starts again");
    assert_eq!(recorded(&p, id), 1);
    assert_eq!(p.state(other), "idle");
}

#[test]
fn a_choice_that_was_only_written_is_brought_to_its_end_later() {
    let p = place("tries-cut", false);
    let (id, t) = attempts(&p, 2);
    let sql = "UPDATE tries SET state = 'kept', kept_task = ?1, chosen_by = 'local' WHERE id = ?2";
    p.e.db(|c| db::exec(c, sql, params![t[0], id])).unwrap();
    // No turn starts in the other one meanwhile.
    refused(
        p.e.not_given_up(t[1]),
        "another attempt at the same work was kept",
    );
    p.e.not_given_up(t[0]).unwrap();
    p.e.settle_tries();
    assert_eq!(
        (p.state(t[0]), p.state(t[1]), recorded(&p, id)),
        ("idle".into(), "discarded".into(), 1)
    );
}

#[test]
fn an_attempt_that_is_not_kept_takes_its_side_questions_along() {
    let p = place("tries-side", false);
    let (id, t) = attempts(&p, 2);
    let ask = |task: i64| {
        let row = p.e.row("tasks", task).unwrap();
        let side = p.e.new_side(&row, "Why this way?").unwrap();
        let sid = p.e.author_session(side).unwrap()["id"].as_i64().unwrap();
        p.e.emit(side, sid, "say", json!({"text": "It is shorter."}));
        let login = p.e.home.join(format!("login/s{sid}"));
        std::fs::create_dir_all(login.join("projects")).unwrap();
        (side, login)
    };
    let (kept, gone) = (ask(t[0]), ask(t[1]));
    p.e.keep_attempt(p.project, id, &json!({"task": t[0]}))
        .unwrap();
    let said = |side: i64| {
        let sql = "SELECT id FROM events WHERE task_id = ?1 AND kind = 'say'";
        p.e.db(|c| db::rows(c, sql, params![side])).unwrap().len()
    };
    assert_eq!((p.state(t[1]), p.state(gone.0)), {
        let ended = || "discarded".to_string();
        (ended(), ended())
    });
    assert!(said(gone.0) == 0 && !gone.1.exists());
    assert!(p.e.side_rows(t[1]).unwrap().is_empty());
    // The kept one's stays with it.
    assert_eq!(p.state(kept.0), "idle");
    assert!(said(kept.0) == 1 && kept.1.exists());
}

#[test]
fn one_an_earlier_workroom_finished_is_the_one_that_was_kept() {
    let p = place("tries-older", false);
    let (id, t) = attempts(&p, 2);
    let sql = "UPDATE tasks SET state = 'merged', merge_sha = 'm' WHERE id = ?1";
    p.e.db(|c| db::exec(c, sql, params![t[1]])).unwrap();
    p.e.settle_tries();
    let row = p.e.row("tries", id).unwrap();
    assert_eq!(
        (&row["state"], &row["kept_task"], &row["chosen_by"]),
        (&json!("kept"), &json!(t[1]), &json!(""))
    );
    assert_eq!(
        (p.state(t[0]), p.state(t[1])),
        ("discarded".into(), "merged".into())
    );
}

#[test]
fn with_the_last_one_discarded_the_work_is_over_and_with_one_left_it_is_not() {
    let p = place("tries-all-gone", false);
    let (id, t) = attempts(&p, 2);
    p.e.discard(t[0]).unwrap();
    p.e.settle_tries();
    assert_eq!(p.e.row("tries", id).unwrap()["state"], "open");
    refused(
        p.e.keep_attempt(p.project, id, &json!({"task": t[0]})),
        "was discarded",
    );
    p.e.discard(t[1]).unwrap();
    p.e.settle_tries();
    assert_eq!(p.e.row("tries", id).unwrap()["state"], "none");
}

#[test]
fn a_later_attempt_starts_from_the_noted_commit_and_from_no_other() {
    for kept in [false, true] {
        let p = place(
            if kept {
                "tries-base-kept"
            } else {
                "tries-base"
            },
            kept,
        );
        let (a, b) = (unbegun(&p), unbegun(&p));
        let id = tried_as(&p, &[a, b], "");
        let base = |t: i64| {
            p.e.row("tasks", t).unwrap()["base_sha"]
                .as_str()
                .unwrap()
                .to_string()
        };
        p.e.worktree_and_session(a, "person").unwrap();
        assert_eq!(p.e.row("tries", id).unwrap()["base_sha"], json!(base(a)));
        // The project moves on: in a plain folder by the person's own edit.
        if kept {
            std::fs::write(p.dir.join("project/b.txt"), "moved on\n").unwrap();
        } else {
            let other = p.task("b.txt", "moved on\n");
            p.finish(other).unwrap();
            p.wait("the other is in", || p.state(other) == "merged");
        }
        p.e.worktree_and_session(b, "person").unwrap();
        assert_eq!(base(b), base(a));
        let copy = p.dir.join(format!("home/worktrees/t{b}/b.txt"));
        assert_eq!(std::fs::read_to_string(copy).unwrap(), "one\n");
        // One that is no attempt starts from the project as it is now.
        let plain = unbegun(&p);
        p.e.worktree_and_session(plain, "person").unwrap();
        assert_ne!(base(plain), base(a));
    }
}

#[test]
fn where_the_noted_commit_is_gone_the_attempt_says_so_and_does_not_start() {
    let p = place("tries-base-gone", false);
    let (a, b) = (unbegun(&p), unbegun(&p));
    tried_as(&p, &[a, b], &"d".repeat(40));
    refused(
        p.e.worktree_and_session(b, "person"),
        "does not have it any more",
    );
    let row = p.e.row("tasks", b).unwrap();
    assert_eq!(
        (&row["state"], &row["worktree"]),
        (&json!("new"), &json!(""))
    );
    assert!(row["note"]
        .as_str()
        .unwrap()
        .contains("does not have it any more"));
}

#[test]
fn a_request_for_one_task_cannot_ask_for_attempts() {
    let p = place("tries-asked", false);
    let body = json!({"project_id": p.project, "title": "t", "prompt": "p",
        "attempts": [{"agent": "a"}, {"agent": "b"}]});
    // A schedule, a hook, a workflow's action and a coordinator all make their task here.
    for by in ["person", "schedule:x", "hook:x", "lead:1", "agent"] {
        refused(p.e.create_task_by(&body, by, None), "only a person");
    }
    for tool in ["start_task", "propose_task"] {
        refused(p.e.call_for_attempts(1, tool, &body), "only a person");
    }
    // Nor do the person's own attempts change several projects.
    let several =
        json!({"title": "t", "prompt": "p", "also": [p.project + 1], "attempts": [{}, {}]});
    refused(
        p.e.create_try(p.project, &several),
        "A task that changes several projects can't be given to several agents yet.",
    );
    assert!(p
        .e
        .db(|c| db::rows(c, "SELECT id FROM tasks", []))
        .unwrap()
        .is_empty());
}

#[test]
fn an_attempt_has_no_tool_that_writes_for_others_before_it_is_kept() {
    let p = place("tries-tools", false);
    let (id, t) = attempts(&p, 2);
    let all = || {
        vec![
            json!({"name": "memory_read"}),
            json!({"name": "memory_write"}),
            json!({"name": "propose_task"}),
            json!({"name": "suggest_note"}),
            json!({"name": "suggest_skill"}),
            json!({"name": "read_skill"}),
        ]
    };
    assert_eq!(
        p.e.tools_for_attempt(t[0], all()),
        [
            json!({"name": "memory_read"}),
            json!({"name": "read_skill"})
        ]
    );
    let said =
        p.e.call_for_attempts(t[0], "memory_write", &json!({}))
            .unwrap_err()
            .text;
    assert!(
        !said.contains("attempt"),
        "it is not told of the others: {said}"
    );
    assert!(!p.e.not_given_words(t[0]).contains("attempt"));
    p.e.keep_attempt(p.project, id, &json!({"task": t[0]}))
        .unwrap();
    assert_eq!(p.e.tools_for_attempt(t[0], all()).len(), all().len());
    p.e.call_for_attempts(t[0], "memory_write", &json!({}))
        .unwrap();
}

/// A Finish as an earlier Workroom, which knows no attempts, left it: its place in the line.
fn finished_there(p: &Place, task: i64) {
    let head = worktree::head(&p.dir.join(format!("home/worktrees/t{task}"))).unwrap();
    p.e.db(|c| {
        db::exec(
            c,
            "INSERT INTO finish_line (task_id, project_id, pos, since, run, state, seen, choices, checked, rounds, person_id) \
             VALUES (?1, ?2, (SELECT COALESCE(MAX(pos), 0) + 1 FROM finish_line), 1, 1, 'waits', ?3, '', 0, 0, '')",
            params![task, p.project, head],
        )
    })
    .unwrap();
}

#[test]
fn an_attempt_that_waits_in_the_line_leaves_it_and_nobody_waits_behind_it() {
    let p = place("tries-line", false);
    let (_, t) = attempts(&p, 2);
    let other = p.task("b.txt", "other\n");
    p.held(|| {
        finished_there(&p, t[0]);
        finished_there(&p, other);
    });
    p.wait("the other is in", || p.state(other) == "merged");
    let view = p.view(t[0]);
    assert_eq!(view["state"], "left", "{view}");
    assert!(
        view.to_string().contains("Choose the one to keep first"),
        "{view}"
    );
    assert_eq!(
        (p.state(t[0]), p.read("a.txt")),
        ("idle".into(), "one\n".into())
    );
}

/// Which branches a view leaves out: every open attempt's but its own, also one that was discarded by itself, and none
/// once the choice is made. With no open attempt there is nothing to leave out.
#[test]
fn the_branches_of_open_attempts_are_kept_apart_until_the_choice() {
    let p = place("tries-apart", false);
    let other = p.task("b.txt", "other\n");
    assert_eq!(
        p.e.branches_apart("task/none").unwrap(),
        Vec::<String>::new()
    );
    let (id, t) = attempts(&p, 3);
    let both = |i: i64| [format!("task/t{i}"), format!("workroom-check/t{i}")];
    let apart = |own: i64| {
        let mut names = p.e.branches_apart(&format!("task/t{own}")).unwrap();
        names.sort();
        names
    };
    let of = |tasks: &[i64]| {
        let mut names: Vec<String> = tasks.iter().flat_map(|i| both(*i)).collect();
        names.sort();
        names
    };
    assert_eq!(apart(t[0]), of(&t[1..]));
    assert_eq!(apart(other), of(&t));
    p.e.discard(t[2]).unwrap();
    assert_eq!(apart(other), of(&t), "one is given up, the choice is open");
    p.e.keep_attempt(p.project, id, &json!({"task": t[0]}))
        .unwrap();
    assert_eq!(apart(other), Vec::<String>::new());

    // One that is just starting: its branch may be there before its row says so.
    let new = unbegun(&p);
    tried_as(&p, &[new], "");
    assert_eq!(
        apart(other),
        [
            format!("workroom-check/t{new}"),
            format!("workroom/t{new}-t")
        ]
    );
}

/// Where it cannot be read which branches are open attempts, a check gets no view rather than one that shows them.
#[test]
fn a_check_gets_no_view_where_the_attempts_cannot_be_read() {
    let p = place("tries-unread", false);
    let other = p.task("b.txt", "other\n");
    let wt = p.dir.join(format!("home/worktrees/t{other}"));
    let head = worktree::head(&wt).unwrap();
    let work = p.dir.join("work");
    std::fs::create_dir_all(&work).unwrap();
    p.e.check_git_view(&p.dir.join("view"), &wt, &work, &head);
    assert!(work.join(".git").is_file());

    std::fs::remove_file(work.join(".git")).unwrap();
    p.e.db(|c| {
        c.execute_batch("ALTER TABLE attempts RENAME TO away")
            .map_err(|e| e.to_string())
    })
    .unwrap();
    p.e.check_git_view(&p.dir.join("view-2"), &wt, &work, &head);
    assert!(!work.join(".git").exists() && !p.dir.join("view-2").exists());
}

#[test]
fn beside_one_an_earlier_workroom_finished_none_is_chosen() {
    for none in [false, true] {
        let p = place(
            if none {
                "tries-in-none"
            } else {
                "tries-in-keep"
            },
            false,
        );
        let (id, t) = attempts(&p, 2);
        p.set(
            "UPDATE tasks SET state = 'merged', merge_sha = 'm' WHERE id = ?1",
            t[0],
        );
        // Asked for before the clock has looked.
        let said = if none {
            p.e.keep_no_attempt(p.project, id)
        } else {
            p.e.keep_attempt(p.project, id, &json!({"task": t[1]}))
        };
        refused(
            said,
            &format!("the choice is made already: task {} was kept", t[0]),
        );
        let row = p.e.row("tries", id).unwrap();
        assert_eq!(
            (&row["state"], &row["kept_task"]),
            (&json!("kept"), &json!(t[0]))
        );
    }
}
