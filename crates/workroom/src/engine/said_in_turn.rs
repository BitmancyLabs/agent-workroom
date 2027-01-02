//! Area: Turns.
//!
//! What the person says while a turn runs, kept where that turn is cut: a message that went into it, and their answer to what
//! its agent asked.
//!
//! None of it is kept a second time while the turn runs: it is read from the conversation and the answered requests as the
//! turn is cut, and goes with the start again of that turn (`composer::Extra::heard`), each with the conversations that have
//! it (`known`). A step's turn that is dropped gives it back to the item (`actions::said_goes_back`). One that goes on is
//! told what its conversation does not have, behind its request ([`tell_again`]).

use base64ct::{Base64, Encoding};

use super::composer::Extra;
use super::*;

/// The turn that begins with `request` in this conversation (empty for a new one) is told what the person said in it before
/// it was cut, where the conversation does not have that. Not behind a command of the agent's own, which would take it as its.
pub(super) fn tell_again(extra: &mut Extra, request: &str, conversation: &str) {
    let here = json!(conversation);
    let has = |w: &Value| w["known"].as_array().is_some_and(|k| k.contains(&here));
    let new = extra.heard.iter();
    let new = new.filter(|w| conversation.is_empty() || !has(w));
    let new = new.filter_map(actions::comment_of);
    let new = new.reduce(actions::said_since);
    let Some((text, mut with)) = new.filter(|_| !rest::is_agent_command(request)) else {
        return;
    };
    // A start again after its model server was off may have them from the one before.
    with.images.retain(|f| !extra.images.contains(f));
    with.files.retain(|f| !extra.files.contains(f));
    let there = extra.docs.iter().map(|d| (d.name.clone(), d.size));
    let there: Vec<_> = there.collect();
    with.docs
        .retain(|d| !there.contains(&(d.name.clone(), d.size)));
    extra.add(with);
    extra.told_again = format!("\n\n{}\n\nThe person wrote:\n\n{text}", actions::READ);
}

impl Engine {
    /// What goes with the start again of a turn that a pause or a restart cut.
    pub(super) fn ask_and_heard(&self, task_id: i64, turn: i64) -> Extra {
        let mut extra = self.ask_of(task_id, turn);
        self.hear(task_id, turn, &mut extra.heard);
        extra
    }

    /// The turn that a limit or its model server cut, with what was said in it.
    pub(super) fn with_words_of_turn(&self, ctx: &TurnCtx) -> TurnCtx {
        let mut ctx = ctx.clone();
        self.hear(ctx.task_id, ctx.turn_id, &mut ctx.extra.heard);
        ctx
    }

    /// Behind what the turn carried from before, what was said in it: its conversation has all of that, once it has a name.
    fn hear(&self, task_id: i64, turn: i64, heard: &mut Vec<Value>) {
        match self.words_in_turn(task_id, turn) {
            Ok(said) => heard.extend(said),
            Err(e) => eprintln!("workroom: what the person said in turn {turn} of task {task_id} could not be read: {}", e.text),
        }
        let sql = "SELECT s.agent_session AS name FROM turns t JOIN sessions s ON s.id = t.session_id WHERE t.id = ?1";
        let row = self.db(|c| db::one(c, sql, params![turn])).ok().flatten();
        let name = row.unwrap_or_default()["name"].clone();
        for known in heard.iter_mut().filter_map(|w| w["known"].as_array_mut()) {
            known.push(name.clone());
        }
    }

    /// The person's messages that went into the turn, their answers, and their words with a no, in the order they said them.
    fn words_in_turn(&self, task_id: i64, turn: i64) -> R<Vec<Value>> {
        // An ACP agent hears no words with a no: those are the person's next message, or went into the turn as a steered one
        // (`Engine::refusal_note_next`), which the first half of the query has.
        let sql = "SELECT id AS at, 0 AS n, data, '' AS tool, '' AS input FROM events WHERE task_id = ?1 AND kind = 'prompt' \
               AND json_extract(data, '$.turn') = ?2 AND json_extract(data, '$.steered') AND json_extract(data, '$.by') = 'person' \
             UNION ALL SELECT IFNULL((SELECT e.id FROM events e WHERE e.task_id = ?1 AND e.kind = 'answer' \
               AND json_extract(e.data, '$.permission_id') = p.id), 9223372036854775807), p.id, p.answer, p.tool, p.input \
             FROM permissions p WHERE p.turn_id = ?2 AND (p.state = 'allowed' OR p.state = 'denied' AND p.tool NOT LIKE 'acp:%') \
             ORDER BY at, n";
        let mut said = Vec::new();
        for row in self.db(|c| db::rows(c, sql, params![task_id, turn]))? {
            let word = |k: &str| row[k].as_str().unwrap_or("");
            let read = |k: &str| serde_json::from_str::<Value>(word(k)).unwrap_or_default();
            let (data, mut with) = (read("data"), json!({}));
            let no = data["message"].as_str().filter(|m| !m.is_empty());
            let text = if row["n"] == 0 {
                self.message_again(task_id, &data, &mut with)?
            } else if let Some(no) = no.filter(|_| data["decision"] == "deny") {
                let asked = summarize(word("tool"), &read("input"));
                let asked = crate::marks::in_header(&asked, "");
                format!("The person said no to \"{asked}\": {no}")
            } else {
                find_said::answers_told(&data)
            };
            if !text.is_empty() {
                said.push(json!({"text": text, "extra": with.to_string(), "known": []}));
            }
        }
        Ok(said)
    }

    /// A message as its event `data` shows it. Its files go in `with`, a stored `extra`, as the item keeps them. Of one that
    /// the item does not have, or that could be one of several, the words say the name.
    fn message_again(&self, task_id: i64, data: &Value, with: &mut Value) -> R<String> {
        let mut text = data["text"].as_str().unwrap_or("").to_string();
        *with = json!({"marks": data["marks"], "images": [], "files": [], "docs": []});
        for file in data["attachments"].as_array().into_iter().flatten() {
            let mut kept = self.kept_for(task_id, file)?;
            kept.dedup_by(|a, b| a.1 == b.1);
            let [(_, bytes)] = &kept[..] else {
                let name = file["name"].as_str().unwrap_or("");
                text +=
                    &format!("\n\n(The file {name} that went with this can't be found any more.)");
                continue;
            };
            let mut file = file.clone();
            let picture = file["type"].as_str().unwrap_or("").starts_with("image/");
            // What went inside the message has no place in the folder that the message names.
            let inside = file["path"].is_null() && file["not_saved"].is_null();
            let list = match (inside, picture) {
                (true, true) => "images",
                (true, false) => "files",
                _ => "docs",
            };
            if list == "files" {
                let words = Base64::decode_vec(bytes).unwrap_or_default();
                file["text"] = json!(String::from_utf8_lossy(&words));
            }
            file["data"] = json!(bytes);
            file["of_item"] = json!(true);
            with[list]
                .as_array_mut()
                .into_iter()
                .for_each(|l| l.push(file.clone()));
        }
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tests::engine_in;
    use testdir::TestDir;

    fn prompt(e: &Engine, data: Value) {
        let sql = "INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (1, 1, 1, 'prompt', ?1)";
        e.db(|c| db::exec(c, sql, params![data.to_string()]))
            .unwrap();
    }

    /// A request of turn 7, answered so; the answer is an event of its own, as `answered`.
    fn request(e: &Engine, tool: &str, input: Value, state: &str, answer: Value) {
        e.db(|c| {
            let sql = "INSERT INTO permissions (session_id, task_id, turn_id, request_id, tool, input, state, answer, asked_ts) \
                       VALUES (1, 1, 7, 'r', ?1, ?2, ?3, ?4, 1)";
            let id = db::insert(c, sql, params![tool, input.to_string(), state, answer.to_string()])?;
            let sql = "INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (1, 1, 1, 'answer', ?1)";
            db::exec(c, sql, params![json!({"permission_id": id}).to_string()])
        })
        .unwrap();
    }

    fn words(e: &Engine) -> Vec<String> {
        let all = e.words_in_turn(1, 7).unwrap();
        let text = |w: &Value| w["text"].as_str().unwrap().to_string();
        all.iter().map(text).collect()
    }

    /// Each is told once, as what it was said as: the words of a no that go as a message of their own, into this turn or after
    /// it, are not told as a no too.
    #[test]
    fn what_the_person_said_in_a_turn_is_read_in_order_and_nothing_else_is() {
        let dir = TestDir::new("wr", "said-in-turn");
        let e = engine_in(&dir, "");
        let into =
            |text: &str, by: &str| json!({"text": text, "by": by, "turn": 7, "steered": true});
        prompt(
            &e,
            json!({"text": "the turn's own", "by": "person", "turn": 7}),
        );
        prompt(&e, into("two coats", "person"));
        prompt(&e, into("an agent's", "a"));
        let run = |what: &str| json!({"command": what});
        let no = |why: &str| json!({"decision": "deny", "message": why});
        request(&e, "Bash", run("ls\n\"x\""), "denied", no("not that one"));
        request(&e, "Bash", run("pwd"), "denied", no(""));
        request(
            &e,
            "Bash",
            run("id"),
            "allowed",
            json!({"decision": "allow"}),
        );
        request(&e, "acp:execute", run("rm"), "denied", no("leave it"));
        let text = "About the request I said no to (rm): leave it";
        prompt(&e, into(text, "person"));
        let answer = json!({"decision": "allow", "answers": {"Which?": "teal"}});
        request(&e, "AskUserQuestion", json!({}), "allowed", answer);
        request(&e, "AskUserQuestion", json!({}), "asked", json!({}));
        prompt(
            &e,
            json!({"text": "another turn's", "by": "person", "turn": 8, "steered": true}),
        );
        let told = [
            "two coats",
            "The person said no to \"ls 'x'\": not that one",
            text,
            "Asked \"Which?\", the person answered: teal",
        ];
        assert_eq!(words(&e), told);
    }

    #[test]
    fn a_message_has_its_files_and_names_one_that_is_gone_or_could_be_either() {
        let dir = TestDir::new("wr", "said-files");
        let e = engine_in(&dir, "");
        let keep = |name: &str, data: &str| {
            let sql = "INSERT INTO item_files (task_id, name, data) VALUES (1, ?1, ?2)";
            e.db(|c| db::exec(c, sql, params![name, data])).unwrap();
        };
        keep("a.png", "AAAA");
        keep("n.txt", "aGk=");
        keep("doc-2.pdf", "BBBB");
        keep("two.txt", "aGk=");
        keep("two-2.txt", "aG8=");
        let inside =
            |name: &str, kind: &str, size: u64| json!({"name": name, "type": kind, "size": size});
        let mut doc = inside("doc.pdf", "application/pdf", 3);
        doc["path"] = json!(".workroom/attachments/doc-2.pdf");
        let files = json!([
            inside("a.png", "image/png", 3),
            inside("n.txt", "text/plain", 2),
            doc,
            inside("two.txt", "text/plain", 2),
            inside("gone.txt", "text/plain", 2)
        ]);
        prompt(
            &e,
            json!({"text": "look", "by": "person", "turn": 7, "steered": true, "attachments": files}),
        );
        let said = e.words_in_turn(1, 7).unwrap();
        let (text, with) = actions::comment_of(&said[0]).unwrap();
        let gone = |name: &str| {
            format!("\n\n(The file {name} that went with this can't be found any more.)")
        };
        assert_eq!(text, format!("look{}{}", gone("two.txt"), gone("gone.txt")));
        assert_eq!(
            with.images,
            [("image/png".into(), "AAAA".into(), "a.png".into())]
        );
        assert_eq!(with.files, [("n.txt".into(), "hi".into())]);
        let doc = &with.docs[..];
        assert!(
            doc.len() == 1 && doc[0].name == "doc.pdf" && doc[0].data == "BBBB" && doc[0].of_item
        );
    }

    /// Kept and read again on the way, and a conversation that has the words is not told them, whichever it was.
    #[test]
    fn a_turn_is_told_what_its_conversation_has_not_heard() {
        let word = |text: &str, known: &[&str]| json!({"text": text, "extra": json!({"files": [{"name": "f", "text": "x"}]}).to_string(), "known": known});
        let kept = Extra {
            heard: vec![word("word one", &["A", "B"]), word("word two", &["B"])],
            ..Extra::default()
        };
        let told = |request: &str, conversation: &str| {
            let mut extra = Extra::from_stored(&kept.stored_whole());
            tell_again(&mut extra, request, conversation);
            let text = extra.text_after(request, false);
            let words = ["go on", "word one", "word two"].map(|w| text.matches(w).count());
            assert!(text.starts_with(request) && extra.heard == kept.heard);
            (words, extra.files.len())
        };
        assert_eq!(told("go on", "B"), ([1, 0, 0], 0));
        assert_eq!(told("go on", "A"), ([1, 0, 1], 1));
        assert_eq!(told("go on", ""), ([1, 1, 1], 2));
        assert_eq!(told("go on", "C"), ([1, 1, 1], 2));
        assert_eq!(told("/compact", ""), ([0, 0, 0], 0));
    }
}
