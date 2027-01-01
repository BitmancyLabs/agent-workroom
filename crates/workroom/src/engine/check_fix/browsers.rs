//! Area: Checks.
//!
//! This machine's Playwright browsers, for a project whose check uses them.

use super::*;

/// The Playwright browsers of this machine: the folder `PLAYWRIGHT_BROWSERS_PATH` names for Workroom, else
/// Playwright's own default, when it is a real folder (not a link).
pub(super) fn playwright_browsers() -> Option<PathBuf> {
    let named = std::env::var_os("PLAYWRIGHT_BROWSERS_PATH")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute());
    let default = crate::paths::user_home().map(|h| h.join(".cache/ms-playwright"));
    [named, default]
        .into_iter()
        .flatten()
        .find(|p| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir()))
        // As a sandbox binds it: whole, with no `.`, `..` or `/` at its end, which it refuses.
        .and_then(|p| std::fs::canonicalize(p).ok())
}

/// The newest Chromium Playwright put in `browsers` (`chromium-N/chrome-linux*/chrome`), by its whole path.
pub(super) fn newest_chromium(browsers: &Path) -> Option<PathBuf> {
    let mut found: Vec<(u64, PathBuf)> = Vec::new();
    for e in std::fs::read_dir(browsers).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(n) = name
            .strip_prefix("chromium-")
            .and_then(|n| n.parse::<u64>().ok())
        else {
            continue;
        };
        let Ok(inner) = std::fs::read_dir(e.path()) else {
            continue;
        };
        for d in inner.flatten() {
            let chrome = d.path().join("chrome");
            if d.file_name().to_string_lossy().starts_with("chrome-linux") && chrome.is_file() {
                found.push((n, chrome));
            }
        }
    }
    found.into_iter().max_by_key(|(n, _)| *n).map(|(_, p)| p)
}

/// A folder of Workroom's own under `home` that holds `chromium` and `chromium-browser`, links to `chrome`, for the
/// front of a check's `PATH`: a program that looks for Chromium by those names finds Playwright's, not a snap's,
/// which cannot start in a sandbox. Each link is made beside its place and renamed onto it, so a check that starts
/// meanwhile finds the old link or the new one.
pub(super) fn chromium_on_path(home: &Path, chrome: &Path) -> Option<PathBuf> {
    // One folder for each Chromium, so checks of projects that see different ones never change each other's links.
    let top = home.join("check-browsers");
    crate::fsutil::private_dir(&top).ok()?;
    let digest = ledger::hex::sha256_hex(chrome.to_string_lossy().as_bytes());
    let dir = top.join(&digest[..16]);
    crate::fsutil::private_dir(&dir).ok()?;
    for name in ["chromium", "chromium-browser"] {
        let at = dir.join(name);
        if std::fs::read_link(&at).is_ok_and(|t| t == chrome) {
            continue;
        }
        let new = dir.join(format!(".{name}.{}", std::process::id()));
        let _ = std::fs::remove_file(&new);
        std::os::unix::fs::symlink(chrome, &new).ok()?;
        std::fs::rename(&new, &at).ok()?;
    }
    Some(dir)
}

/// What a sandbox is given for a project whose check uses a browser (`check_needs` browsers): this machine's
/// Playwright browsers and the fonts they draw with, read-only, the folder in `PLAYWRIGHT_BROWSERS_PATH`, and a folder
/// of links to its newest Chromium for the front of the `PATH`. The check's sandbox gets it, and so does the agent's,
/// so the agent can drive a page itself; neither gets more network for it than it had (the check has none; the
/// agent's browser reaches what its network list lets the agent reach).
#[derive(Default)]
pub(in crate::engine) struct BrowserParts {
    pub binds: Vec<(String, String)>,
    pub browsers: Option<String>,
    pub path_front: Option<String>,
}

impl BrowserParts {
    pub(in crate::engine) fn find(home: &Path) -> BrowserParts {
        let mut parts = BrowserParts::default();
        if let Some(browsers) = playwright_browsers() {
            let b = browsers.to_string_lossy().into_owned();
            parts.binds.push((b.clone(), b.clone()));
            parts.browsers = Some(b);
            // Its Chromium first on the PATH, as `chromium` and `chromium-browser`.
            if let Some(links) =
                newest_chromium(&browsers).and_then(|chrome| chromium_on_path(home, &chrome))
            {
                let l = links.to_string_lossy().into_owned();
                parts.binds.push((l.clone(), l.clone()));
                parts.path_front = Some(l);
            }
        }
        if std::fs::symlink_metadata("/etc/fonts").is_ok_and(|m| m.is_dir()) {
            parts.binds.push(("/etc/fonts".into(), "/etc/fonts".into()));
        }
        parts
    }

    /// `path` with the links' folder in front of it (or of the sandbox's own `PATH`), when there is one.
    pub(in crate::engine) fn path(&self, path: Option<String>) -> Option<String> {
        match &self.path_front {
            Some(front) => Some(format!(
                "{front}:{}",
                path.unwrap_or_else(|| agent::entry::FENCED_PATH.to_string())
            )),
            None => path,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_newest_playwright_chromium_is_put_first_on_the_path_by_its_usual_names() {
        let top = std::env::temp_dir().join(format!("wr-pw-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        for n in [
            "chromium-9",
            "chromium-1243",
            "chromium_headless_shell-2000",
        ] {
            let d = top.join("browsers").join(n).join("chrome-linux-arm64");
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("chrome"), "").unwrap();
        }
        let chrome = newest_chromium(&top.join("browsers")).unwrap();
        assert!(
            chrome.ends_with("chromium-1243/chrome-linux-arm64/chrome"),
            "{chrome:?}"
        );
        assert!(newest_chromium(&top.join("none")).is_none());
        let dir = chromium_on_path(&top, &chrome).unwrap();
        for name in ["chromium", "chromium-browser"] {
            assert_eq!(std::fs::read_link(dir.join(name)).unwrap(), chrome);
        }
        // Another Chromium gets a folder of its own: the first one's links stay as they are.
        let older = top.join("browsers/chromium-9/chrome-linux-arm64/chrome");
        let other = chromium_on_path(&top, &older).unwrap();
        assert_ne!(other, dir);
        assert_eq!(std::fs::read_link(other.join("chromium")).unwrap(), older);
        assert_eq!(std::fs::read_link(dir.join("chromium")).unwrap(), chrome);
        assert_eq!(
            chromium_on_path(&top, &chrome).unwrap(),
            dir,
            "the same Chromium, the same folder"
        );
        let _ = std::fs::remove_dir_all(&top);
    }
}
