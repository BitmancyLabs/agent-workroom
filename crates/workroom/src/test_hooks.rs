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

/// Wait as many milliseconds as a hook says, so that a test sees what happens meanwhile. Nothing said, no wait.
pub(crate) fn wait(said: Option<String>) {
    if let Some(ms) = number(said) {
        std::thread::sleep(std::time::Duration::from_millis(ms));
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
}
