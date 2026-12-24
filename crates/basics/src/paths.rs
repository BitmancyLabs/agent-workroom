//! Where things are: the person's home folder, the data folder, and the files in it every part reads.

use std::path::{Path, PathBuf};

/// What is said when no data folder can be found.
pub const NO_DATA_FOLDER: &str =
    "no data folder: give --home DIR, set WORKROOM_HOME, or set home in the settings file";

/// The person's home folder, from `HOME`. An empty `HOME` is none.
pub fn user_home() -> Option<PathBuf> {
    home_from(std::env::var_os("HOME"))
}

fn home_from(var: Option<std::ffi::OsString>) -> Option<PathBuf> {
    var.filter(|h| !h.is_empty()).map(PathBuf::from)
}

/// The record of a data folder.
pub fn record_file(home: &Path) -> PathBuf {
    home.join("record").join("ledger.ndjson")
}

/// The database of a data folder, which also holds the record's anchor copy.
pub fn db_file(home: &Path) -> PathBuf {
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
}
