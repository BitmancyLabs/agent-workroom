//! Area: Base.
//!
//! How a line that came from an agent's program is kept (`frames`): whole, but for the long texts in it.
//!
//! The lines are kept to look into a turn by hand, for a while (`tidy.rs`), and they are most of the database. Most of
//! their bytes are long texts that are somewhere else too: the whole file as it was before each edit, a file that was
//! read, all that a command printed. So a text in a line that is longer than [`LONG`] is kept by its beginning and its
//! end, with how much is left out between them said in its place. What the line is stays as it was: the same JSON with
//! the same names, numbers and short texts, so what tells lines apart by them (`repeats.rs`) reads it as before.
//!
//! Only lines from the agent's program: what Workroom sent is read back for older turns' use (`track/older.rs`), and is
//! in the turn's own row besides. A line that is not JSON is kept as it came. What a turn said is in its events, which
//! this does not touch, and nothing here is the record. A debug build that is asked to keeps the lines whole
//! (`WORKROOM_TEST_WHOLE_LINES`, `test_hooks.rs`): the flow tests look in them for what no agent may be told.

use super::*;

/// From how many bytes on a text in a kept line is long.
pub(super) const LONG: usize = 8 * 1024;
/// How many bytes of a long text are kept, half from its beginning and half from its end.
const KEPT: usize = 4 * 1024;

/// The line as it is kept. `dir` is "in" for one from the agent's program.
pub(super) fn kept(dir: &str, line: &str) -> String {
    // Most lines are short, and are not read at all.
    if dir != "in" || line.len() <= LONG {
        return line.to_string();
    }
    match serde_json::from_str::<Value>(line) {
        Ok(v) if has_long(&v) => each_text(&v, &|s| match s.len() > LONG {
            true => crate::words::clip_ends(s, KEPT),
            false => s.to_string(),
        })
        .to_string(),
        _ => line.to_string(),
    }
}

/// Whether a text anywhere in `v` is long: a line with many short ones is kept to the letter.
fn has_long(v: &Value) -> bool {
    match v {
        Value::String(s) => s.len() > LONG,
        Value::Array(a) => a.iter().any(has_long),
        Value::Object(o) => o.values().any(has_long),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_text_in_a_line_is_kept_by_its_ends_and_the_rest_of_the_line_as_it_was() {
        let file = format!("first line\n{}\nlast line", "é middle ".repeat(4000));
        let line = json!({"type": "user", "n": 7, "cost": 0.25, "tool_use_result": {"originalFile": file, "filePath": "a.txt",
            "patch": [{"lines": ["short"]}]}, "message": {"content": [{"type": "tool_result", "content": file}]}})
        .to_string();
        let kept = kept("in", &line);
        assert!(kept.len() < 3 * KEPT, "{} of {}", kept.len(), line.len());
        let v: Value = serde_json::from_str(&kept).expect("still JSON");
        for text in [
            &v["tool_use_result"]["originalFile"],
            &v["message"]["content"][0]["content"],
        ] {
            let text = text.as_str().unwrap();
            assert!(
                text.starts_with("first line\né middle") && text.ends_with("middle \nlast line"),
                "{text}"
            );
            assert!(text.contains("bytes not shown"), "{text}");
        }
        // All else is as it came.
        let mut whole: Value = serde_json::from_str(&line).unwrap();
        whole["tool_use_result"]["originalFile"] = v["tool_use_result"]["originalFile"].clone();
        whole["message"]["content"][0]["content"] = v["message"]["content"][0]["content"].clone();
        assert_eq!(v, whole);
    }

    #[test]
    fn a_line_with_no_long_text_is_kept_to_the_letter() {
        // Long as a whole, with its names in an order of its own and a number written its own way.
        let many: Vec<String> = (0..2000).map(|i| format!("word {i}")).collect();
        let line = format!(r#"{{"z": 1.50, "a": {}}}"#, json!(many));
        assert!(line.len() > LONG);
        assert_eq!(kept("in", &line), line);
        let short = json!({"text": "x".repeat(LONG)}).to_string();
        assert_eq!(kept("in", &short), short);
    }

    #[test]
    fn what_workroom_sent_and_what_is_not_json_are_kept_as_they_came() {
        let long = json!({"prompt": "p".repeat(3 * LONG)}).to_string();
        assert_eq!(kept("out", &long), long);
        let no_json = "not JSON ".repeat(2000);
        assert_eq!(kept("in", &no_json), no_json);
        // Cut off in its middle, as a line of a program that ended is.
        let cut = &long[..long.len() - 5];
        assert_eq!(kept("in", cut), cut);
    }
}
