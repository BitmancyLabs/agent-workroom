//! A settings file caught while it is being saved.
//!
//! Many editors and scripts save by emptying the file and then writing it, or by moving the old one away first. A read in
//! that moment finds a blank file, or none, which reads as good settings with nothing in them: no spending limit, no
//! account, no tool, and every "always allow" taken back for good. So a blank file is taken only once it has stood so for
//! [`STANDS`]. Workroom's own saves are done in one step and never leave a blank one (`Settings::save`).
//!
//! Area: Accounts and agents.

use super::{lock, no, unusable, Engine, Seen, R};
use crate::settings::Settings;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long a blank file stands before it is taken for what the person wants.
const STANDS: Duration = Duration::from_secs(2);

/// The blank file that was found last, and when it was found first.
#[derive(Default)]
pub(super) struct HalfSaved(Mutex<Option<(Seen, Instant)>>);

impl HalfSaved {
    /// The settings of the file, `seen` before this reads it. None while it is being saved: nothing of it is taken then,
    /// and whoever asks next reads it again.
    pub(super) fn read_whole(&self, seen: &Seen) -> Option<Result<Settings, String>> {
        let read = Settings::load();
        let blank = read.as_ref().is_ok_and(|s| s.is_blank());
        (Seen::of_settings() == *seen && !self.waits(seen, blank)).then_some(read)
    }

    /// The file `seen` was read and is `blank` or not: whether it is too early to take it. Another blank file than the
    /// last one is a save of its own.
    fn waits(&self, seen: &Seen, blank: bool) -> bool {
        self.waits_at(seen, blank, Instant::now())
    }

    fn waits_at(&self, seen: &Seen, blank: bool, now: Instant) -> bool {
        if !blank {
            *lock(&self.0) = None;
            return false;
        }
        let mut found = lock(&self.0);
        let since = match found.as_ref() {
            Some((was, since)) if was == seen => *since,
            _ => now,
        };
        *found = Some((seen.clone(), since));
        now.duration_since(since) < STANDS
    }

    /// The settings in force are of a blank file: whether the file is another one by now, also one with a mistake in
    /// it, or has not stood blank for long.
    pub(super) fn may_be_full_yet(&self) -> bool {
        let seen = Seen::of_settings();
        !Settings::load().is_ok_and(|s| s.is_blank()) || self.waits(&seen, true)
    }

    /// The file is the one whose settings, `agents`, are in force: what was found blank was a moment of a save. Not
    /// where that file is a blank one itself, which a start waits for ([`HalfSaved::may_be_full_yet`]).
    pub(super) fn in_force(&self, agents: &crate::settings::Agents) {
        if !agents.of_blank {
            *lock(&self.0) = None;
        }
    }
}

impl Engine {
    /// The settings file, for who changes it or does for good what it says: not the blank one of a moment.
    pub(super) fn settings_to_act_on(&self) -> R<Settings> {
        let settings = Settings::load().map_err(unusable)?;
        self.not_half_saved(&settings)?;
        Ok(settings)
    }

    /// Refuses settings read while another program saved the file: to write them would lose all else that is in it.
    pub(super) fn not_half_saved(&self, read: &Settings) -> R<()> {
        if read.is_blank() && !self.agents().of_blank {
            return Err(no(409, "not saved: another program is saving the settings file just now. Try again in a moment"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;

    const FULL: &str = "[agent]\nprogram = \"/bin/true\"\n[mcp.notes]\ncommand = \"notes\"\n\
        [budgets.all]\nscope = \"org:default\"\nmeasure = \"turns\"\nlimit = 3\nperiod = \"day\"\n";

    #[test]
    fn a_blank_file_is_early_for_two_seconds_from_when_it_was_first_found_so() {
        let saved = HalfSaved::default();
        let (gone, other) = (Seen(vec![None]), Seen(vec![Some([1; 7])]));
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert!(saved.waits_at(&gone, true, at(0)) && saved.waits_at(&gone, true, at(1900)));
        assert!(!saved.waits_at(&gone, true, at(2000)) && !saved.waits_at(&gone, true, at(9000)));
        // Full in between, or another blank file, as of the next save: counted anew.
        assert!(!saved.waits_at(&other, false, at(9100)) && saved.waits_at(&gone, true, at(9200)));
        assert!(
            saved.waits_at(&other, true, at(15000)) && !saved.waits_at(&other, true, at(17000))
        );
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
        let mut found = lock(&e.half_saved.0);
        let (_, since) = found.as_mut().expect("it was found blank");
        *since = since.checked_sub(STANDS).unwrap();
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
                .env("WORKROOM_CONFIG", dir.join("conf/settings.toml"))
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
        let (conf, dir) = (file.parent().unwrap(), file.ancestors().nth(2).unwrap());
        std::fs::create_dir(conf).unwrap();
        let put = |text: &str| std::fs::write(&file, text).unwrap();
        put(FULL);
        // Changed after a start read it and before the engine is open, as while the database is made ready: read then.
        let (seen, settings) = (Seen::of_settings(), Settings::load().unwrap());
        put(&FULL.replace("limit = 3", "limit = 33"));
        let me = dir.join("me");
        let config = Config {
            fence_bin: "/bin/true".into(),
            program_bin: "/bin/true".into(),
            agents: crate::settings::Agents::of(&settings, Some(&me), dir).unwrap(),
            settings_seen: seen,
            flags: Vec::new(),
            settings_at_start: Vec::new(),
            page_port: None,
        };
        let e = Engine::open(dir.to_path_buf(), config).unwrap();
        assert_eq!(e.agents().budgets[0].limit, 33.0);
        put(FULL);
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
        // The very same file comes back, as of a folder that was away: the next blank moment is one of its own.
        put(FULL);
        holds("back");
        let aside = dir.join("aside");
        std::fs::rename(conf, &aside).unwrap();
        holds("away");
        later(&e);
        std::fs::rename(&aside, conf).unwrap();
        holds("the same again");
        std::fs::remove_file(&file).unwrap();
        holds("moved away again");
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
        let mut settings = Settings::load().unwrap();
        settings.put("agent.program", None);
        settings.put_mcp("notes", None);
        settings.put_budget("all", None);
        settings.save().unwrap();
        assert!(e.agents().mcp.is_empty());
        // A link to a file elsewhere, as of a folder of dotfiles: a change there counts, by hand or of a save here.
        let there = dir.join("there.toml");
        std::fs::rename(&file, &there).unwrap();
        std::os::unix::fs::symlink(&there, &file).unwrap();
        assert!(e.agents().mcp.is_empty());
        std::fs::write(&there, FULL).unwrap();
        assert_eq!(e.agents().mcp.len(), 1);
        let mut settings = Settings::load().unwrap();
        settings.put_mcp("notes", None);
        settings.save().unwrap();
        assert!(file.is_symlink() && e.agents().mcp.is_empty());
    }

    /// A Workroom in `dir` that starts on settings of this text.
    fn starts_on(dir: &Path, text: &str) -> Arc<Engine> {
        let file = dir.join("settings.toml");
        std::fs::write(&file, text).unwrap();
        let settings = Settings::load_from(Some(file)).unwrap();
        super::super::tests::engine_with(dir, &settings, None)
    }

    /// The file a unit test's Workroom looks at again is not there, so blank all along.
    #[test]
    fn a_start_on_a_blank_file_takes_nothing_back_at_once() {
        let dir = testdir::TestDir::new("wr", "blank-start");
        assert_eq!(allow(&starts_on(&dir, FULL)), 2);
        let e = starts_on(&dir, "");
        assert_eq!(answers(&e), 2);
        assert!(!e.taking_back.holds(), "and none of it is used meanwhile");
        drop(e);
        let e = starts_on(&dir, FULL);
        assert!(answers(&e) == 2 && e.taking_back.holds());
        drop(e);
        let e = starts_on(&dir, "");
        later(&e);
        e.lapse_tick(0);
        assert!(answers(&e) == 1 && e.taking_back.holds());
    }
}
