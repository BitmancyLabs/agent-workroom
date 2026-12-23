//! What only the tests can ask of a running Workroom: a wait made longer, a limit made small, a file read from another
//! place, each by an environment variable whose name starts with `WORKROOM_TEST_`. Every one is read here, with
//! [`test_hook!`], which gives what the variable says, or `None`.
//!
//! None of it is in a release build: there the macro is `None` without its name being looked at, so no variable, setting
//! or file of an installed Workroom changes any of this, and `make dist` refuses a release program that holds such a
//! name.

/// What the variable says, without the blanks around it; `None` when it is not set, or says nothing.
#[cfg(debug_assertions)]
pub(crate) fn said(name: &str) -> Option<String> {
    let said = std::env::var(name).ok()?;
    Some(said.trim().to_string()).filter(|s| !s.is_empty())
}

#[cfg(debug_assertions)]
macro_rules! test_hook {
    ($name:literal) => {
        $crate::test_hooks::said($name)
    };
}

#[cfg(not(debug_assertions))]
macro_rules! test_hook {
    ($name:literal) => {
        None::<String>
    };
}

/// A hook's number; `None` when it says none.
pub(crate) fn number<T: std::str::FromStr>(said: Option<String>) -> Option<T> {
    said?.parse().ok()
}

/// Wait as many milliseconds as a hook says, so that a test sees what happens meanwhile. One that names a file instead
/// waits while that file is there, and writes `waits` into it, so that the test knows when the wait has begun and ends
/// it itself. Nothing said, or a file that is not there: no wait.
pub(crate) fn wait(said: Option<String>) {
    let Some(said) = said else { return };
    if let Ok(ms) = said.parse() {
        std::thread::sleep(std::time::Duration::from_millis(ms));
        return;
    }
    let file = std::path::Path::new(&said);
    if file.exists() {
        let _ = std::fs::write(file, "waits");
        while file.exists() {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hook_says_a_number_or_nothing() {
        let said = |s: &str| Some(s.to_string());
        assert_eq!(number::<u64>(said("250")), Some(250));
        for none in [None, said(""), said("soon"), said("-1")] {
            assert_eq!(number::<u64>(none), None);
        }
        assert_eq!(test_hook!("WORKROOM_TEST_NEVER_SET"), None);
    }

    #[test]
    fn a_wait_on_a_file_says_that_it_has_begun_and_ends_with_the_file() {
        let dir = testdir::TestDir::new("workroom", "hook-wait");
        let file = dir.path().join("hold");
        let said = Some(file.to_string_lossy().into_owned());
        wait(said.clone()); // no such file: no wait
        assert!(!file.exists());
        std::fs::write(&file, "").unwrap();
        let waits = std::thread::spawn(move || wait(said));
        while std::fs::read_to_string(&file).unwrap() != "waits" {
            std::thread::yield_now();
        }
        assert!(!waits.is_finished());
        std::fs::remove_file(&file).unwrap();
        waits.join().unwrap();
    }
}
