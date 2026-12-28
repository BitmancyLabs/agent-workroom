//! How much of each line of a turn went to the tools its agent used ([`Engine::task_times`]). It only reads.
//!
//! The conversation keeps when a tool was called and when it came back (`tool`, `tool_result`), with the session and the
//! second, not the turn: [`by_turn`] finds that. [`tell`] adds what came of it to the lines that are laid already. As a
//! turn has no line while it waits for a person, that time is no tool's here.
//!
//! Area: Views.

use super::task_times::int;
use super::*;

/// How many characters of a tool's name, and of what it was asked, are told.
const MAX_ASKED: usize = 80;

/// The fields of a turn's line, all null for a turn of which the conversation keeps nothing.
const FIELDS: [&str; 5] = [
    "tools_seconds",
    "without_tools_seconds",
    "tools_used",
    "longest_tool",
    "tools_not_back",
];

/// A turn as the list has it: it ends where its last line does.
pub(super) struct Turn {
    pub id: i64,
    pub session: i64,
    pub from: i64,
    pub to: i64,
}

/// One use of a tool, no longer than its turn.
pub(super) struct Call {
    from: i64,
    to: i64,
    back: bool,
    tool: String,
    /// The run of a check it waits for (Workroom's `wait_for`).
    waits: Option<i64>,
    /// The run its answer named (Workroom's `run_check`).
    gave: Option<i64>,
    /// The whole event, read only for the one that is told.
    data: String,
}

/// The name of a tool of Workroom's own, as every agent program has it; Antigravity CLI says "MCP Tool run_check".
fn own(tool: &str) -> Option<&str> {
    tool.strip_prefix(rules::WORKROOM_TOOLS)
        .or_else(|| tool.strip_prefix("MCP Tool "))
}

/// On one line, cut short.
fn short(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = line.chars().take(MAX_ASKED).collect();
    let more = if cut.len() < line.len() { "…" } else { "" };
    cut + more
}

/// The seconds in which at least one of `spans` goes on.
fn covered(mut spans: Vec<(i64, i64)>) -> i64 {
    spans.sort_unstable();
    let (mut sum, mut until) = (0, i64::MIN);
    for (from, to) in spans {
        sum += (to - from.max(until)).max(0);
        until = until.max(to);
    }
    sum
}

/// The calls of each of `turns`, None for one with no event at all. `events`: the task's calls and answers in their
/// order; `seen`: the seconds in which its sessions have events, and the turn where the event names it.
fn by_turn(turns: &[Turn], events: &[Value], seen: &[Value]) -> Vec<Option<Vec<Call>>> {
    let mut begun: HashMap<i64, i64> = HashMap::new();
    // The first of each: a message sent while the turn runs is a prompt of it too.
    for e in seen.iter().filter(|e| !e["turn"].is_null()) {
        let first = begun.entry(int(e, "turn")).or_insert(i64::MAX);
        *first = int(e, "id").min(*first);
    }
    // Of two turns that share a second, the later one has what comes after its prompt.
    let turn_of = |e: &Value| {
        let (id, ts, session) = (int(e, "id"), int(e, "ts"), int(e, "session_id"));
        let on = |t: &Turn| t.session == session && (t.from..=t.to).contains(&ts);
        let after = |t: &Turn| begun.get(&t.id).is_some_and(|b| *b < id);
        let later = turns.iter().rposition(|t| on(t) && after(t));
        later.or_else(|| turns.iter().position(on))
    };
    let mut out: Vec<Option<Vec<Call>>> = turns
        .iter()
        .map(|t| begun.contains_key(&t.id).then(Vec::new))
        .collect();
    let unnamed = seen.iter().filter(|e| e["turn"].is_null());
    for i in unnamed.filter_map(turn_of) {
        out[i].get_or_insert_with(Vec::new);
    }
    let mut open: HashMap<(i64, &str), (usize, usize)> = HashMap::new();
    for e in events {
        let key = (int(e, "session_id"), e["call"].as_str().unwrap_or(""));
        let text = |key: &str| e[key].as_str().unwrap_or("").to_string();
        if e["kind"] == "tool" {
            let Some(i) = turn_of(e) else { continue };
            let calls = out[i].get_or_insert_with(Vec::new);
            open.insert(key, (i, calls.len()));
            let tool = text("tool");
            calls.push(Call {
                from: int(e, "ts"),
                to: turns[i].to,
                back: false,
                waits: e["run"].as_i64().filter(|_| own(&tool) == Some("wait_for")),
                gave: None,
                tool,
                data: text("data"),
            });
        } else if let Some((i, n)) = open.remove(&key) {
            let call = &mut out[i].get_or_insert_with(Vec::new)[n];
            call.back = true;
            call.to = int(e, "ts").clamp(call.from, call.to);
            if own(&call.tool) == Some("run_check") {
                // "Run 16 is not over yet, ..." (`check_fix::run_words`).
                let said = text("said");
                let number = said.strip_prefix("Run ").and_then(|s| s.split(' ').next());
                call.gave = number.and_then(|n| n.parse().ok());
            }
        }
    }
    out
}

/// The tool's name and what it was asked, for a person.
fn told(call: &Call, calls: &[Call]) -> (String, String) {
    let data: Value = serde_json::from_str(&call.data).unwrap_or_default();
    let input = &data["input"];
    let command = input["command"].as_str();
    let kind = data["kind"].as_str().and_then(|k| k.strip_prefix("acp:"));
    let (tool, asked) = match (own(&call.tool), kind) {
        (Some("wait_for"), _) => {
            let run = calls
                .iter()
                .rfind(|c| c.gave.is_some() && c.gave == call.waits);
            let asked = match (run, call.waits) {
                (Some(run), _) => told(run, &[]).1,
                (None, Some(n)) => format!("its own run {n}"),
                (None, None) => input.to_string(),
            };
            ("wait_for", asked)
        }
        (Some("run_check"), _) => {
            let quick = input["quick"] == true;
            let whole = ["a check of its work", "the project's quick check"][usize::from(quick)];
            ("run_check", command.unwrap_or(whole).to_string())
        }
        (Some(own), _) => (own, summarize(own, input)),
        // Over the Agent Client Protocol the name is a title, such as the command itself.
        (None, Some(kind)) if kind != "other" => (kind, command.unwrap_or(&call.tool).to_string()),
        _ => (&call.tool[..], summarize(&call.tool, input)),
    };
    (short(tool), short(&asked))
}

/// What the line of a turn from `from` to `to` says of the turn's `calls`: the seconds a tool ran, and the longest,
/// where one took a second. The waits for one run of a check are one there.
fn part(calls: &[Call], from: i64, to: i64, hidden: bool) -> (i64, Value) {
    let mut each: Vec<(&Call, Vec<(i64, i64)>)> = Vec::new();
    let mut runs: HashMap<i64, usize> = HashMap::new();
    for call in calls {
        let span = (call.from.max(from), call.to.min(to));
        if span.0 >= span.1 {
            continue;
        }
        let new = each.len();
        let at = call.waits.map_or(new, |n| *runs.entry(n).or_insert(new));
        if at == new {
            each.push((call, Vec::new()));
        }
        each[at].1.push(span);
    }
    let all = covered(each.iter().flat_map(|e| e.1.clone()).collect());
    let each = each.into_iter().map(|(call, spans)| (covered(spans), call));
    // The first of several that took as long.
    let longest = each.reduce(|a, b| if b.0 > a.0 { b } else { a });
    let longest = longest.map(|(seconds, call)| {
        let (tool, asked) = (!hidden).then(|| told(call, calls)).unzip();
        json!({"seconds": seconds, "tool": tool, "asked": asked})
    });
    (all, json!(longest))
}

/// Say in each turn's lines, and in the sums, what its tools took. `hidden`: no tool's name, nor what it was asked.
pub(super) fn tell(
    lines: &mut [Value],
    sums: &mut Value,
    turns: &[Turn],
    calls: &[Option<Vec<Call>>],
    hidden: bool,
) {
    let (mut all, mut unknown) = (None, 0);
    for (turn, calls) in turns.iter().zip(calls) {
        let mut mine: Vec<&mut Value> = lines
            .iter_mut()
            .filter(|l| l["what"] == "turn" && l["turn"] == turn.id)
            .collect();
        let Some(calls) = calls else {
            unknown += usize::from(!mine.is_empty());
            for line in mine {
                FIELDS.iter().for_each(|key| line[*key] = Value::Null);
            }
            continue;
        };
        let spans = mine.iter().map(|l| (int(l, "from"), int(l, "to")));
        let spans: Vec<(i64, i64)> = spans.collect();
        // One that asked a person as it began stands at the end of the line before that wait.
        let began_in = |c: &Call| {
            let within = spans.iter().position(|s| s.0 <= c.from && c.from < s.1);
            within.or_else(|| spans.iter().rposition(|s| s.0 <= c.from))
        };
        for (n, line) in mine.iter_mut().enumerate() {
            let (seconds, longest) = part(calls, spans[n].0, spans[n].1, hidden);
            let used = calls.iter().filter(|c| began_in(c).unwrap_or(0) == n);
            let not_back = calls.iter().filter(|c| !c.back).count();
            all = Some(all.unwrap_or(0) + seconds);
            line["tools_seconds"] = json!(seconds);
            line["without_tools_seconds"] = json!(spans[n].1 - spans[n].0 - seconds);
            line["tools_used"] = json!(used.count());
            line["longest_tool"] = longest;
            line["tools_not_back"] = json!((n + 1 == spans.len()).then_some(not_back));
        }
    }
    sums["tools_seconds"] = json!(all);
    sums["turns_tools_not_known"] = json!(unknown);
}

impl Engine {
    /// The calls of a task's `turns` ([`by_turn`]), in two reads for all of them.
    pub(super) fn calls_of(&self, task_id: i64, turns: &[Turn]) -> R<Vec<Option<Vec<Call>>>> {
        let (mut events, seen) = self.db(|c| {
            let rows = |sql: &str| db::rows(c, sql, params![task_id]);
            let events = rows(
                    "SELECT id, ts, session_id, kind, json_extract(data, '$.id') AS \"call\", json_extract(data, '$.name') AS tool, \
                       json_extract(data, '$.input.run') AS run, CASE kind WHEN 'tool' THEN data END AS data, \
                       CASE kind WHEN 'tool_result' THEN substr(json_extract(data, '$.text'), 1, 40) END AS said \
                     FROM events INDEXED BY events_kind_task WHERE kind IN ('tool', 'tool_result') AND task_id = ?1",
                )?;
            let seen = rows(
                    "SELECT MIN(id) AS id, ts, session_id, CASE kind WHEN 'prompt' THEN json_extract(data, '$.turn') END AS turn \
                     FROM events WHERE task_id = ?1 GROUP BY ts, session_id, 4",
                )?;
            Ok((events, seen))
        })?;
        events.sort_by_key(|e| int(e, "id"));
        Ok(by_turn(turns, &events, &seen))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WAIT: &str = "mcp__workroom__wait_for";

    fn call(id: i64, ts: i64, tool: &str, input: Value) -> Value {
        let data = json!({"name": tool, "input": input}).to_string();
        json!({"id": id, "ts": ts, "session_id": 1, "kind": "tool", "call": format!("c{id}"), "tool": tool, "run": input["run"], "data": data})
    }

    /// The answer to the call whose event is `of`.
    fn back(of: i64, ts: i64, said: &str) -> Value {
        json!({"id": 1000 + ts, "ts": ts, "session_id": 1, "kind": "tool_result", "call": format!("c{of}"), "said": said})
    }

    fn bash(id: i64, ts: i64) -> Value {
        call(id, ts, "Bash", json!({"command": format!("run {id}")}))
    }

    /// The lines of turn 7, one for each of `spans`, and the sums.
    fn lines(spans: &[(i64, i64)], events: &[Value]) -> (Vec<Value>, Value) {
        let of = |s: &(i64, i64)| json!({"what": "turn", "turn": 7, "from": s.0, "to": s.1});
        let mut lines: Vec<Value> = spans.iter().map(of).collect();
        let (from, to) = (spans[0].0, spans[spans.len() - 1].1);
        let turns = [turn(7, from, to)];
        let seen = [json!({"id": 0, "ts": from, "session_id": 1, "turn": 7})];
        let mut sums = json!({});
        let calls = by_turn(&turns, events, &seen);
        tell(&mut lines, &mut sums, &turns, &calls, false);
        for l in &lines {
            let both = int(l, "tools_seconds") + int(l, "without_tools_seconds");
            assert_eq!(both, int(l, "to") - int(l, "from"), "{l}");
        }
        (lines, sums)
    }

    fn turn(id: i64, from: i64, to: i64) -> Turn {
        let session = 1;
        Turn {
            id,
            session,
            from,
            to,
        }
    }

    /// The seconds with a tool and without, how many were used, and how many did not come back.
    fn four(l: &Value) -> Value {
        json!([l[FIELDS[0]], l[FIELDS[1]], l[FIELDS[2]], l[FIELDS[4]]])
    }

    fn one(to: i64, events: &[Value]) -> Value {
        lines(&[(100, to)], events).0.remove(0)
    }

    #[test]
    fn tools_side_by_side_count_once_and_the_two_parts_add_up_to_the_line() {
        // Two at once; one inside another; one that begins in it and ends after it: 110-130, 140-170.
        let began = [(1, 110), (2, 110), (3, 140), (4, 145), (5, 155)].map(|(n, ts)| bash(n, ts));
        let ended =
            [(1, 120), (2, 130), (4, 150), (3, 160), (5, 170)].map(|(n, ts)| back(n, ts, ""));
        let events = [began, ended].concat();
        let l = one(200, &events);
        assert_eq!(four(&l), json!([50, 50, 5, 0]));
        // The first of two that took as long.
        assert_eq!(
            l["longest_tool"],
            json!({"seconds": 20, "tool": "Bash", "asked": "run 2"})
        );
    }

    #[test]
    fn one_that_never_came_back_counts_until_its_turns_end() {
        let l = one(200, &[bash(1, 110), back(1, 120, ""), bash(2, 150)]);
        assert_eq!(four(&l), json!([60, 40, 2, 1]));
        assert_eq!(l["longest_tool"]["asked"], "run 2");
        // An answer that came after the end counts no further either.
        let l = one(200, &[bash(1, 150), back(1, 260, "")]);
        assert_eq!(four(&l), json!([50, 50, 1, 0]));
    }

    #[test]
    fn one_open_across_the_wait_for_a_person_has_time_in_both_lines_and_is_one() {
        let ended = [back(2, 160, ""), back(1, 175, "")];
        let events = [[bash(1, 110), bash(2, 130)], ended].concat();
        // The turn asked a person from 130 to 160: call 2 is the one that asked.
        let (l, sums) = lines(&[(100, 130), (160, 200)], &events);
        assert_eq!(four(&l[0]), json!([20, 10, 2, null]));
        assert_eq!(four(&l[1]), json!([15, 25, 0, 0]));
        assert_eq!(sums["tools_seconds"], 35);
    }

    #[test]
    fn the_waits_for_one_run_are_one_told_by_its_command() {
        let check = json!({"command": "cargo test\n  --locked"});
        let mut events = vec![
            call(1, 100, "mcp__workroom__run_check", check),
            back(1, 104, "Run 16 is not over yet, after 4 s. It goes on"),
            call(2, 104, WAIT, json!({"run": 16})),
            back(2, 134, "Run 16 is not over yet, after 34 s. It goes"),
            bash(3, 134),
            back(3, 174, ""),
            call(4, 174, WAIT, json!({"run": 16})),
            back(4, 194, "It passed."),
        ];
        let l = one(200, &events);
        let told = json!({"seconds": 50, "tool": "wait_for", "asked": "cargo test --locked"});
        assert_eq!((&l["longest_tool"], &l["tools_used"]), (&told, &json!(4)));
        // Asked for in another turn, the command is not looked for.
        events.drain(..2);
        assert_eq!(one(200, &events)["longest_tool"]["asked"], "its own run 16");
        // Every answer that names a run begins as `by_turn` reads it.
        let source = include_str!("check_fix.rs");
        for begins in ["Run {n} is not over yet", "Run {n} waits "] {
            assert!(source.contains(begins), "{begins}");
        }
    }

    #[test]
    fn a_tool_of_another_agent_program_is_told_by_its_kind_and_cut_short() {
        let title = "x ".repeat(100);
        let mut e = call(1, 100, &title, json!({"title": title, "command": title}));
        let data = json!({"kind": "acp:execute", "input": {"command": title}});
        e["data"] = json!(data.to_string());
        let l = one(200, &[e]);
        let asked = l["longest_tool"]["asked"].as_str().unwrap();
        assert_eq!(l["longest_tool"]["tool"], "execute");
        assert!(asked.ends_with('…') && asked.chars().count() == MAX_ASKED + 1);
    }

    #[test]
    fn a_turn_with_no_event_is_not_known_and_one_with_no_tool_used_none() {
        let (l, sums) = lines(&[(100, 200)], &[]);
        assert_eq!(four(&l[0]), json!([0, 100, 0, 0]));
        assert!(l[0]["longest_tool"].is_null());
        assert_eq!(sums["tools_seconds"], 0);
        // Turn 8 begins in the second in which 7 ends, and has what comes after its first prompt; 9 has no event.
        let turns = [turn(7, 100, 200), turn(8, 200, 300), turn(9, 400, 500)];
        let seen = [(1, 100, 7), (3, 200, 8), (9, 250, 8)]
            .map(|(id, ts, turn)| json!({"id": id, "ts": ts, "session_id": 1, "turn": turn}));
        let calls = by_turn(&turns, &[bash(2, 200), bash(4, 200)], &seen);
        let used = calls.iter().map(|c| c.as_ref().map(Vec::len));
        assert_eq!(used.collect::<Vec<_>>(), [Some(1), Some(1), None]);
        let mut lines = [json!({"what": "turn", "turn": 9, "from": 400, "to": 500})];
        let mut sums = json!({});
        tell(&mut lines, &mut sums, &turns, &calls, false);
        assert!(FIELDS.iter().all(|key| lines[0][*key].is_null()));
        let not_known = json!({"tools_seconds": null, "turns_tools_not_known": 1});
        assert_eq!(sums, not_known);
    }
}
