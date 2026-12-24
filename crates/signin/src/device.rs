//! What kind of device a sign-in was made on, in plain words: "Chrome on Windows".
//!
//! What a browser says of itself is a stranger's text. It is only looked through for marks known here, and nothing of it
//! is kept: a [`Device`] holds words of this file alone, also one read back from the sessions file.

use std::fmt;

/// What a browser's own text holds, and our word for it. The first that fits counts: most browsers also name the ones they
/// are built from or want to be taken for.
const BROWSERS: [(&str, &str); 12] = [
    ("Edg/", "Edge"),
    ("EdgA/", "Edge"),
    ("EdgiOS/", "Edge"),
    ("OPR/", "Opera"),
    ("SamsungBrowser/", "Samsung Internet"),
    ("Firefox/", "Firefox"),
    ("FxiOS/", "Firefox"),
    ("CriOS/", "Chrome"),
    ("Chrome/", "Chrome"),
    ("Chromium/", "Chrome"),
    ("Safari/", "Safari"),
    ("", "A browser"),
];
const SYSTEMS: [(&str, &str); 8] = [
    ("iPhone", "iPhone"),
    ("iPad", "iPad"),
    ("Android", "Android"),
    ("CrOS", "ChromeOS"),
    ("Windows", "Windows"),
    ("Macintosh", "Mac"),
    ("Linux", "Linux"),
    ("", "an unknown device"),
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Device {
    browser: &'static str,
    system: &'static str,
}

impl Device {
    /// From what a browser says of itself (its `User-Agent`), empty when it says nothing.
    pub fn of(says: &str) -> Device {
        let first = |known: &[(&str, &'static str)]| {
            let fits = known.iter().find(|(mark, _)| says.contains(mark));
            fits.map_or("", |(_, word)| word)
        };
        Device {
            browser: first(&BROWSERS),
            system: first(&SYSTEMS),
        }
    }

    /// From the words a [`Device`] was written down with; None for any others.
    pub(crate) fn from_words(words: &str) -> Option<Device> {
        let (browser, system) = words.split_once(" on ")?;
        let known = |all: &[(&str, &'static str)], word: &str| {
            all.iter().map(|(_, ours)| *ours).find(|ours| *ours == word)
        };
        Some(Device {
            browser: known(&BROWSERS, browser)?,
            system: known(&SYSTEMS, system)?,
        })
    }
}

impl fmt::Display for Device {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} on {}", self.browser, self.system)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_browser_is_named_in_our_own_words() {
        let webkit = "AppleWebKit/537.36 (KHTML, like Gecko)";
        for (says, words) in [
            (
                format!("Mozilla/5.0 (Windows NT 10.0; Win64; x64) {webkit} Chrome/140.0.0.0 Safari/537.36"),
                "Chrome on Windows",
            ),
            (
                format!("Mozilla/5.0 (Windows NT 10.0; Win64; x64) {webkit} Chrome/140.0.0.0 Safari/537.36 Edg/140.0.0.0"),
                "Edge on Windows",
            ),
            (
                format!("Mozilla/5.0 (Linux; Android 10; K) {webkit} Chrome/140.0.0.0 Mobile Safari/537.36"),
                "Chrome on Android",
            ),
            (
                "Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) \
                 Version/18.5 Mobile/15E148 Safari/604.1"
                    .to_string(),
                "Safari on iPhone",
            ),
            (
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10.15; rv:140.0) Gecko/20100101 Firefox/140.0".to_string(),
                "Firefox on Mac",
            ),
            ("curl/8.5.0".to_string(), "A browser on an unknown device"),
            (String::new(), "A browser on an unknown device"),
        ] {
            assert_eq!(Device::of(&says).to_string(), words, "{says}");
        }
    }

    #[test]
    fn nothing_of_a_strangers_text_is_kept_or_read_back() {
        let kept = Device::of("<b>Chrome/1</b> Windows on\nmy own words").to_string();
        assert_eq!(kept, "Chrome on Windows");
        for (_, browser) in BROWSERS {
            for (_, system) in SYSTEMS {
                let device = Device { browser, system };
                assert_eq!(Device::from_words(&device.to_string()), Some(device));
            }
        }
        for words in ["", "Chrome", "Chrome on <b>", "me on Windows"] {
            assert_eq!(Device::from_words(words), None, "{words}");
        }
    }
}
