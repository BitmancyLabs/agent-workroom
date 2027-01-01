//! A settings file caught while it is being saved.
//!
//! Many editors and scripts save by emptying the file and then writing it, or by moving the old one away first. A read in
//! that moment finds a blank file, or none, which reads as good settings with nothing in them: no spending limit, no
//! account, no tool, and every "always allow" taken back for good. So a blank file is taken only once it has stood so for
//! [`STANDS`]. Workroom's own saves are done in one step and never leave a blank one (`Settings::save`).
//!
//! Area: Accounts and agents.

use super::lock;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long a blank file stands before it is taken for what the person wants.
const STANDS: Duration = Duration::from_secs(2);

/// Since when the file was found blank, each time it was read.
#[derive(Default)]
pub(super) struct HalfSaved(Mutex<Option<Instant>>);

impl HalfSaved {
    /// The file was read and is `blank` or not: whether it is too early to take it.
    pub(super) fn waits(&self, blank: bool) -> bool {
        self.waits_at(blank, Instant::now())
    }

    fn waits_at(&self, blank: bool, now: Instant) -> bool {
        let mut since = lock(&self.0);
        if !blank {
            *since = None;
            return false;
        }
        now.duration_since(*since.get_or_insert(now)) < STANDS
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::engine_with;
    use super::super::*;
    use super::*;

    const FULL: &str = "[agent]\nprogram = \"/bin/true\"\n[mcp.notes]\ncommand = \"notes\"\n\
        [budgets.all]\nscope = \"org:default\"\nmeasure = \"turns\"\nlimit = 3\nperiod = \"day\"\n";

    #[test]
    fn a_blank_file_is_early_for_two_seconds_from_when_it_was_first_found_so() {
        let saved = HalfSaved::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert!(saved.waits_at(true, at(0)) && saved.waits_at(true, at(1900)));
        assert!(!saved.waits_at(true, at(2000)) && !saved.waits_at(true, at(9000)));
        // Full in between: counted anew.
        assert!(!saved.waits_at(false, at(9100)) && saved.waits_at(true, at(9200)));
    }

    /// An answer for the tool, and one for no tool of the settings. Gives how many are left.
    fn allow(e: &Engine) -> usize {
        let sql = "INSERT INTO project_rules (project_id, tool, created_ts) VALUES (?1, ?2, 1)";
        e.db(|c| {
            let one = project_folder::for_a_test(c, "one", "/tmp/no-such-one")?;
            for tool in ["mcp__notes__save", "Bash"] {
                db::exec(c, sql, params![one, tool])?;
            }
            Ok(())
        })
        .unwrap();
        answers(e)
    }

    fn answers(e: &Engine) -> usize {
        e.db(|c| db::rows(c, "SELECT id FROM project_rules", []))
            .unwrap()
            .len()
    }

    /// Two seconds go by since the file was first found blank.
    fn later(e: &Engine) {
        let mut since = lock(&e.half_saved.0);
        *since = since.and_then(|at| at.checked_sub(STANDS));
        assert!(since.is_some(), "it was not found blank");
    }

    #[test]
    fn a_settings_file_caught_while_it_is_saved_changes_nothing() {
        const NAME: &str =
            "engine::half_saved::tests::a_settings_file_caught_while_it_is_saved_changes_nothing";
        const INNER: &str = "WORKROOM_TEST_HALF_SAVED";
        if std::env::var_os(INNER).is_none() {
            // In a process of its own: where the settings file is comes from the environment.
            let dir = testdir::TestDir::new("wr", "half-saved");
            let ran = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", NAME, "--nocapture"])
                .env(INNER, "1")
                .env("WORKROOM_CONFIG", dir.join("settings.toml"))
                .env("HOME", dir.join("me"))
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&ran.stdout);
            let failed = String::from_utf8_lossy(&ran.stderr);
            assert!(
                ran.status.success() && said.contains("1 passed"),
                "{said}\n{failed}"
            );
            return;
        }
        let file = crate::settings::file_path().unwrap();
        let dir = file.parent().unwrap().to_path_buf();
        let put = |text: &str| std::fs::write(&file, text).unwrap();
        put(FULL);
        let settings = crate::settings::Settings::load().unwrap();
        let e = engine_with(&dir, &settings, Some(&dir.join("me")));
        assert_eq!(allow(&e), 2);
        let holds = |what: &str| {
            let agents = e.agents();
            let now = (agents.budgets.len(), agents.mcp.len(), answers(&e));
            assert_eq!(now, (1, 1, 2), "{what}");
        };
        for blank in ["", "\n \n"] {
            put(blank);
            holds("emptied");
            // Nor does the page write its one change in place of all that is in the file.
            let refused = e.add_budget(&json!({"id": "more", "scope": "org:default", "measure": "turns", "limit": 9, "period": "day"}));
            assert_eq!(refused.unwrap_err().status, 409);
            put(FULL);
            holds("and written");
            assert!(lock(&e.half_saved.0).is_none());
        }
        std::fs::remove_file(&file).unwrap();
        holds("moved away");
        // The save had a mistake in it: the settings from before go on holding, and they are the full ones.
        put(&FULL.replace("limit = 3", "limit = \"plenty\""));
        holds("with a mistake");
        assert!(e.agents_problem().is_some());
        // Taken out on purpose.
        std::fs::remove_file(&file).unwrap();
        holds("gone for a moment");
        later(&e);
        assert!(e.agents().budgets.is_empty() && e.agents_problem().is_none());
        assert_eq!(answers(&e), 1, "only what was no tool's stays");
        // Saved in one step, with nothing set any more: taken at once.
        put(FULL);
        assert_eq!(e.agents().mcp.len(), 1);
        let mut settings = crate::settings::Settings::load().unwrap();
        settings.put("agent.program", None);
        settings.put_mcp("notes", None);
        settings.put_budget("all", None);
        settings.save().unwrap();
        assert!(e.agents().mcp.is_empty());
    }
}
