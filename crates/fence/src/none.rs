//! No fence: the program runs as this user, as any program the user starts does. The session is labelled as such
//! everywhere it is shown.
//!
//! A session has no fence only when its caller hands over the choice that allows it ([`Chosen`]). Nothing here looks for
//! one: no variable of the environment and no file is read, so nothing ambient can switch a fence off, and a fence that
//! cannot be made is a refusal and never this.
//!
//! The caller describes a session the same way for either backend, with the places its program sees inside a fence.
//! Without one those places are not there, so what names one (a word of the command, a variable) is given the host's own
//! place for it: [`Places`].

use std::path::Path;

pub const LABEL: &str = "not fenced";

/// The person's choice that a session has no fence, in words that say whose choice it is and where it is set. They are
/// shown with the session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chosen(String);

impl Chosen {
    /// None for no words: a choice nobody can be shown is none.
    pub fn new(words: &str) -> Option<Chosen> {
        let words = words.trim();
        (!words.is_empty()).then(|| Chosen(words.to_string()))
    }

    pub fn words(&self) -> &str {
        &self.0
    }
}

/// The places that a fence would show, and where they are on this machine: (the host's, the fence's) for each.
#[derive(Debug, Clone, Default)]
pub struct Places(Vec<(String, String)>);

impl Places {
    pub fn new(binds: &[(String, String)]) -> Places {
        // The later of two binds at one place is the one a fence shows, and the longer of two places that both hold a
        // path is the nearer one.
        let mut places: Vec<(String, String)> = binds.iter().rev().cloned().collect();
        places.sort_by_key(|(_, shown)| std::cmp::Reverse(shown.len()));
        Places(places)
    }

    /// The host's own path for one that names a shown place or something in it; any other word as it is.
    fn path(&self, word: &str) -> String {
        for (host, shown) in &self.0 {
            if let Ok(rest) = Path::new(word).strip_prefix(shown) {
                return match rest.to_str() {
                    Some("") | None => host.clone(),
                    Some(rest) => format!("{}/{rest}", host.trim_end_matches('/')),
                };
            }
        }
        word.to_string()
    }

    /// The same for a list of paths split at `:` (`PATH`), and for one behind a name (`--config=/etc/x`). An address
    /// (`http://...`) is no path.
    pub fn here(&self, word: &str) -> String {
        if word.contains("://") {
            return word.to_string();
        }
        if let Some((name, value)) = word.split_once('=').filter(|(n, _)| !n.contains('/')) {
            return format!("{name}={}", self.here(value));
        }
        let parts: Vec<String> = word.split(':').map(|part| self.path(part)).collect();
        parts.join(":")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_says_something() {
        assert_eq!(Chosen::new("  "), None);
        let words = "off for this project (agent.sandbox)";
        assert_eq!(Chosen::new(words).unwrap().words(), words);
    }

    #[test]
    fn a_shown_place_is_said_as_where_it_is() {
        let bind = |host: &str, shown: &str| (host.to_string(), shown.to_string());
        let places = Places::new(&[
            bind("/srv/wall", "/etc/claude-code"),
            bind("/opt/agent/bin/claude", "/usr/local/bin/claude"),
            bind("/srv/tools", "/tools"),
            bind("/srv/tools-deep", "/tools/deep"),
            bind("/usr/share/same", "/usr/share/same"),
            bind("/srv/later", "/tools"),
        ]);
        for (word, here) in [
            ("/usr/local/bin/claude", "/opt/agent/bin/claude"),
            (
                "/etc/claude-code/managed-settings.json",
                "/srv/wall/managed-settings.json",
            ),
            ("/tools/deep/x", "/srv/tools-deep/x"),
            ("/tools/x", "/srv/later/x"),
            ("/tools-of-mine/x", "/tools-of-mine/x"),
            ("/usr/share/same/a", "/usr/share/same/a"),
            (
                "/tools/bin:/usr/bin:/tools/deep",
                "/srv/later/bin:/usr/bin:/srv/tools-deep",
            ),
            (
                "--mcp-config=/tools/servers.json",
                "--mcp-config=/srv/later/servers.json",
            ),
            ("http://tools/x", "http://tools/x"),
            ("look in /tools please", "look in /tools please"),
            ("tools", "tools"),
            ("", ""),
        ] {
            assert_eq!(places.here(word), here, "{word}");
        }
    }
}
