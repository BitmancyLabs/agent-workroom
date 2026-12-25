//! Where things are: the person's home folder, the data folder, and the files in it every part reads.

use std::path::{Path, PathBuf};

/// What is said when no data folder can be found.
pub const NO_DATA_FOLDER: &str =
    "no data folder: give --home DIR, set WORKROOM_HOME, or set home in the settings file";

/// The person's home folder, from `HOME`. An empty `HOME` is none.
pub fn user_home() -> Option<PathBuf> {
    home_from(folder_var("HOME").map(PathBuf::into_os_string))
}

/// The folder or file a variable of the environment names, where Workroom finds what is the person's: `HOME`, the
/// `XDG_*_HOME`, `WORKROOM_HOME` and `WORKROOM_CONFIG`. An empty one is none. Read here and nowhere else (`tests/checks/test_real_folders.py`),
/// so that no unit test gets the real ones: see [`in_a_unit_test`].
pub fn folder_var(name: &str) -> Option<PathBuf> {
    #[cfg(debug_assertions)]
    if kept_from_tests(name) {
        return (name == "HOME").then(unit::home);
    }
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Whether this is a unit test, and the variable names no folder made for tests: then it is as if it were not set.
/// Never so in the program.
pub fn kept_from_tests(name: &str) -> bool {
    #[cfg(debug_assertions)]
    let kept = unit::runs() && {
        let said = std::env::var_os(name);
        !said.is_some_and(|v| unit::is_for_tests(Path::new(&v)))
    };
    #[cfg(not(debug_assertions))]
    let kept = {
        let _ = name;
        false
    };
    kept
}

/// Before Workroom's settings, database or record is opened by a path: a unit test that gives the real one ends here,
/// with why. The program itself passes, and none of this is in a release build.
pub fn in_a_unit_test(path: &Path) {
    #[cfg(debug_assertions)]
    if unit::runs() && !unit::is_for_tests(path) {
        if let Some(real) = unit::real_folders().iter().find(|r| path.starts_with(r)) {
            panic!(
                "a unit test wanted {}, which is in this computer's real Workroom folder {}: give it a folder of its own \
                 (testdir::TestDir)",
                path.display(),
                real.display()
            );
        }
    }
    #[cfg(not(debug_assertions))]
    let _ = path;
}

/// Unit tests, in whatever crate: known by the folder `deps` that Cargo puts their programs in, since a crate cannot see
/// that another one is being tested. The programs the flow and page tests start are not there.
#[cfg(debug_assertions)]
mod unit {
    use std::path::{Path, PathBuf};
    use std::sync::OnceLock;

    pub fn runs() -> bool {
        static RUNS: OnceLock<bool> = OnceLock::new();
        *RUNS.get_or_init(|| {
            let program = std::env::current_exe().ok();
            let folder = program.as_deref().and_then(Path::parent);
            folder.is_some_and(|d| d.ends_with("debug/deps"))
        })
    }

    /// A folder that a test gave the program it starts, or whoever runs the tests: one for things that go again.
    pub fn is_for_tests(path: &Path) -> bool {
        let temp = std::env::temp_dir();
        temp.is_absolute() && path.starts_with(&temp)
            || path.starts_with("/tmp")
            || path.starts_with("/var/tmp")
    }

    /// The home folder of a unit test that was given none: one that is not there, so nothing is in it.
    pub fn home() -> PathBuf {
        std::env::temp_dir().join(format!("workroom-unit-test-{}", std::process::id()))
    }

    /// Where the settings, the data and the state of this computer's Workroom are.
    pub fn real_folders() -> &'static [PathBuf] {
        static REAL: OnceLock<Vec<PathBuf>> = OnceLock::new();
        REAL.get_or_init(|| {
            let var = |name: &str| {
                std::env::var_os(name)
                    .filter(|v| !v.is_empty())
                    .map(PathBuf::from)
            };
            let home = var("HOME");
            let mut all: Vec<PathBuf> = [
                ("XDG_CONFIG_HOME", ".config"),
                ("XDG_DATA_HOME", ".local/share"),
                ("XDG_STATE_HOME", ".local/state"),
            ]
            .iter()
            .flat_map(|(name, usual)| [var(name), home.as_ref().map(|h| h.join(usual))])
            .flatten()
            .map(|d| d.join("workroom"))
            .collect();
            all.extend(var("WORKROOM_HOME"));
            all.extend(var("WORKROOM_CONFIG").and_then(|f| Some(f.parent()?.to_path_buf())));
            // One that is not a whole path would hold every path, or be another in each folder.
            all.retain(|d| d.is_absolute() && !is_for_tests(d));
            all
        })
    }
}

fn home_from(var: Option<std::ffi::OsString>) -> Option<PathBuf> {
    var.filter(|h| !h.is_empty()).map(PathBuf::from)
}

/// The record of a data folder.
pub fn record_file(home: &Path) -> PathBuf {
    in_a_unit_test(home);
    home.join("record").join("ledger.ndjson")
}

/// The database of a data folder, which also holds the record's anchor copy.
pub fn db_file(home: &Path) -> PathBuf {
    in_a_unit_test(home);
    home.join("workroom.db")
}

/// A folder as the person typed or picked it, as a real absolute path: `~` is their home folder, and links are
/// followed to where they lead, so a link changed later does not change what was allowed.
pub fn real_folder(text: &str) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("choose the folder to share".into());
    }
    let path = match text.strip_prefix("~/").or((text == "~").then_some("")) {
        Some(rest) => user_home()
            .ok_or("your home folder is not known here, so ~ cannot be used: give the whole path")?
            .join(rest),
        None => PathBuf::from(text),
    };
    if !path.is_absolute() {
        return Err(format!("{text} is not a whole path: start it with / or ~/"));
    }
    let real = std::fs::canonicalize(&path).map_err(|e| format!("{text} cannot be opened: {e}"))?;
    if !real.is_dir() {
        return Err(format!("{text} is not a folder"));
    }
    real.to_str()
        .map(str::to_string)
        .ok_or_else(|| format!("{text}: a folder's path must be text"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_home_is_no_home() {
        assert_eq!(home_from(Some("".into())), None);
        assert_eq!(home_from(None), None);
        assert_eq!(
            home_from(Some("/somewhere".into())),
            Some(PathBuf::from("/somewhere"))
        );
    }

    /// The variables that name such a folder, and what a computer with a Workroom of its own may have in them.
    #[cfg(debug_assertions)]
    const REAL: [(&str, &str); 6] = [
        ("HOME", "/srv/pat"),
        ("XDG_CONFIG_HOME", "/srv/conf"),
        ("XDG_DATA_HOME", "/srv/data"),
        ("XDG_STATE_HOME", "/srv/state"),
        ("WORKROOM_HOME", "/srv/elsewhere"),
        ("WORKROOM_CONFIG", "/srv/named/w.toml"),
    ];

    /// This test program once more, for the test `name` alone, with these variables and no others.
    #[cfg(debug_assertions)]
    fn again(name: &str, vars: &[(&str, &str)]) -> (bool, String) {
        let ran = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &format!("paths::tests::{name}"), "--nocapture"])
            .env_clear()
            .env("WORKROOM_TEST_AGAIN", "1")
            .envs(vars.iter().copied())
            .output()
            .unwrap();
        let out = String::from_utf8_lossy(&ran.stdout);
        assert!(
            out.contains("running 1 test"),
            "no test is named {name}: {out}"
        );
        let said = String::from_utf8_lossy(&ran.stderr).into_owned();
        (ran.status.success(), said)
    }

    /// Whatever the shell that runs the tests says, a unit test is given a home with nothing in it, and no other of
    /// these folders; one made for tests it does get.
    #[cfg(debug_assertions)]
    #[test]
    fn a_unit_test_gets_no_real_folder() {
        const NAME: &str = "a_unit_test_gets_no_real_folder";
        assert!(unit::runs(), "this is one");
        if std::env::var_os("WORKROOM_TEST_AGAIN").is_none() {
            let (well, said) = again(NAME, &REAL);
            assert!(well, "{said}");
            let made = REAL.map(|(name, _)| (name, "/tmp/made-for-tests"));
            let (well, said) = again(NAME, &made);
            assert!(well, "{said}");
            return;
        }
        for (name, real) in REAL {
            let given = folder_var(name);
            if std::env::var_os(name).unwrap() != real {
                assert_eq!(given, Some("/tmp/made-for-tests".into()), "{name}");
            } else if name == "HOME" {
                let home = given.unwrap();
                assert!(unit::is_for_tests(&home) && !home.exists(), "{home:?}");
            } else {
                assert_eq!(given, None, "{name}");
            }
        }
    }

    /// In a process of its own, whose folders are said to be real ones: nothing of them is made or read.
    #[cfg(debug_assertions)]
    #[test]
    fn one_that_opens_a_real_folder_by_its_path_fails_with_why() {
        const NAME: &str = "one_that_opens_a_real_folder_by_its_path_fails_with_why";
        if let Some(path) = std::env::var_os("WORKROOM_TEST_OPENS") {
            return in_a_unit_test(Path::new(&path));
        }
        let of_the_home = [("HOME", "/srv/pat")];
        let not_whole = [("HOME", "/srv/pat"), ("WORKROOM_CONFIG", "w.toml")];
        for (vars, path, fails) in [
            (
                &of_the_home[..],
                "/srv/pat/.config/workroom/config.toml",
                true,
            ),
            (
                &of_the_home,
                "/srv/pat/.local/share/workroom/workroom.db",
                true,
            ),
            (&of_the_home, "/srv/pat/.local/state/workroom/x", true),
            (
                &of_the_home,
                "/srv/pat/.config/workroom-of-another/x",
                false,
            ),
            (&REAL, "/srv/pat/.local/share/workroom/workroom.db", true),
            (&REAL, "/srv/conf/workroom/config.toml", true),
            (&REAL, "/srv/data/workroom/workroom.db", true),
            (&REAL, "/srv/state/workroom/x", true),
            (&REAL, "/srv/elsewhere/workroom.db", true),
            (&REAL, "/srv/named/w.toml", true),
            (&REAL, "/tmp/test/.config/workroom/config.toml", false),
            (&not_whole, "/srv/other/workroom.db", false),
        ] {
            let mut vars = vars.to_vec();
            vars.push(("WORKROOM_TEST_OPENS", path));
            let (well, said) = again(NAME, &vars);
            assert_eq!(!well, fails, "{path}: {said}");
            assert_eq!(
                said.contains("real Workroom folder"),
                fails,
                "{path}: {said}"
            );
        }
    }
}
