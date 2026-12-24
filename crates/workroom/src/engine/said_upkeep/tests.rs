use std::collections::HashSet;

use serde_json::json;

use crate::engine::find_said::{words_of, Look, Words};
use crate::said_index::READ;

use super::*;

fn task(e: &Engine, title: &str) -> i64 {
    e.db(|c| {
        db::insert(
            c,
            "INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (1, ?1, 'p', 'idle', 1)",
            [title],
        )
    })
    .unwrap()
}

/// An event that is written without the index, as an older Workroom writes it.
fn by_older(e: &Engine, task: i64, kind: &str, data: Value) -> i64 {
    e.db(|c| {
        db::insert(
            c,
            "INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (7, ?1, 0, ?2, ?3)",
            params![task, kind, data.to_string()],
        )
    })
    .unwrap()
}

/// The person's search, and an agent's over the same tasks with no limit that hides anything: what each gives, whole.
fn ask(e: &Arc<Engine>, tasks: &HashSet<i64>, query: &str) -> (Value, Vec<(i64, String)>) {
    let mine = match query.trim().chars().count() {
        0 | 1 => Value::Null,
        _ => e.find(None, query, "", 0).unwrap(),
    };
    let look = Look {
        words: &Words::new(query),
        kinds: &["prompt", "say", "result", "note", "workflow"],
        tasks,
        of_task: usize::MAX,
        most: usize::MAX,
        ended: &|| false,
    };
    let agents = e
        .searching(|| e.find_said(&look, |kind, data| Some(words_of(kind, data))))
        .unwrap()
        .unwrap();
    let places = agents
        .into_iter()
        .map(|s| (s.entry, s.text[s.at].to_string()))
        .collect();
    (mine, places)
}

/// Numbers that look random and are the same in every run.
struct Dice(u64);

impl Dice {
    fn next(&mut self, below: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % below
    }
}

const PIECES: &[&str] = &[
    "Landing",
    "page",
    "GRÖSSE",
    "größe",
    "Straße",
    "STRASSE",
    "ẞ",
    "İstanbul",
    "istanbul",
    "ıI",
    "ΟΔΟΣ",
    "οδός",
    "Σ",
    "中文字符",
    "中文",
    "漢字かな",
    "\"quoted\"",
    "it's",
    "C:\\new",
    "a\\\"b",
    "100%",
    "my_file",
    "\n",
    "\t",
    "x",
    "of",
    "École",
    "e\u{301}cole",
    "👩‍👩‍👧",
    "ﬁn",
    "K\u{212a}",
    "Ⱥb",
    "\u{0}",
    "AND",
    "OR",
    "NOT",
    "*",
    "(",
    ")",
    "^",
    ":",
    "\u{fffe}",
    "-",
    "naïve",
];

fn made_up(dice: &mut Dice) -> String {
    let mut text = String::new();
    for _ in 0..1 + dice.next(14) {
        text.push_str(PIECES[dice.next(PIECES.len())]);
        if dice.next(3) > 0 {
            text.push(' ');
        }
    }
    text
}

#[test]
fn the_same_places_are_found_with_the_index_and_without_it() {
    let dir = testdir::TestDir::new("wr", "said-both");
    let e = crate::engine::tests::engine_in(&dir, "");
    let tasks: Vec<i64> = (0..40).map(|n| task(&e, &format!("T{n}"))).collect();
    let mut dice = Dice(7);
    let token = format!("sk-ant-api03-{}", "Zz9_Yy8-Xx".repeat(4));
    let mut texts = Vec::new();
    let mut fill = |from: usize, to: usize, older: bool| {
        for n in from..to {
            let mut text = made_up(&mut dice);
            if n % 40 == 0 {
                text = format!("{text}{token} {}", made_up(&mut dice));
            }
            let (kind, data) = match dice.next(9) {
                0 => (
                    "prompt",
                    json!({"text": text, "by": "person", "role": "author"}),
                ),
                1 => ("prompt", json!({"text": text, "by": "workflow:o/w"})),
                2 => (
                    "note",
                    json!({"text": format!("You wrote: {text}"), "comment": true, "by": "person"}),
                ),
                3 => ("note", json!({"text": "Moved", "moved": {"message": text}})),
                4 => (
                    "ask",
                    json!({"question": "x", "input": {"questions": [{"question": text}]}}),
                ),
                5 => (
                    "answer",
                    json!({"decision": "allow", "answers": {"a": text, "b": "of"}}),
                ),
                6 => ("tool_result", json!({"text": text})),
                _ => ("say", json!({"text": text})),
            };
            let at = tasks[dice.next(tasks.len())];
            if older {
                by_older(&e, at, kind, data);
            } else {
                e.emit(at, 0, kind, data);
            }
            texts.push(text);
        }
    };
    // Some from before the index, some written with it, some by an older Workroom after.
    fill(0, 500, true);
    e.tend_said_index().unwrap();
    fill(500, 1000, false);
    fill(1000, 1040, true);

    let mut asked: Vec<String> = PIECES.iter().map(|p| p.to_string()).collect();
    for q in [
        "Zz9_Yy8",
        "sk-ant-api03",
        "removed]",
        "nowhere at all",
        "ne",
        "ß",
        "İ",
        "\"",
        "strasse",
        "i\u{307}st",
        "ςοδ",
    ] {
        asked.push(q.into());
    }
    // Any part of any text, as it stands and in the other case.
    for n in 0..500 {
        let text: Vec<char> = texts[dice.next(texts.len())].chars().collect();
        let from = dice.next(text.len());
        let part: String = text[from..].iter().take(1 + dice.next(9)).collect();
        asked.push(if n % 2 == 0 {
            part
        } else {
            part.to_uppercase()
        });
    }
    let all: HashSet<i64> = tasks.iter().copied().collect();
    let some: HashSet<i64> = tasks.iter().copied().step_by(3).collect();
    let (mut found, mut with, mut without) = (0, 0, 0);
    for query in &asked {
        for seen in [&all, &some] {
            READ.set(0);
            let by_index = ask(&e, seen, query);
            with += READ.replace(0);
            e.said_index.set_aside(true);
            let by_reading = ask(&e, seen, query);
            e.said_index.set_aside(false);
            without += READ.get();
            assert_eq!(by_index, by_reading, "{query:?}");
            found += by_reading.1.len();
        }
    }
    assert!(found > 5000, "only {found} places: this shows little");
    assert!(with * 2 < without, "read {with} with it, {without} without");
}

#[test]
fn a_search_while_the_old_texts_are_added_finds_all_and_what_is_said_meanwhile() {
    let dir = testdir::TestDir::new("wr", "said-meanwhile");
    let e = crate::engine::tests::engine_in(&dir, "");
    let t = task(&e, "Long");
    let first = by_older(&e, t, "say", json!({"text": "the only needle"}));
    for n in 0..400 {
        by_older(&e, t, "say", json!({ "text": format!("text {n}") }));
    }
    let entries = |query: &str| -> Vec<i64> {
        let got = e.find(None, query, "", 0).unwrap();
        let hits = got["hits"].as_array().unwrap().iter();
        hits.map(|h| h["entry"].as_i64().unwrap()).collect()
    };
    let steps = Cell::new(0);
    let conn = Connection::open(crate::paths::db_file(&e.home)).unwrap();
    let mut said = vec![first];
    let said_now = std::cell::RefCell::new(&mut said);
    let done = tend(&e.said_index, &conn, &said_words, &|| {
        // Between any two steps: a new text is written without waiting, and every one is found.
        let mut said = said_now.borrow_mut();
        if steps.get() < 2 {
            said.push(e.emit(t, 0, "say", json!({"text": "one more needle"})));
        }
        steps.set(steps.get() + 1);
        assert_eq!(entries("needle").len(), said.len(), "step {}", steps.get());
        true
    });
    assert_eq!(done, Ok(Tended::Whole { added: 401 }));
    assert!(steps.get() > 5);
    said.reverse();
    READ.set(0);
    assert_eq!(entries("needle"), said);
    assert_eq!(READ.get(), 3, "only what holds the word is read");
    assert_eq!(entries("needles"), Vec::<i64>::new());
}

#[test]
fn an_event_is_written_and_found_with_a_damaged_index_which_is_then_built_again() {
    let dir = testdir::TestDir::new("wr", "said-broken");
    let e = crate::engine::tests::engine_in(&dir, "");
    let t = task(&e, "Broken");
    for n in 0..200 {
        by_older(&e, t, "say", json!({ "text": format!("text {n}") }));
    }
    e.tend_said_index().unwrap();
    e.db(|c| db::exec(c, "DELETE FROM said_words_data", []))
        .unwrap();
    let id = e.emit(t, 0, "say", json!({"text": "a needle"}));
    assert!(id > 0);
    let hit = || e.find(None, "needle", "", 0).unwrap()["hits"][0]["entry"].clone();
    assert_eq!(hit(), json!(id));
    e.tend_said_index().unwrap();
    READ.set(0);
    assert_eq!((hit(), READ.get()), (json!(id), 1));
}

/// What the index costs and gives on a big database. It measures and says, and passes whatever it finds:
/// `cargo test --release -p workroom what_the_index -- --ignored --nocapture`. `TMPDIR` must be on a disk, or there is
/// nothing to forget for the searches with nothing in memory.
#[test]
#[ignore = "it measures, and takes a while to fill its database"]
fn what_the_index_of_what_was_said_costs_and_gives() {
    let dir = testdir::TestDir::new("wr", "said-long");
    let e = crate::engine::tests::engine_in(&dir, "");
    let mut dice = Dice(3);
    // Sentences of this repository's own documents, in an order of their own for each text.
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs");
    let mut prose = String::new();
    for f in std::fs::read_dir(docs).unwrap().flatten() {
        prose.push_str(&std::fs::read_to_string(f.path()).unwrap_or_default());
    }
    let prose = prose.split_whitespace().collect::<Vec<_>>().join(" ");
    let sentences: Vec<&str> = prose.split_inclusive(". ").collect();
    let mut text = |bytes: usize| {
        let mut out = String::new();
        while out.len() < bytes {
            out.push_str(sentences[dice.next(sentences.len())]);
        }
        let mut end = bytes;
        while !out.is_char_boundary(end) {
            end -= 1;
        }
        out.truncate(end);
        out
    };
    let output = "a line that a program printed while it ran\n".repeat(220);
    // 30,000 texts of 100 to 5,000 bytes in 200 tasks, and 70,000 results of tools between them.
    let mut n = 0;
    for t in 0..200 {
        let t = task(&e, &format!("Task {t}"));
        e.db(|c| {
            let tx = db::write_tx(c)?;
            for i in 0..500 {
                let (kind, data) = match i % 10 {
                    0 | 3 | 6 => {
                        n += 1;
                        let mut said = text([100, 300, 900, 2400, 5000][n % 5]);
                        if n == 77 {
                            said.push_str("a quokka");
                        }
                        ("say", json!({ "text": said }))
                    }
                    _ => ("tool_result", json!({ "text": output })),
                };
                db::exec(&tx, "INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (7, ?1, 0, ?2, ?3)", params![t, kind, data.to_string()])?;
            }
            tx.commit().map_err(|e| e.to_string())
        })
        .unwrap();
    }
    let settle = |e: &Engine| {
        e.db(|c| {
            c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
                .map_err(|e| e.to_string())
        })
        .unwrap();
        std::fs::metadata(crate::paths::db_file(&e.home))
            .unwrap()
            .len()
    };
    let bytes = settle(&e);
    println!("{n} texts, the database {} MB", bytes / 1_000_000);
    // The same database without an index, beside it.
    let beside = testdir::TestDir::new("wr", "said-long-without");
    std::fs::create_dir_all(beside.join("home")).unwrap();
    let file = |e: &Engine| crate::paths::db_file(&e.home);
    std::fs::copy(file(&e), crate::paths::db_file(&beside.join("home"))).unwrap();
    let plain = crate::engine::tests::engine_in(&beside, "");

    let forget = |e: &Engine| {
        let forget = "import os, sys\nfd = os.open(sys.argv[1], os.O_RDWR)\nos.fsync(fd)\n\
                      os.posix_fadvise(fd, 0, 0, os.POSIX_FADV_DONTNEED)";
        let done = std::process::Command::new("python3")
            .args(["-c", forget])
            .arg(file(e))
            .status();
        assert!(done.unwrap().success());
    };
    let in_memory = |e: &Engine| {
        let out = std::process::Command::new("fincore")
            .args(["--noheadings", "--bytes", "--output", "RES"])
            .arg(file(e))
            .output();
        out.map_or(0, |o| {
            String::from_utf8_lossy(&o.stdout)
                .trim()
                .parse::<u64>()
                .unwrap_or(0)
        })
    };
    fn ms(since: Instant) -> f64 {
        since.elapsed().as_secs_f64() * 1e3
    }

    // Filled as it is after an update, with its rests, while somebody writes an event every few milliseconds.
    forget(&e);
    let filled = Arc::new(AtomicBool::new(false));
    let writer = {
        let (e, filled, t) = (Arc::clone(&e), Arc::clone(&filled), task(&e, "Meanwhile"));
        std::thread::spawn(move || {
            let mut waited = Vec::new();
            while !filled.load(Ordering::Relaxed) {
                let began = Instant::now();
                e.emit(
                    t,
                    0,
                    "say",
                    json!({"text": "said while the index is filled"}),
                );
                waited.push(ms(began));
                std::thread::sleep(Duration::from_millis(5));
            }
            waited
        })
    };
    let began = Instant::now();
    e.tend_said_index().unwrap();
    let took = ms(began) / 1e3;
    filled.store(true, Ordering::Relaxed);
    let mut waited = writer.join().unwrap();
    waited.sort_by(f64::total_cmp);
    let part = |of: usize| waited[(waited.len() - 1) * of / 1000];
    println!(
        "filled in {took:.1} s, its rests among them, in {} steps; {} events were written meanwhile: middle {:.1} ms, 99 of 100 {:.1} ms, 999 of 1000 {:.1} ms, longest {:.1} ms",
        crate::said_index::STEPS.replace(0),
        waited.len(),
        part(500),
        part(990),
        part(999),
        part(1000),
    );
    let conn = Connection::open(file(&e)).unwrap();
    let index: i64 = conn
        .query_row("SELECT sum(length(block)) FROM said_words_data", [], |r| {
            r.get(0)
        })
        .unwrap();
    println!(
        "the index: {:.1} MB in it, the database grew by {:.1} MB",
        index as f64 / 1e6,
        (settle(&e) - bytes) as f64 / 1e6
    );
    let began = Instant::now();
    assert_eq!(look_through(&conn).unwrap(), None);
    println!("read through in {:.0} ms", ms(began));

    // One word, a phrase, words that never stand together, a word of one text, one of none, two letters.
    for query in [
        "budget",
        "a copy of the",
        "budget sandbox",
        "quokka",
        "wolpertinger",
        "qx",
    ] {
        for (how, e) in [("without", &plain), ("with", &e)] {
            let mut times = Vec::new();
            for _ in 0..5 {
                READ.set(0);
                let began = Instant::now();
                e.find(None, query, "", 0).unwrap();
                times.push(ms(began));
            }
            let read = READ.get();
            times.sort_by(f64::total_cmp);
            forget(e);
            let held = in_memory(e);
            let began = Instant::now();
            let hits = e.find(None, query, "", 0).unwrap()["hits"]
                .as_array()
                .unwrap()
                .len();
            println!(
                "{query:?} {how}: {hits} hits, {read} texts read, {:.1} ms; nothing in memory: {:.0} ms, {:.1} MB from the disk",
                times[2],
                ms(began),
                in_memory(e).saturating_sub(held) as f64 / 1e6,
            );
        }
    }

    // Written in turns, so that both meet the same disk; then with no wait for the disk, for the work alone.
    let to = [task(&plain, "Without"), task(&e, "With")];
    for (disk, how) in [("FULL", "as it is"), ("OFF", "not waiting for the disk")] {
        for e in [&plain, &e] {
            e.db(|c| {
                c.execute_batch(&format!("PRAGMA synchronous = {disk}"))
                    .map_err(|e| e.to_string())
            })
            .unwrap();
        }
        for size in [300, 2400] {
            let mut times = [Vec::new(), Vec::new()];
            for _ in 0..3000 {
                let data = json!({ "text": text(size) });
                for (k, e) in [&plain, &e].into_iter().enumerate() {
                    let data = data.clone();
                    let began = Instant::now();
                    e.emit(to[k], 0, "say", data);
                    times[k].push(ms(began));
                    // As the upkeep does beside it.
                    if waits(&e.said_index, &conn).unwrap() && k == 1 {
                        tend(&e.said_index, &conn, &said_words, &|| true).unwrap();
                    }
                }
            }
            for (times, which) in times.iter_mut().zip(["without", "with"]) {
                times.sort_by(f64::total_cmp);
                println!(
                    "writing an event of {size} bytes, {how}, {which}: middle {:.2} ms, 99 of 100 {:.2} ms, longest {:.1} ms",
                    times[1500], times[2970], times[2999]
                );
            }
        }
    }
}
