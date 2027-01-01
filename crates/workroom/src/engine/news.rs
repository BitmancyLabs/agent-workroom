//! What's new: the changes a person notices, written for them (`src/news/`, one file per entry; its README says what
//! is in one), and where things they knew moved to. After an update, the first start tells what is new since the last
//! one with one notice behind the bell (`notices.rs`); the page lists every entry in its What's new window. A new
//! install tells nothing: what is there is all new to the person, and the first-run steps show it.
//!
//! Entries in a version's folder belong to that version. What was told goes by an entry's id, its file's name, so a
//! file that moves into a version's folder is not told again.

use super::*;

/// How `build.rs` finds the files, for the tests to run on made-up folders.
#[cfg(test)]
#[path = "../news_files.rs"]
mod news_files;

/// Each entry of `src/news/`: the version's folder it is in (empty when in none yet), its file's name without
/// `.json`, and its text (gathered by `build.rs`).
const FILES: &[(&str, &str, &str)] = include!(concat!(env!("OUT_DIR"), "/news.rs"));

/// Each version's folder of `src/news/`: its name, and the text of its `release.json`.
const RELEASES: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/news_releases.rs"));

/// The entries, newest first. A file that does not read is a fault of the build, which the unit test below catches.
fn entries() -> Vec<Value> {
    newest_first(FILES)
}

/// The entries of these files, each with its file's name as its id, by the date and time (UTC) each one says. Entries
/// of the same minute go by id, so the order never depends on how the files were listed or merged. Each says its
/// version, and `highlight` as true or false.
fn newest_first(files: &[(&str, &str, &str)]) -> Vec<Value> {
    let mut all: Vec<Value> = files
        .iter()
        .filter_map(|(version, id, text)| {
            let mut e: Value = serde_json::from_str(text).ok()?;
            let kind = e["kind"].as_str().unwrap_or("").to_string();
            let highlight = e["highlight"] == json!(true);
            let fields = e.as_object_mut()?;
            fields.insert("id".into(), json!(id));
            fields.insert("version".into(), json!(version));
            fields.insert("kind".into(), json!(kind));
            fields.insert("highlight".into(), json!(highlight));
            Some(e)
        })
        .collect();
    let key = |e: &Value| ["date", "time", "id"].map(|k| e[k].as_str().unwrap_or("").to_string());
    all.sort_by_cached_key(|e| std::cmp::Reverse(key(e)));
    all
}

/// A version's three numbers, which are compared as numbers: 0.0.10 is newer than 0.0.9. None for anything not
/// written as MAJOR.MINOR.PATCH (`0.0.01` too: one version has one name).
fn numbers(version: &str) -> Option<[u64; 3]> {
    let parts: Option<Vec<u64>> = version.split('.').map(|p| p.parse().ok()).collect();
    let numbers: [u64; 3] = parts?.try_into().ok()?;
    (numbers.map(|n| n.to_string()).join(".") == version).then_some(numbers)
}

/// The versions, newest first by number, each with the date and time its `release.json` says.
fn versions(releases: &[(&str, &str)]) -> Vec<Value> {
    let mut all: Vec<&(&str, &str)> = releases.iter().collect();
    all.sort_by_key(|(version, _)| std::cmp::Reverse(numbers(version)));
    all.iter()
        .filter_map(|(version, text)| {
            let r: Value = serde_json::from_str(text).ok()?;
            Some(json!({"version": version, "date": r["date"], "time": r["time"]}))
        })
        .collect()
}

/// The key of the notice that tells of these entries. It names each: told once, and a later set (even one that starts
/// the same) is new.
fn notice_key(entries: &[&Value]) -> String {
    let ids: Vec<&str> = entries.iter().filter_map(|e| e["id"].as_str()).collect();
    format!("news-{}", ids.join(","))
}

/// The ids of the entries a notice with this key tells of.
fn told_by(key: &str) -> impl Iterator<Item = &str> {
    key.strip_prefix("news-").unwrap_or("").split(',')
}

/// The entries whose id is not among those told, wherever their files lie.
fn untold<'a>(all: &'a [Value], told: &[String]) -> Vec<&'a Value> {
    all.iter()
        .filter(|e| !told.iter().any(|t| Some(t.as_str()) == e["id"].as_str()))
        .collect()
}

impl Engine {
    /// GET /api/news: every entry, newest first, each with whether the person has not seen it yet (`unseen`: a What's
    /// new notification tells of it that they neither read nor cleared); and the versions, newest first.
    pub fn news_view(&self) -> R<Value> {
        let unread = self.db(|c| {
            db::rows(
                c,
                "SELECT key FROM notices WHERE kind = 'news' AND read_ts = 0 AND cleared_ts = 0",
                [],
            )
        })?;
        let unseen: HashSet<&str> = unread
            .iter()
            .filter_map(|n| n["key"].as_str())
            .flat_map(told_by)
            .collect();
        let mut entries = entries();
        for e in &mut entries {
            e["unseen"] = json!(e["id"].as_str().is_some_and(|id| unseen.contains(id)));
        }
        Ok(json!({"entries": entries, "versions": versions(RELEASES)}))
    }

    /// Whether anything shows this install was used before this start: a project, an item, a team chat, a setting
    /// in the settings file, an account, or an organization besides the built-in one. An install from before the
    /// news list has told nothing either, and may have made no item yet.
    fn news_install_used(&self) -> bool {
        let rows = |table: &str| {
            self.db(|c| db::one(c, &format!("SELECT COUNT(*) AS n FROM {table}"), []))
                .ok()
                .flatten()
                .and_then(|r| r["n"].as_i64())
                .unwrap_or(0)
        };
        let agents = self.agents();
        ["tasks", "projects", "rooms"].iter().any(|t| rows(t) > 0)
            || self.cfg.settings_at_start.iter().any(|r| r.by == "file")
            || !agents.accounts.is_empty()
            || !agents.projects.is_empty()
            || orgs::root().is_ok_and(|root| crate::orgs::list(&root).len() > 1)
    }

    /// At start: the entries not told yet are told with one notice, then marked told. On a new install (nothing
    /// told, and nothing made or set: `news_install_used`) they are only marked.
    pub(super) fn news_sync(&self) {
        let all = entries();
        let told: Vec<String> = self
            .db(|c| db::rows(c, "SELECT id FROM news_told", []))
            .unwrap_or_default()
            .iter()
            .filter_map(|r| r["id"].as_str().map(str::to_string))
            .collect();
        let fresh = told.is_empty() && !self.news_install_used();
        let untold = untold(&all, &told);
        if untold.is_empty() {
            return;
        }
        if !fresh {
            let (title, body) = if untold.len() == 1 {
                (
                    format!("What's new: {}", untold[0]["title"].as_str().unwrap_or("")),
                    untold[0]["body"].as_str().unwrap_or("").to_string(),
                )
            } else {
                (
                    format!("What's new: {} changes since you last looked", untold.len()),
                    untold
                        .iter()
                        .filter_map(|e| e["title"].as_str())
                        .collect::<Vec<_>>()
                        .join(" · "),
                )
            };
            self.notice(notices::Notice {
                key: notice_key(&untold),
                kind: "news",
                task_id: 0,
                room_id: 0,
                title,
                body,
            });
        }
        self.save_may_lose("which news were told (looked at again)", |c| {
            for e in &untold {
                db::exec(
                    c,
                    "INSERT OR IGNORE INTO news_told (id, ts) VALUES (?1, ?2)",
                    params![e["id"].as_str().unwrap_or(""), now()],
                )?;
            }
            Ok(())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::news_files::gather;
    use super::*;
    use testdir::TestDir;

    /// The most entries of one day that say `"highlight": true`.
    const MAX_HIGHLIGHTS: usize = 3;

    /// Whether these are a real day and time, written in full: they are compared and shown as text.
    fn real_time(date: &Value, time: &Value) -> bool {
        let at = format!(
            "{}T{}:00",
            date.as_str().unwrap_or(""),
            time.as_str().unwrap_or("")
        );
        at.parse::<jiff::civil::DateTime>()
            .is_ok_and(|d| d.to_string() == at)
    }

    /// What is wrong with the kinds and highlights of these entries, each in words that say what to write.
    fn entry_faults(files: &[(&str, &str, &str)]) -> Vec<String> {
        let mut faults = Vec::new();
        let mut highlights: BTreeMap<String, Vec<&str>> = BTreeMap::new();
        for (version, id, text) in files {
            let file = Path::new("src/news").join(version).join(id);
            let file = format!("{}.json", file.display());
            let Ok(e) = serde_json::from_str::<Value>(text) else {
                faults.push(format!("{file} does not read as JSON"));
                continue;
            };
            let choose = "\"new\" (something you could not do before), \"improved\" (something you had, now better) \
                 or \"fixed\" (something that was broken)";
            match &e["kind"] {
                Value::Null => faults.push(format!(
                    "{file} does not say what kind of change it is: add \"kind\": {choose}"
                )),
                Value::String(k) if ["new", "improved", "fixed"].contains(&k.as_str()) => {}
                other => faults.push(format!("{file}: \"kind\" is {choose}, not {other}")),
            }
            match e.get("highlight") {
                None => {}
                Some(Value::Bool(true)) => highlights
                    .entry(e["date"].as_str().unwrap_or("").to_string())
                    .or_default()
                    .push(id),
                Some(other) => faults.push(format!(
                    "{file}: \"highlight\" is true for one of the few big changes, or left out, not {other}"
                )),
            }
        }
        for (day, ids) in highlights {
            if ids.len() > MAX_HIGHLIGHTS {
                faults.push(format!(
                    "{day} has {} entries with \"highlight\": true, and a day has at most {MAX_HIGHLIGHTS}: leave it \
                     out of the smaller ones of {}",
                    ids.len(),
                    ids.join(", ")
                ));
            }
        }
        faults
    }

    /// What is wrong with these `release.json` files.
    fn release_faults(releases: &[(&str, &str)]) -> Vec<String> {
        let mut faults = Vec::new();
        for (folder, text) in releases {
            let file = format!("src/news/{folder}/release.json");
            if numbers(folder).is_none() {
                faults.push(format!(
                    "src/news/{folder}: a folder here is named for its version, such as 0.0.1"
                ));
            }
            let Ok(r) = serde_json::from_str::<Value>(text) else {
                faults.push(format!("{file} does not read as JSON"));
                continue;
            };
            if r["version"] != json!(folder) {
                faults.push(format!(
                    "{file}: \"version\" is its folder's name, \"{folder}\", not {}",
                    r["version"]
                ));
            }
            if !real_time(&r["date"], &r["time"]) {
                faults.push(format!(
                    "{file}: \"date\" is YYYY-MM-DD and \"time\" is HH:MM, not {} and {}",
                    r["date"], r["time"]
                ));
            }
        }
        faults
    }

    #[test]
    fn every_entry_says_its_kind_and_every_release_matches_its_folder() {
        let faults = [entry_faults(FILES), release_faults(RELEASES)].concat();
        assert!(
            faults.is_empty(),
            "src/news/README.md says what is in an entry:\n{}",
            faults.join("\n")
        );
    }

    #[test]
    fn an_entry_with_no_kind_or_a_wrong_one_is_told_what_to_write() {
        let one = |text: &str| entry_faults(&[("", "a", text)]);
        for kind in ["new", "improved", "fixed"] {
            assert!(one(&format!(r#"{{"kind": "{kind}"}}"#)).is_empty());
        }
        let missing = one(r#"{"title": "A"}"#);
        assert_eq!(missing.len(), 1);
        for said in [
            "src/news/a.json",
            "add \"kind\"",
            "\"new\"",
            "\"improved\"",
            "\"fixed\"",
        ] {
            assert!(missing[0].contains(said), "{said}: {}", missing[0]);
        }
        for wrong in [r#""better""#, r#""New""#, r#""""#, "true", "[]"] {
            let faults = one(&format!(r#"{{"kind": {wrong}}}"#));
            assert_eq!(faults.len(), 1, "{wrong}");
            assert!(faults[0].contains(&format!("not {wrong}")), "{}", faults[0]);
        }
        // In a version's folder too, by its place.
        let moved = entry_faults(&[("0.0.1", "a", "{}")]);
        assert!(moved[0].contains("src/news/0.0.1/a.json"), "{}", moved[0]);
    }

    #[test]
    fn a_highlight_is_true_or_left_out_and_at_most_three_a_day() {
        let big = r#"{"kind": "new", "date": "2026-01-02", "highlight": true}"#;
        let next = r#"{"kind": "new", "date": "2026-01-03", "highlight": true}"#;
        let files = [
            ("", "a", big),
            ("0.0.1", "b", big),
            ("", "c", big),
            ("", "d", next),
        ];
        assert_eq!(entry_faults(&files), Vec::<String>::new());
        // The day counts, not the folder.
        let four = [files.as_slice(), &[("0.0.2", "e", big)]].concat();
        let faults = entry_faults(&four);
        assert_eq!(faults.len(), 1);
        assert!(
            faults[0].starts_with("2026-01-02 has 4") && faults[0].contains("a, b, c, e"),
            "{}",
            faults[0]
        );
        for wrong in ["false", r#""true""#, "null"] {
            let text = format!(r#"{{"kind": "new", "highlight": {wrong}}}"#);
            assert_eq!(entry_faults(&[("", "a", &text)]).len(), 1, "{wrong}");
        }
    }

    #[test]
    fn a_release_that_does_not_match_its_folder_is_a_fault() {
        let good = r#"{"version": "0.0.1", "date": "2026-01-02", "time": "08:00"}"#;
        assert_eq!(release_faults(&[("0.0.1", good)]), Vec::<String>::new());
        for (folder, text) in [
            ("0.0.2", good),
            (
                "v0.0.1",
                r#"{"version": "v0.0.1", "date": "2026-01-02", "time": "08:00"}"#,
            ),
            (
                "0.0.01",
                r#"{"version": "0.0.01", "date": "2026-01-02", "time": "08:00"}"#,
            ),
            ("0.0.1", r#"{"date": "2026-01-02", "time": "08:00"}"#),
            ("0.0.1", r#"{"version": "0.0.1", "date": "2026-01-02"}"#),
            (
                "0.0.1",
                r#"{"version": "0.0.1", "date": "2026-02-30", "time": "08:00"}"#,
            ),
            ("0.0.1", "not JSON"),
        ] {
            assert_eq!(
                release_faults(&[(folder, text)]).len(),
                1,
                "{folder}: {text}"
            );
        }
    }

    #[test]
    fn versions_are_newest_first_by_number_with_their_date_and_time() {
        let text =
            |v: &str| format!(r#"{{"version": "{v}", "date": "2026-01-02", "time": "08:00"}}"#);
        let named = ["0.0.10", "0.0.9", "0.1.0", "0.0.100"].map(|v| (v, text(v)));
        let releases: Vec<(&str, &str)> = named.iter().map(|(v, t)| (*v, t.as_str())).collect();
        let got = versions(&releases);
        let order: Vec<&str> = got.iter().filter_map(|v| v["version"].as_str()).collect();
        assert_eq!(order, ["0.1.0", "0.0.100", "0.0.10", "0.0.9"]);
        assert_eq!(
            got[3],
            json!({"version": "0.0.9", "date": "2026-01-02", "time": "08:00"})
        );
    }

    /// A made-up `src/news/`, each file with its text.
    fn folder(name: &str, files: &[(&str, &str)]) -> TestDir {
        let dir = TestDir::new("workroom-news", name);
        for (file, text) in files {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        dir
    }

    /// The entries of a made-up `src/news/`, as the program would have them.
    fn entries_in(dir: &Path) -> Vec<Value> {
        let found = gather(dir).unwrap();
        let files: Vec<(&str, &str, &str)> = found
            .entries
            .iter()
            .map(|(v, id, text)| (v.as_str(), id.as_str(), text.as_str()))
            .collect();
        newest_first(&files)
    }

    #[test]
    fn an_entry_moved_into_a_version_keeps_its_id_and_is_not_told_again() {
        let a = r#"{"date": "2026-01-01", "time": "08:00", "kind": "fixed"}"#;
        let b = r#"{"date": "2026-01-02", "time": "08:00", "kind": "new", "highlight": true}"#;
        let release = r#"{"version": "0.0.1", "date": "2026-01-01", "time": "09:00"}"#;
        let before = entries_in(&folder("before", &[("a.json", a), ("README.md", "words")]));
        assert_eq!(
            before,
            [
                json!({"id": "a", "version": "", "kind": "fixed", "highlight": false,
                "date": "2026-01-01", "time": "08:00"})
            ]
        );
        let told: Vec<String> = told_by(&notice_key(&untold(&before, &[])))
            .map(str::to_string)
            .collect();
        assert_eq!(told, ["a"]);

        let dir = folder(
            "after",
            &[
                ("0.0.1/a.json", a),
                ("0.0.1/release.json", release),
                ("b.json", b),
            ],
        );
        // An empty folder, as git leaves one behind, is no version.
        std::fs::create_dir(dir.join("0.0.2")).unwrap();
        let found = gather(&dir).unwrap();
        assert_eq!(found.releases, [("0.0.1".to_string(), release.to_string())]);
        let after = entries_in(&dir);
        let places: Vec<_> = after
            .iter()
            .map(|e| (e["id"].as_str().unwrap(), e["version"].as_str().unwrap()))
            .collect();
        assert_eq!(places, [("b", ""), ("a", "0.0.1")]);
        assert_eq!(after[0]["highlight"], json!(true));
        assert_eq!(notice_key(&untold(&after, &told)), "news-b");
    }

    #[test]
    fn files_that_lie_wrong_stop_the_build() {
        let r = "{}";
        for (name, files, said) in [
            (
                "twice",
                vec![
                    ("a.json", r),
                    ("0.0.1/a.json", r),
                    ("0.0.1/release.json", r),
                ],
                "same name",
            ),
            (
                "twice-in-versions",
                vec![
                    ("0.0.1/a.json", r),
                    ("0.0.1/release.json", r),
                    ("0.0.2/a.json", r),
                    ("0.0.2/release.json", r),
                ],
                "same name",
            ),
            (
                "no-release",
                vec![("0.0.1/a.json", r)],
                "needs a release.json",
            ),
            (
                "release-at-the-top",
                vec![("release.json", r)],
                "in the folder of its version",
            ),
            (
                "too-deep",
                vec![("0.0.1/release.json", r), ("0.0.1/more/a.json", r)],
                "holds files only",
            ),
        ] {
            let dir = folder(name, &files);
            let e = gather(&dir).expect_err(name);
            assert!(e.contains(said), "{name}: {e}");
        }
    }

    #[test]
    fn every_entry_has_an_id_a_date_a_title_and_words_newest_first() {
        assert!(!FILES.is_empty(), "src/news/ has entries");
        for (_, id, text) in FILES {
            let read = serde_json::from_str::<serde_json::Map<String, Value>>(text);
            let e = read.unwrap_or_else(|e| panic!("src/news/{id}.json does not read: {e}"));
            assert!(
                !e.contains_key("id"),
                "src/news/{id}.json: the file's name is the id, so leave it out"
            );
            for key in ["version", "unseen"] {
                assert!(
                    !e.contains_key(key),
                    "src/news/{id}.json: Workroom works out \"{key}\" itself, so leave it out"
                );
            }
            // A notice names the entries it tells of by their ids, with commas between them.
            assert!(
                id.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                "src/news/{id}.json: a name is YYYY-MM-DD-SHORT-NAME, in lower-case letters, digits and dashes"
            );
        }
        let all = entries();
        assert_eq!(all.len(), FILES.len(), "every file is an entry");
        let mut ids = Vec::new();
        for e in &all {
            for key in ["id", "date", "time", "title", "body", "open"] {
                assert!(e[key].is_string(), "{key} of {e}");
            }
            // The order compares them as text, so each must be a real one, written in full.
            assert!(
                real_time(&e["date"], &e["time"]),
                "{}: date is YYYY-MM-DD and time is HH:MM, not {} and {}",
                e["id"],
                e["date"],
                e["time"]
            );
            assert!(
                !e["title"].as_str().unwrap().is_empty() && !e["body"].as_str().unwrap().is_empty()
            );
            // The entry is told as a notice, whose words are cut past this length.
            assert!(
                e["body"].as_str().unwrap().len() <= crate::engine::notices::MAX_BODY,
                "{} is longer than a notice shows whole",
                e["id"]
            );
            assert!(e["moved"].as_array().is_some_and(|m| m
                .iter()
                .all(|x| x["was"].is_string() && x["now"].is_string())));
            ids.push(e["id"].as_str().unwrap().to_string());
        }
        let dates: Vec<&str> = all.iter().map(|e| e["date"].as_str().unwrap()).collect();
        assert!(
            dates.windows(2).all(|w| w[0] >= w[1]),
            "newest first: {dates:?}"
        );
        let mut unique = ids.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), ids.len(), "each id once");
    }

    #[test]
    fn the_order_is_by_day_then_time_then_id_however_the_files_are_listed() {
        let mut files = [
            ("", "d-early", r#"{"date": "2026-01-02", "time": "08:00"}"#),
            (
                "0.0.1",
                "a-day-before",
                r#"{"date": "2026-01-01", "time": "23:00"}"#,
            ),
            (
                "0.0.1",
                "b-same-minute",
                r#"{"date": "2026-01-02", "time": "09:30"}"#,
            ),
            (
                "",
                "c-same-minute",
                r#"{"date": "2026-01-02", "time": "09:30"}"#,
            ),
        ];
        let want = ["c-same-minute", "b-same-minute", "d-early", "a-day-before"];
        for _ in 0..files.len() {
            files.rotate_left(1);
            let got = newest_first(&files);
            let ids: Vec<&str> = got.iter().map(|e| e["id"].as_str().unwrap()).collect();
            assert_eq!(ids, want);
        }
    }

    /// A branch from before the entries were files may bring the one list back in a merge; nothing would read it.
    #[test]
    fn the_one_list_does_not_come_back() {
        let list = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/news.json");
        assert!(
            !list.exists(),
            "src/news.json is read by nothing: put each new entry in a file of its own in src/news/"
        );
    }
}
