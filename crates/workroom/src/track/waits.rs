//! What agents waited for: how long the tools of the turns that [`super::patterns::answer`] counts ran, by the command or
//! the tool. By fixed rules, with no model. Which call belongs to which turn is [`super::calls`]'s, as for
//! `workroom task times`, so the two agree on a task; what a command is called is [`super::command_names`]'s.

use std::collections::{BTreeMap, HashMap};

use agent::rules;
use rusqlite::{params, Connection};
use serde_json::{json, Value};

use super::calls::{self, own, Call};
use super::command_names::{named, plain, plain_word};
use super::count::{self, Turn};
use super::turn_times::{clip_still, covered};
use super::{err, patterns};

const MOST_KINDS: usize = 8;
/// What is read of a call: its whole event only where that holds a command.
const ASKED: &str = "CASE WHEN json_extract(data, '$.kind') = 'acp:execute' \
    OR json_type(data, '$.input.command') IS NOT NULL THEN data \
    ELSE json_object('kind', json_extract(data, '$.kind')) END";

#[derive(Default)]
struct Kind {
    calls: usize,
    seconds: i64,
    alone: i64,
    by_task: BTreeMap<i64, (String, i64, i64)>,
}

#[derive(Default)]
pub(super) struct Waits {
    seconds: i64,
    not_known: usize,
    kinds: BTreeMap<String, Kind>,
}

/// One thing waited for: the kinds it counts for, whether it is for its one kind alone, and when it ran.
struct Wait {
    kinds: Vec<String>,
    alone: bool,
    spans: Vec<(i64, i64)>,
}

impl Waits {
    /// Count the turns of a task that are `org`'s. `turns`: all of the task's, each with its start and end; `still`: the
    /// times a turn waited for a person's answer.
    pub(super) fn add_task<'a>(
        &mut self,
        c: &Connection,
        task: &count::Task,
        turns: &[(&Turn, i64, i64)],
        org: &str,
        still: impl Fn(i64) -> &'a [(i64, i64)],
    ) -> Result<(), String> {
        let sql = "SELECT t.id, t.session_id FROM sessions s JOIN turns t ON t.session_id = s.id WHERE s.task_id = ?1";
        let mut of = c.prepare_cached(sql).map_err(err)?;
        let of = of.query_map(params![task.id], |r| Ok((r.get(0)?, r.get(1)?)));
        let sessions: HashMap<i64, i64> =
            of.map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
        let placed = turns.iter().map(|&(t, from, to)| calls::Turn {
            id: t.id,
            session: sessions.get(&t.id).copied().unwrap_or(0),
            from,
            to,
        });
        let placed: Vec<calls::Turn> = placed.collect();
        let (events, seen) = calls::events_of(c, task.id, ASKED)?;
        let each = calls::by_turn(&placed, &events, &seen);
        for ((turn, from, to), calls) in turns.iter().zip(each) {
            if turn.org != org {
                continue;
            }
            match calls {
                Some(calls) => self.add_turn(task, &calls, *from, *to, still(turn.id)),
                None => self.not_known += 1,
            }
        }
        Ok(())
    }

    fn add_turn(
        &mut self,
        task: &count::Task,
        calls: &[Call],
        from: i64,
        to: i64,
        still: &[(i64, i64)],
    ) {
        let still: Vec<(i64, i64)> = clip_still(to, still)
            .into_iter()
            .map(|(a, b)| (a.max(from), b))
            .collect();
        // Without the times in which the turn waited for a person.
        let ran = |spans: &[(i64, i64)]| covered([spans, &still].concat()) - covered(still.clone());
        let waits = waits_of(calls);
        let all: Vec<(i64, i64)> = waits.iter().flat_map(|w| w.spans.clone()).collect();
        self.seconds += ran(&all);
        let mut mine: BTreeMap<&str, Vec<&Wait>> = BTreeMap::new();
        for wait in &waits {
            for kind in &wait.kinds {
                mine.entry(kind).or_default().push(wait);
            }
        }
        for (name, waits) in mine {
            let spans = |alone: bool| -> Vec<(i64, i64)> {
                let waits = waits.iter().filter(|w| w.alone || !alone);
                waits.flat_map(|w| w.spans.clone()).collect()
            };
            let kind = self.kinds.entry(name.to_string()).or_default();
            let seconds = ran(&spans(false));
            kind.calls += waits.len();
            kind.seconds += seconds;
            kind.alone += ran(&spans(true));
            let of = kind.by_task.entry(task.id);
            of.or_insert_with(|| (task.title.clone(), task.project, 0))
                .2 += seconds;
        }
    }

    /// `worked`: all the working seconds of the turns counted.
    pub(super) fn told(
        self,
        worked: i64,
        org: &str,
        org_of: &impl Fn(i64) -> Option<String>,
    ) -> Value {
        let share = |part: i64, of: i64| (of > 0).then(|| part as f64 / of as f64);
        let mut kinds: Vec<(String, Kind)> = self.kinds.into_iter().collect();
        kinds.sort_by_key(|(_, k)| std::cmp::Reverse(k.seconds)); // of two that took as long, by name
        kinds.truncate(MOST_KINDS);
        let kinds = kinds.into_iter().map(|(name, k)| {
            json!({"kind": name, "calls": k.calls, "seconds": k.seconds, "share_seconds": share(k.seconds, self.seconds),
                "alone_seconds": k.alone, "tasks": k.by_task.len(), "examples": patterns::examples(k.by_task, org, org_of)})
        });
        json!({"seconds": self.seconds, "share_seconds": share(self.seconds, worked), "turns_not_known": self.not_known,
            "kinds": kinds.collect::<Vec<_>>()})
    }
}

/// The calls of a turn. The waits for a run of a check are one with the call that began it in the same turn.
fn waits_of(calls: &[Call]) -> Vec<Wait> {
    let mut out: Vec<Wait> = Vec::new();
    let mut runs: HashMap<i64, usize> = HashMap::new();
    for call in calls {
        let new = out.len();
        let run = call.waits.or(call.gave);
        let at = run.map_or(new, |n| *runs.entry(n).or_insert(new));
        if at == new {
            let (kinds, alone) = kinds_of(call);
            let spans = Vec::new();
            out.push(Wait {
                kinds,
                alone,
                spans,
            });
        }
        out[at].spans.push((call.from, call.to));
    }
    out
}

/// What a call counts for, and whether for that alone.
fn kinds_of(call: &Call) -> (Vec<String>, bool) {
    let data: Value = serde_json::from_str(&call.data).unwrap_or_default();
    let (input, kind) = (&data["input"], data["kind"].as_str().unwrap_or(""));
    let named_so = |name: &str, fits: bool| if fits { name } else { "another tool" }.to_string();
    let one = match (own(&call.tool), kind.strip_prefix("acp:")) {
        (Some("run_check"), _) => match input["command"].as_str() {
            Some(line) => return of_line(line),
            None => "check".into(),
        },
        (Some(own), _) => named_so(own, plain(own)),
        (None, Some("execute")) => {
            // A request `command_of` reads no command from, with fields it does not know beside Antigravity CLI's
            // `CommandLine`: the title is the line.
            let title = || {
                input["CommandLine"]
                    .is_string()
                    .then_some(call.tool.clone())
            };
            match rules::command_of(kind, input).or_else(title) {
                Some(line) => return of_line(&line),
                None => "execute".into(),
            }
        }
        (None, Some(kind)) if kind != "other" => kind.into(),
        _ => match rules::command_of(&call.tool, input) {
            Some(line) => return of_line(&line),
            // A title is free words; the name of a tool is none, however long it is.
            None if kind.is_empty() => named_so(&call.tool, plain(&call.tool)),
            None => named_so(&call.tool, plain_word(&call.tool)),
        },
    };
    (vec![one], true)
}

fn of_line(line: &str) -> (Vec<String>, bool) {
    let found = named(line);
    match found.names.len() {
        0 if found.unsure => (vec!["a command".into()], true),
        0 => (vec!["looking at files".into()], true),
        n => (found.names, n == 1 && !found.cut),
    }
}

#[cfg(test)]
mod tests {
    use super::super::{patterns::Db, turn_times::Down};
    use super::*;

    impl Db {
        /// A call of `tool` in a session, and its answer where it came back.
        fn call(
            &mut self,
            (task, session): (i64, i64),
            (from, to): (i64, i64),
            tool: &str,
            input: Value,
            said: &str,
        ) {
            let id = self.ev + 1;
            // "execute File docs/x.md": the kind and the title of another agent program's.
            let (kind, name) = match tool.split_once(": ") {
                Some((kind, title)) => (json!(format!("acp:{kind}")), title),
                None => (Value::Null, tool),
            };
            let call = json!({"id": id, "name": name, "kind": kind, "input": input});
            self.event(task, session, from, "tool", &call);
            if to > 0 {
                self.event(
                    task,
                    session,
                    to,
                    "tool_result",
                    &json!({"id": id, "text": said}),
                );
            }
        }

        fn bash(&mut self, task: i64, span: (i64, i64), line: &str) {
            self.call((task, task), span, "Bash", json!({"command": line}), "");
        }

        fn waits(&self, now: i64, downs: &[Down]) -> Value {
            let org_of = |id| Some(if id == 2 { "other" } else { "default" }.into());
            patterns::answer(&self.c, "default", Some(14), now, false, downs, org_of).unwrap()
                ["waits"]
                .take()
        }
    }

    /// Each kind with its calls, seconds and seconds alone.
    fn kinds(waits: &Value) -> Vec<String> {
        let of = |k: &Value| {
            format!(
                "{} {} {} {}",
                k["kind"].as_str().unwrap(),
                k["calls"],
                k["seconds"],
                k["alone_seconds"]
            )
        };
        waits["kinds"].as_array().unwrap().iter().map(of).collect()
    }

    #[test]
    fn a_line_counts_for_each_command_and_side_by_side_once() {
        let mut d = Db::new();
        d.task(1, "One");
        d.turn(1, "build", "done", (100, 300), None, 1);
        d.bash(1, (100, 150), "cargo test | tail");
        d.bash(1, (120, 160), "cargo test; cargo test -p x");
        d.bash(1, (160, 180), "cargo fmt && cargo test");
        d.bash(1, (190, 200), "cd app");
        d.bash(1, (200, 210), "$X");
        // A turn of which nothing is kept, and one with no tool.
        d.turn(1, "build", "done", (300, 400), None, 1);
        d.c.execute("DELETE FROM events WHERE ts = 300", [])
            .unwrap();
        d.turn(1, "build", "done", (500, 600), None, 1);
        // Its project went to another organization since.
        d.task(2, "Two");
        d.turn(2, "build", "done", (100, 200), None, 1);
        d.bash(2, (100, 105), "cargo fmt");
        let w = d.waits(700, &[]);
        let want = [
            "cargo test 3 80 60",
            "cargo fmt 2 25 5",
            "a command 1 10 10",
            "looking at files 1 10 10",
        ];
        assert_eq!(kinds(&w), want);
        assert_eq!(
            (&w["seconds"], &w["turns_not_known"]),
            (&json!(105), &json!(1))
        );
        assert_eq!(w["share_seconds"], json!(105.0 / 500.0));
        assert_eq!(w["kinds"][0]["share_seconds"], json!(80.0 / 105.0));
        let elsewhere = json!({"id": 2, "title": "", "project_id": null, "elsewhere": true});
        let one = json!({"id": 1, "title": "One", "project_id": 1});
        assert_eq!(w["kinds"][1]["examples"], json!([one, elsewhere]));
        assert_eq!(w["kinds"][1]["tasks"], 2);
    }

    #[test]
    fn a_call_ends_with_its_turn_and_stands_still_with_a_person() {
        let mut d = Db::new();
        // Open across a wait for a person from 120 to 150, and not back when Workroom stopped at 180.
        d.task(1, "Cut");
        let cut = d.turn(1, "build", "interrupted", (100, 500), None, 1);
        let ask = "INSERT INTO permissions (session_id, task_id, turn_id, request_id, tool, input, state, asked_ts, answered_ts) VALUES (1, 1, ?1, 'r', 't', '', 'allow', ?2, ?3)";
        d.c.execute(ask, params![cut, 120, 150]).unwrap();
        d.bash(1, (110, 0), "make");
        // It still runs, in two sessions at once: one call is open, and one asks a person now.
        d.task(3, "Runs");
        d.turn(3, "build", "running", (500, 0), None, 1);
        d.bash(3, (510, 0), "npm ci");
        d.c.execute("INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES (9, 3, 'maker', 'claude', 'idle', 1)", []).unwrap();
        let other = d.turn(3, "build", "running", (500, 0), None, 1);
        d.c.execute("UPDATE turns SET session_id = 9 WHERE id = ?1", [other])
            .unwrap();
        d.c.execute("UPDATE events SET session_id = 9 WHERE id = ?1", [d.ev])
            .unwrap();
        d.c.execute(ask, params![other, 530, 0]).unwrap();
        d.call((3, 9), (520, 0), "Read", json!({}), "");
        let downs = [Down {
            stop: 180,
            start: 500,
        }];
        let w = d.waits(600, &downs);
        assert_eq!(
            kinds(&w),
            ["npm ci 1 90 90", "make 1 40 40", "Read 1 10 10"]
        );
        assert_eq!(w["seconds"], 140);
    }

    #[test]
    fn a_tool_is_named_by_its_name_its_kind_or_its_command() {
        let mut d = Db::new();
        d.task(1, "One");
        d.turn(1, "build", "done", (100, 300), None, 1);
        let run = "mcp__workroom__run_check";
        let wait = "mcp__workroom__wait_for";
        let line = json!({"command": "cargo test"});
        let goes_on = "Run 16 is not over yet, after 3 s.";
        for (n, (tool, input, said)) in [
            (run, line.clone(), goes_on),
            (wait, json!({"run": 16}), goes_on),
            (wait, json!({"run": 16}), "It passed."),
            // Begun in another turn.
            (wait, json!({"run": 15}), "It passed."),
            (run, json!({"quick": true}), ""),
            ("other: MCP Tool run_check", json!({}), ""),
            ("read: File docs/x.md", json!({}), ""),
            ("other: File docs/x.md", json!({}), ""),
            ("", json!({}), ""),
            ("other: fetch", json!({}), ""),
            ("execute: make all", json!({"CommandLine": "make all"}), ""),
            ("execute: Runs docs/x.sh", json!({}), ""),
            (
                "execute: x",
                json!({"command": ["bash", "-lc", "cd a && make all"]}),
                "",
            ),
            // Of a tool server of the person's: a name is no title, however long it is.
            ("mcp__github__create_pull_request", json!({}), ""),
        ]
        .into_iter()
        .enumerate()
        {
            let from = 100 + 10 * n as i64;
            // The longer, the earlier here: the list has them in this order.
            d.call((1, 1), (from, from + 9 - n as i64 / 2), tool, input, said);
        }
        let mut got = kinds(&d.waits(700, &[]));
        // No more than eight are told.
        assert_eq!(got.len(), MOST_KINDS);
        d.c.execute("DELETE FROM events WHERE json_extract(data, '$.input.run') = 16 OR json_extract(data, '$.name') = 'fetch'", []).unwrap();
        got.extend(kinds(&d.waits(700, &[])));
        got.sort();
        got.dedup();
        let want = [
            "another tool 2 11 11",
            "cargo test 1 26 26",
            "cargo test 1 9 9",
            "check 2 14 14",
            "execute 1 4 4",
            "fetch 1 5 5",
            "make all 2 7 7",
            "mcp__github__create_pull_request 1 3 3",
            "read 1 6 6",
            "wait_for 1 8 8",
        ];
        assert_eq!(got, want);
    }

    /// How long the answer takes: `cargo test --release ... how_long -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement"]
    fn how_long_150_000_events_take() {
        let mut d = Db::new();
        d.c.execute_batch("BEGIN").unwrap();
        for task in 1..=300 {
            d.task(task, "T");
            for turn in 0..5 {
                let at = 1000 * turn + 100;
                d.turn(task, "build", "done", (at, at + 900), None, 1);
                for n in 0..50 {
                    let line = format!(
                        "cd app && cargo test -p part{n} 2>&1 | tail -5; git log {}",
                        "x".repeat(300)
                    );
                    d.bash(task, (at + n * 18, at + n * 18 + 15), &line);
                }
            }
        }
        d.c.execute_batch("COMMIT").unwrap();
        let begun = std::time::Instant::now();
        let w = d.waits(9000, &[]);
        println!("{} events: {:?}; {}", d.ev, begun.elapsed(), w["seconds"]);
    }
}
