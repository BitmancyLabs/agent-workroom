//! Area: Base.
//!
//! The words of an event: what whoever reads a conversation sees of it, and what of a note the person wrote. The search of
//! what was said shows and finds by these (`find_said.rs`), and the index that makes it quick holds these
//! ([`to_index`], `said_index.rs`). A change in this file has the index made anew by itself, once.

use agent::guards::redact;
use serde_json::Value;

/// The words of an event, as whoever reads the conversation sees them: every question of a card, the answers picked, else its
/// text.
pub(super) fn words_of(kind: &str, data: &Value) -> String {
    match kind {
        // A request to use a tool is no question: its words are the tool's.
        "ask" if matches!(data["question"], Value::Null | Value::Bool(false)) => String::new(),
        "ask" => {
            let questions = data["input"]["questions"].as_array().into_iter().flatten();
            let words: Vec<&str> = questions.filter_map(|q| q["question"].as_str()).collect();
            words.join("\n")
        }
        "answer" if data["decision"] == "deny" => String::new(),
        "answer" => data["answers"].as_object().map_or(String::new(), |all| {
            let picked: Vec<&str> = all.values().filter_map(Value::as_str).collect();
            picked.join(", ")
        }),
        _ => data["text"].as_str().unwrap_or("").to_string(),
    }
}

/// The person's own words in a note: what they wrote to a step of a workflow (`flow_comment`), or with a move or a chosen
/// outcome (`move_task`, `pick_outcome`). Every other note is Workroom's.
pub(super) fn persons_note(data: &Value) -> Option<String> {
    let said = if data["comment"] == true && data["by"] == "person" {
        let text = data["text"].as_str()?;
        text.strip_prefix("You wrote: ").unwrap_or(text)
    } else {
        data["moved"]["message"].as_str()?
    };
    Some(said.to_string())
}

/// What the index holds of an event: every text a search may look at in it, whoever searches, each treated as the search
/// treats it (tokens blanked, then in lower case) so that whatever the search finds in one is in here too. Who may see
/// which of them is not asked here: the search asks that of each event itself.
pub(super) fn to_index(kind: &str, data: &Value) -> String {
    let lower = |text: String| redact(&text).to_lowercase();
    let mut all = lower(words_of(kind, data));
    if let Some(persons) = (kind == "note").then(|| persons_note(data)).flatten() {
        let persons = lower(persons);
        if !all.contains(&persons) {
            all.push('\n');
            all.push_str(&persons);
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_index_gets_every_text_a_search_looks_at_in_lower_case_and_no_token() {
        let token = format!("sk-ant-api03-{}", "Zz9_Yy8-Xx".repeat(4));
        let moved = json!({"text": "Moved to Print", "moved": {"message": format!("GRÖSSER, with {token}")}});
        let held = to_index("note", &moved);
        assert!(held.starts_with("moved to print\ngrösser, with [a key or sign-in"));
        assert!(!held.contains("zz9_yy8"), "{held}");
        let wrote =
            json!({"text": "You wrote: Shorter", "comment": true, "by": "person", "moved": null});
        assert_eq!(to_index("note", &wrote), "you wrote: shorter");
        let asked = json!({"question": "x", "input": {"questions": [{"question": "Which İ?"}, {"question": "What price?"}]}});
        assert_eq!(
            to_index("ask", &asked),
            "Which İ?\nWhat price?".to_lowercase()
        );
        assert_eq!(
            to_index("ask", &json!({"question": null, "text": "ls"})),
            ""
        );
    }
}
