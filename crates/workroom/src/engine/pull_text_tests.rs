//! What a pull request says: the words themselves, and with a real engine over a stand-in for GitHub.
// fits: engine/pull_text.rs

use super::*;
use crate::engine::finish_pull::tests::{again, Online};

fn words(title: &str, text: &str) -> Words {
    Words {
        title: title.into(),
        text: text.into(),
    }
}

#[test]
fn words_that_would_do_harm_online_are_refused_and_others_stay_as_they_are() {
    let why = |title: &str, text: &str| may_say(title, text).unwrap_err();
    for (title, text, said) in [
        ("", "x", "needs a title"),
        ("two\nlines", "x", "one line"),
        ("a\u{202e}b", "x", "one line"),
        ("a\u{e0041}", "x", "one line"),
        ("Fix it [Skip CI]", "x", "[skip ci] in the title"),
        ("a", "b \u{2066}c", "U+2066"),
        ("a", "b\u{1b}[31m", "U+001B"),
        ("a", "hi \u{e0041}\u{e0042}", "U+E0041"),
    ] {
        let why = why(title, text);
        assert!(why.contains(said), "{title:?}: {why}");
    }
    assert!(why(&"a".repeat(201), "").contains("longer than 200"));
    assert!(why("a", &"b".repeat(20_001)).contains("longer than 20000"));
    let key = format!("ghp_{}", ["a1B2", "c3D4", "e5F6"].concat().repeat(3));
    let said = why("a", &format!("see\n{key}"));
    assert!(said.contains("a password or a key"));
    assert!(!said.contains(&key), "the refusal says the key again");
    // A family, a Persian word with its joiner, the flag of Scotland, a table.
    let fine = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467} \u{645}\u{6cc}\u{200c}\u{62e}\u{648}\u{627}\u{647}\u{645} \
                \u{1f3f4}\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f}\n| a\t| b |";
    assert_eq!(may_say(" Plan ", fine).unwrap(), words("Plan", fine));
    assert_eq!(may_say("a", "one\r\ntwo\r\n").unwrap().text, "one\ntwo");
    // [skip ci] in the text keeps nothing of the pull request from running.
    assert!(may_say("a", "[skip ci]").is_ok());
}

#[test]
fn what_the_words_do_online_is_said() {
    let does = |title: &str, text: &str| does(&words(title, text));
    assert_eq!(
        does(
            "Plan",
            "It closes the door. Mail ann@example.invalid, see #12."
        ),
        [""; 0]
    );
    assert_eq!(
        does(
            "Plan (fixes #3)",
            "Closes #12, resolves: acme/other#5.\nFIXED https://github.com/acme/widget/issues/7\n\
             Thanks @ann and @acme/people, @ann!\n<!-- a --> <!-- b -->"
        ),
        [
            "Closes #3, #12, acme/other#5, https://github.com/acme/widget/issues/7 when it is merged.",
            "Tells @ann, @acme/people, and starts a program there that listens to that name.",
            "Has 2 comments that GitHub does not show.",
        ]
    );
    // Code is not read there. What is never closed is no code.
    assert_eq!(
        does("a", "`@ann` and ``closes #1``\n```\n@bob\ncloses #2\n```"),
        [""; 0]
    );
    assert_eq!(does("a", "`@ann\n```\n@bob").len(), 1);
    // Also where it is written another way.
    assert_eq!(
        does("a", "**Closes** #1, GH-2 [skip ci]"),
        [
            "Closes #1 when it is merged.",
            "Has [skip ci]: where a merge takes this text along, no checks run for it.",
        ]
    );
}

#[test]
fn names_in_an_agents_words_are_marked_as_code() {
    for (was, is) in [
        ("@claude do it", "`@claude` do it"),
        ("(@acme/people) and `@ann`", "(`@acme/people`) and `@ann`"),
        (
            "ann@example.invalid, @, é @bob.",
            "ann@example.invalid, @, é `@bob`.",
        ),
        ("```\n@ann\n```\n@bob", "```\n@ann\n```\n`@bob`"),
        (r"\@ann", "`@ann`"),
        ("`a\nb` @ann `c`", "`a\nb` `@ann` `c`"),
        ("```\na\n```js\n```\n@ann", "```\na\n```js\n```\n`@ann`"),
        ("    ```\n@ann\n    ```", "    ```\n`@ann`\n    ```"),
    ] {
        assert_eq!(names_marked(was).unwrap(), is);
    }
    // A mark that would pair with another one, and a sign written by its number.
    for was in ["a `b @ann", "&#64;ann"] {
        assert!(names_marked(was).is_err(), "{was}");
    }
}

impl Online {
    fn head(&self, id: i64) -> String {
        worktree::head(&self.wt(id)).unwrap()
    }

    /// The person's Finish with these words in its request.
    fn finish_with(&self, id: i64, says: Value) -> R<Value> {
        let e = &self.p.e;
        let says = e.pull_words_of(id, &json!({ "says": says }))?;
        e.merge(id, Some(&self.head(id)), None, &says)?;
        self.p.wait("it was sent or left", || {
            e.finish_row(id).is_none_or(|r| r["state"] == "left")
        });
        Ok(self.p.view(id))
    }

    fn asks(&self, id: i64) -> Value {
        let task = self.p.e.row("tasks", id).unwrap();
        let project = self.p.e.row("projects", self.p.project).unwrap();
        self.p.e.finish_online_ask(&task, &project)["says"].clone()
    }

    /// The agent's call, in a turn that is over then and committed nothing.
    fn drafts(&self, id: i64, title: &str, text: &str) -> R<String> {
        let e = &self.p.e;
        let turn = self.turn(id, "running", "");
        let given = e.pull_text_for(id).is_some();
        let said = e.pull_text_call(id, turn, &json!({"title": title, "text": text}));
        assert_eq!(given, said.is_ok(), "it is offered where it works");
        let over = "UPDATE turns SET state = 'done' WHERE id = ?1";
        e.db(|c| db::exec(c, over, params![turn])).unwrap();
        said
    }

    fn turn(&self, id: i64, state: &str, commit: &str) -> i64 {
        let sql = "INSERT INTO turns (session_id, prompt, state, commit_sha, started_ts) \
                   SELECT MAX(id), 'x', ?2, ?3, 1 FROM sessions WHERE task_id = ?1";
        let turn = self
            .p
            .e
            .db(|c| db::insert(c, sql, params![id, state, commit]));
        turn.unwrap()
    }
}

#[test]
fn what_the_person_pressed_finish_on_is_what_is_sent() {
    let o = Online::on("pt-press");
    let t = o.p.task("a.txt", "two\n");
    let ask = o.asks(t);
    assert_eq!((&ask["title"], &ask["by"]), (&json!("t"), &json!("")));
    o.drafts(t, "Count twice", "Asks @ann.").unwrap();
    let ask = o.asks(t);
    assert_eq!(
        (&ask["title"], &ask["text"], &ask["by"], &ask["does"]),
        (
            &json!("Count twice"),
            &json!("Asks `@ann`."),
            &json!("agent"),
            &json!([])
        )
    );
    // The draft changed after it was shown: nothing is sent.
    let shown = json!({"draft": ask["draft"]});
    o.drafts(t, "Count thrice", "Why: once was wrong.").unwrap();
    // A call that gives no text, or gives it under another name, leaves the draft as it is.
    let unnamed = json!({"title": "Count", "body": "New"});
    let turn = o.turn(t, "running", "");
    let said = o.p.e.pull_text_call(t, turn, &unnamed).unwrap_err();
    assert!(said.text.starts_with("text:"), "{}", said.text);
    let over = "UPDATE turns SET state = 'done' WHERE id = ?1";
    o.p.e.db(|c| db::exec(c, over, params![turn])).unwrap();
    let no = o.finish_with(t, shown).unwrap_err();
    assert_eq!((no.status, o.pulls().len()), (409, 0));
    let shown = json!({"draft": o.asks(t)["draft"]});
    o.finish_with(t, shown).unwrap();
    let pull = &o.pulls()[0];
    assert_eq!(
        (&pull["title"], &pull["body"]),
        (&json!("Count thrice"), &json!("Why: once was wrong."))
    );
    let sent = text_of(&o.row(t), "sent");
    assert_eq!(
        worktree::subject_of(&o.folder(), &sent).unwrap(),
        "Count thrice"
    );
    // One that is open keeps its words, and nobody is asked for others.
    assert!(o.asks(t).is_null());
    assert_eq!(o.drafts(t, "Other", "x").unwrap_err().status, 404);
}

fn text_of(row: &Value, key: &str) -> String {
    row[key].as_str().unwrap_or("").to_string()
}

#[test]
fn a_finish_without_words_sends_no_draft_that_nobody_was_shown() {
    let o = Online::on("pt-none");
    let t = o.p.task("a.txt", "two\n");
    o.drafts(t, "Mine", "Unseen").unwrap();
    o.finish(t);
    let pull = &o.pulls()[0];
    assert_eq!(pull["title"], "t");
    assert_eq!(pull["body"], format!("Finished in Workroom, item T{t}."));
}

#[test]
fn words_that_nobody_wrote_say_of_who_sent_them_only_what_is_known() {
    let person = ": a person read this change there and sent it";
    let program = ": a program sent this change for the person whose Workroom it is";
    for (said, who) in [
        ("", person),
        ("person", person),
        ("script", program),
        ("name:ada", program),
        ("somebody", ""),
    ] {
        let text = plain(&json!({"id": 5, "title": "t"}), Sender::of(said)).text;
        assert_eq!(text, format!("Finished in Workroom, item T5{who}."));
    }
}

#[test]
fn a_program_sends_the_words_it_was_shown_and_they_name_no_reader() {
    let o = Online::on("pt-program");
    let t = o.p.task("a.txt", "two\n");
    let program = Sender::of("name:ada");
    let shown = program.asks(|| o.asks(t));
    assert_eq!(Sender::now(), Sender::Unknown, "it is put back");
    // What a person is shown says something else, so the program's Finish does not go by it.
    let persons = json!({"draft": Sender::Person.asks(|| o.asks(t))["draft"]});
    let no = program.asks(|| o.finish_with(t, persons)).unwrap_err();
    assert_eq!((no.status, o.pulls().len()), (409, 0));
    let draft = json!({"draft": shown["draft"]});
    program.asks(|| o.finish_with(t, draft)).unwrap();
    let pull = &o.pulls()[0];
    assert_eq!(pull["body"], shown["text"]);
    let body = text_of(pull, "body");
    assert!(body.contains("a program sent this change"), "{body}");
    assert!(!body.contains("a person read"), "{body}");
    assert!(o.p.e.pull_draft(t).is_none(), "kept as if it wrote them");
}

#[test]
fn a_title_of_somebodys_own_does_not_keep_the_sentence_for_the_next_sender() {
    let o = Online::on("pt-title");
    let t = o.p.task("a.txt", "two\n");
    o.there(&["push", "a.txt", "three"]);
    let text = Sender::Person.asks(|| o.asks(t))["text"].clone();
    let says = json!({"title": "My title", "text": text});
    let place = Sender::Person.asks(|| o.finish_with(t, says)).unwrap();
    assert_eq!(place["state"], "left", "{place}");
    let sent = Sender::Program.asks(|| {
        let draft = json!({"says": {"draft": o.asks(t)["draft"]}});
        Words::of(&o.p.e.pull_words_of(t, &draft).unwrap()).unwrap()
    });
    assert_eq!(sent.title, "My title");
    assert!(sent.text.contains("a program sent this"), "{}", sent.text);
    assert_eq!(Sender::Person.asks(|| o.asks(t))["text"], text);
}

#[test]
fn what_the_person_wrote_is_kept_for_the_next_time_and_no_agent_changes_it() {
    let o = Online::on("pt-kept");
    let t = o.p.task("a.txt", "two\n");
    // Somebody changed the same line online: it comes back, to be combined.
    o.there(&["push", "a.txt", "three"]);
    let place = o
        .finish_with(t, json!({"title": "My title", "text": "My text"}))
        .unwrap();
    assert_eq!(
        (&place["state"], o.pulls().len()),
        (&json!("left"), 0),
        "{place}"
    );
    let said = o.drafts(t, "Its title", "Its text").unwrap();
    assert!(
        said.contains("wrote the title and the text themselves"),
        "{said}"
    );
    let ask = o.asks(t);
    assert_eq!(
        (&ask["title"], &ask["by"], &ask["old"]),
        (&json!("My title"), &json!("person"), &json!(false))
    );
    o.turn(t, "done", "");
    assert_eq!(o.asks(t)["old"], false, "that turn changed nothing");
    o.turn(t, "done", "abc");
    assert_eq!(o.asks(t)["old"], true);
}

#[test]
fn the_repositorys_template_is_offered_and_named_to_the_agent_where_nobody_wrote_words() {
    let o = Online::on("pt-template");
    let t = o.p.task("a.txt", "two\n");
    assert!(o.p.e.pull_text_for(t).is_none(), "no turn of its runs");
    o.turn(t, "running", "");
    assert_eq!(o.p.e.pull_text_for(t).as_deref(), Some(""));
    assert!(o.asks(t)["template"].is_null());
    std::fs::create_dir_all(o.wt(t).join("docs")).unwrap();
    o.p.works(t, "docs/Pull_Request_Template.md", "## Why\r\n\n## How\n");
    assert_eq!(o.asks(t)["template"], "## Why\n\n## How");
    let at = o.p.e.pull_text_for(t).unwrap();
    assert_eq!(at, "docs/Pull_Request_Template.md");
    let told = tool(&at)["description"].to_string();
    assert!(
        told.contains("docs/Pull_Request_Template.md: read it"),
        "{told}"
    );
    o.drafts(t, "a", "## Why\nx").unwrap();
    assert!(o.asks(t)["template"].is_null());
    // No tool where the work goes into the project here.
    o.p.e
        .set_finish_by(o.p.project, &json!({"online": false}))
        .unwrap();
    assert!(o.p.e.pull_text_for(t).is_none());
}

#[test]
fn finished_again_with_other_words_after_a_stop_it_goes_with_those() {
    for (at, title) in [("online-kept", "New"), ("online-opened", "Old")] {
        let o = Online::on(&format!("pt-cut-{at}"));
        let t = o.p.task("a.txt", "two\n");
        let says = |title: &str| words(title, "x").kept();
        o.p.held(|| {
            o.p.e
                .merge(t, Some(&o.head(t)), None, &says("Old"))
                .unwrap();
        });
        o.p.cut(at, || o.p.walk());
        assert_eq!(o.row(t)["state"], "sending");
        o.p.set(
            "UPDATE finish_line SET state = 'left' WHERE task_id = ?1",
            t,
        );
        let o = again(o);
        o.p.e
            .merge(t, Some(&o.head(t)), None, &says("New"))
            .unwrap();
        o.p.wait("it is sent", || o.row(t)["state"] == "open");
        assert_eq!(o.pulls().len(), 1);
        assert_eq!(o.pulls()[0]["title"], title, "{at}");
        let sent = text_of(&o.row(t), "sent");
        assert_eq!(
            worktree::subject_of(&o.folder(), &sent).unwrap(),
            title,
            "{at}"
        );
        // The note comes a moment after the row says that it is open.
        o.p.wait("the note", || {
            o.said(t).contains("Sent online as pull request")
        });
        let said = o.said(t).contains("keeps its title and text");
        assert_eq!(said, at == "online-opened", "{at}");
    }
}
