//! The tables that hold one table per name, in files a person wrote by hand: the text after a change, to the byte.

use super::*;

/// The file `text` after `change`. Read without the check of its keys, so a value of the wrong kind can be tried.
fn after(text: &str, change: impl FnOnce(&mut Settings)) -> String {
    let doc = text.parse().unwrap();
    let mut s = Settings { path: None, doc };
    change(&mut s);
    s.doc.to_string()
}

fn hook(project: &str) -> HookText {
    HookText {
        project: project.into(),
        ..HookText::default()
    }
}

#[test]
fn a_table_is_added_the_way_the_file_is_written() {
    for (text, then) in [
        ("", "[hooks.b]\nproject = \"/b\"\n"),
        (
            "# mine\n\n[hooks.a] # first\nproject = '/a'  # kept\n\n\n# the agents\n[agent]\nkinds = 'x'\n",
            "# mine\n\n[hooks.a] # first\nproject = '/a'  # kept\n\n[hooks.b]\nproject = \"/b\"\n\n\n# the agents\n[agent]\nkinds = 'x'\n",
        ),
        (
            "[hooks]\na.project = \"/a\" # dotted\n",
            "[hooks]\na.project = \"/a\" # dotted\n\n[hooks.b]\nproject = \"/b\"\n",
        ),
        (
            "hooks = { a = { project = \"/a\" } }\n",
            "hooks = { a = { project = \"/a\" } , b = { project = \"/b\" } }\n",
        ),
    ] {
        assert_eq!(
            after(text, |s| s.put_hook("b", Some(&hook("/b")))),
            then,
            "{text}"
        );
    }
}

#[test]
fn a_projects_setting_keeps_the_way_its_table_is_written() {
    for (text, then) in [
        (
            "[projects.\"/a\"]\norg = 'o' # ours\nagent.kind = 'x' # why\n",
            "[projects.\"/a\"]\norg = 'o' # ours\nagent.kind = 'x' # why\nagent.egress = \"h:443\"\n",
        ),
        (
            "[projects.\"/a\"]\nagent = { kind = 'x' }\n",
            "[projects.\"/a\"]\nagent = { kind = 'x' , egress = \"h:443\" }\n",
        ),
        (
            "[projects.\"/a\".agent]\n# why\nkind = 'x'\n",
            "[projects.\"/a\".agent]\n# why\nkind = 'x'\negress = \"h:443\"\n",
        ),
    ] {
        let set = after(text, |s| s.put_project("/a", "agent.egress", Some("h:443")));
        assert_eq!(set, then, "{text}");
    }
    // The last value of a group takes the group with it, and nothing else.
    let text = "[projects.\"/a\"]\norg = 'o' # ours\nagent = { kind = 'x' }\n";
    assert_eq!(
        after(text, |s| s.put_project("/a", "agent.kind", None)),
        "[projects.\"/a\"]\norg = 'o' # ours\n"
    );
}

#[test]
fn the_last_table_taken_out_leaves_no_empty_one() {
    let port = "port = 7500 # the page\n";
    for table in [
        "\n[hooks.a]\nproject = \"/a\"\n",
        "\n[hooks]\n[hooks.a]\nproject = \"/a\"\n",
        "\n[hooks]\na = { project = \"/a\" }\n",
        "hooks = { a = { project = \"/a\" } }\n",
        "hooks.a.project = \"/a\"\n",
    ] {
        let text = format!("{port}{table}");
        assert_eq!(after(&text, |s| s.put_hook("a", None)), port, "{text}");
        let text = text
            .replace("hooks", "projects")
            .replace("project =", "org =");
        let text = text.replace("a.project", "a.org");
        assert_eq!(
            after(&text, |s| s.put_project_org("a", None)),
            port,
            "{text}"
        );
    }
}

#[test]
fn taking_out_what_is_not_there_leaves_a_projects_header_and_drops_an_empty_table_of_the_others() {
    let empty = |table: &str| format!("[{table}]\n");
    assert_eq!(
        after(&empty("projects"), |s| s.put_project_org("/a", None)),
        "[projects]\n"
    );
    assert_eq!(
        after(&empty("projects"), |s| s.put_project(
            "/a",
            "agent.kind",
            None
        )),
        "[projects]\n"
    );
    assert_eq!(after(&empty("accounts"), |s| s.put_account("a", None)), "");
    assert_eq!(after(&empty("budgets"), |s| s.put_budget("a", None)), "");
    assert_eq!(after(&empty("hooks"), |s| s.put_hook("a", None)), "");
    assert_eq!(after(&empty("mcp"), |s| s.put_mcp("a", None)), "");
}

#[test]
fn only_what_is_a_number_is_written_as_one() {
    let account = AccountText {
        label: "42".into(),
        context_tokens: "4096".into(),
        ..AccountText::default()
    };
    assert_eq!(
        after("", |s| s.put_account("a", Some(&account))),
        "[accounts.a]\nlabel = \"42\"\ncontext_tokens = 4096\n"
    );
    let budget = BudgetText {
        limit: "2.5".into(),
        tz: "12".into(),
        warn_at: "80".into(),
        ..BudgetText::default()
    };
    assert_eq!(
        after("", |s| s.put_budget("a", Some(&budget))),
        "[budgets.a]\nlimit = 2.5\ntz = \"12\"\nwarn_at = 80\n"
    );
}

#[test]
fn a_value_of_the_wrong_kind_where_a_table_should_be_is_left_alone() {
    for text in [
        "hooks = \"x\" # odd\n",
        "[hooks]\na = 5 # odd\n",
        "[[hooks]]\nproject = \"/a\"\n",
    ] {
        let said = after(text, |s| {
            s.put_hook("a", Some(&hook("/b")));
            assert_eq!(s.hook_text("a"), None);
        });
        assert_eq!(said, text);
    }
    let text = "[projects.\"/a\"]\nagent = \"x\" # odd\n";
    for new in [Some("x"), None] {
        assert_eq!(
            after(text, |s| s.put_project("/a", "agent.kind", new)),
            text
        );
    }
}
