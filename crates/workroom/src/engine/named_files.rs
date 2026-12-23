//! Files and folders of a project as somebody names them, in a setting or for a task: a short list of places below the
//! project's top.

use super::*;

/// The most files and folders taken.
const MAX_NAMED: usize = 40;
/// How many files or folders a task can be expected to change.
pub(super) const MAX_CHANGES: usize = 10;

/// The files and folders somebody wrote down, one a line.
pub(super) fn named(text: &str) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for raw in text.lines() {
        let p = raw.trim().trim_start_matches("./").trim_end_matches('/');
        if p.is_empty() {
            continue;
        }
        if p.contains(['*', '?']) {
            return Err(format!(
                "{p}: name each file, or the folder they are in, without * or ?"
            ));
        }
        if p.len() > 400 || fence::copy::path_refusal(p).is_some() {
            return Err(format!(
                "{p}: a file or folder is named from the project's top, such as web/ui.js or package-lock.json"
            ));
        }
        if !out.iter().any(|o| o == p) {
            out.push(p.to_string());
        }
    }
    if out.len() > MAX_NAMED {
        return Err(format!(
            "at most {MAX_NAMED} files and folders; name a folder for the files in it"
        ));
    }
    Ok(out)
}

/// The files or folders a task is expected to change, as its maker named them.
pub(super) fn expected(asked: &Value) -> R<Vec<String>> {
    let wrong = || {
        no(
            400,
            format!("changes: a list of at most {MAX_CHANGES} files or folders of the project"),
        )
    };
    if asked.is_null() {
        return Ok(Vec::new());
    }
    let mut lines = Vec::new();
    for name in asked.as_array().ok_or_else(wrong)? {
        lines.push(
            name.as_str()
                .filter(|n| !n.chars().any(char::is_control))
                .ok_or_else(wrong)?,
        );
    }
    let out = named(&lines.join("\n")).map_err(|e| no(400, format!("changes: {e}")))?;
    if out.len() > MAX_CHANGES {
        return Err(wrong());
    }
    Ok(out)
}

/// What a task's row says it is expected to change.
pub(super) fn expected_of(task: &Value) -> Vec<String> {
    task["changes"]
        .as_str()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_files_are_paths_below_the_projects_top_one_a_line() {
        assert_eq!(
            named(" web/ui.js \n\n./gen/\nweb/ui.js\na b, c.png\n").unwrap(),
            ["web/ui.js", "gen", "a b, c.png"]
        );
        let wrong = "/etc/passwd ../x a/../b .git/config a/.git/x web/*.js .";
        for wrong in wrong.split(' ') {
            assert!(named(wrong).is_err(), "{wrong}");
        }
        let many: Vec<String> = (0..=MAX_NAMED).map(|n| format!("f{n}")).collect();
        assert!(named(&many.join("\n")).is_err());
    }

    #[test]
    fn what_a_task_is_to_change_is_a_short_list_of_places_in_the_project() {
        let ok = |v: Value| expected(&v).ok();
        assert_eq!(ok(Value::Null), Some(vec![]));
        assert_eq!(
            ok(json!(["./prices/", "terms.docx", "prices"])),
            Some(vec!["prices".to_string(), "terms.docx".to_string()])
        );
        for bad in [
            json!("prices"),
            json!([1]),
            json!(["../other"]),
            json!(["/etc/passwd"]),
            json!(["a\nb"]),
            json!((0..11).map(|n| format!("{n}.txt")).collect::<Vec<_>>()),
        ] {
            assert_eq!(ok(bad.clone()), None, "{bad}");
        }
    }
}
