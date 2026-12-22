//! What's new: the changes a person notices, written for them (`src/news/`, one file per entry; its README says what
//! is in one), and where things they knew moved to. After an update, the first start tells what is new since the last
//! one with one notice behind the bell (`notices.rs`); the page lists every entry in its What's new window. A new
//! install tells nothing: what is there is all new to the person, and the first-run steps show it.

use super::*;

/// Each file of `src/news/`: its name without `.json`, and its text (gathered by `build.rs`).
const FILES: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/news.rs"));

/// The entries, newest first. A file that does not read is a fault of the build, which the unit test below catches.
fn entries() -> Vec<Value> {
    newest_first(FILES)
}

/// The entries of these files, each with its file's name as its id, by the date and time (UTC) each one says. Entries
/// of the same minute go by id, so the order never depends on how the files were listed or merged.
fn newest_first(files: &[(&str, &str)]) -> Vec<Value> {
    let mut all: Vec<Value> = files
        .iter()
        .filter_map(|(id, text)| {
            let mut e: Value = serde_json::from_str(text).ok()?;
            e.as_object_mut()?.insert("id".into(), json!(id));
            Some(e)
        })
        .collect();
    let key = |e: &Value| ["date", "time", "id"].map(|k| e[k].as_str().unwrap_or("").to_string());
    all.sort_by_cached_key(|e| std::cmp::Reverse(key(e)));
    all
}

impl Engine {
    /// GET /api/news: every entry, newest first.
    pub fn news_view(&self) -> R<Value> {
        Ok(json!({"entries": entries()}))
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
        let untold: Vec<&Value> = all
            .iter()
            .filter(|e| !told.iter().any(|t| Some(t.as_str()) == e["id"].as_str()))
            .collect();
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
                // The entries it tells of name it: told once, and a later set (even one that starts the same) is new.
                key: format!(
                    "news-{}",
                    untold
                        .iter()
                        .filter_map(|e| e["id"].as_str())
                        .collect::<Vec<_>>()
                        .join(",")
                ),
                kind: "news",
                task_id: 0,
                room_id: 0,
                title,
                body,
            });
        }
        let _ = self.db(|c| {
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
    use super::{entries, newest_first, Value, FILES};

    #[test]
    fn every_entry_has_an_id_a_date_a_title_and_words_newest_first() {
        assert!(!FILES.is_empty(), "src/news/ has entries");
        for (id, text) in FILES {
            let read = serde_json::from_str::<serde_json::Map<String, Value>>(text);
            let e = read.unwrap_or_else(|e| panic!("src/news/{id}.json does not read: {e}"));
            assert!(
                !e.contains_key("id"),
                "src/news/{id}.json: the file's name is the id, so leave it out"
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
            let at = format!(
                "{}T{}:00",
                e["date"].as_str().unwrap(),
                e["time"].as_str().unwrap()
            );
            assert!(
                at.parse::<jiff::civil::DateTime>()
                    .is_ok_and(|d| d.to_string() == at),
                "{}: date is YYYY-MM-DD and time is HH:MM, not {at}",
                e["id"]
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
            ("d-early", r#"{"date": "2026-01-02", "time": "08:00"}"#),
            ("a-day-before", r#"{"date": "2026-01-01", "time": "23:00"}"#),
            (
                "b-same-minute",
                r#"{"date": "2026-01-02", "time": "09:30"}"#,
            ),
            (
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
