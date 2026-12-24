//! The named tables: accounts, budgets and tools, read, checked and written.

use super::*;

#[test]
fn accounts_are_tables_of_the_file_each_checked() {
    let me = accounts_home("read");
    let data = me.join("data");
    let read =
        |text: &str| from(text).and_then(|s| accounts_of(&s, Some(&me), &data, &[me.join("site")]));
    let got = read(
        "[accounts.work]\nkind = \"claude\"\nlabel = \"Work plan\"\nlogin_dir = \"~/logins/work\"\n\n\
         [accounts.team]\nkind = \"copilot\"\nlogin_dir = \"~/logins/team\"\nprogram = \"/opt/copilot\"\n\n\
         [accounts.agy-main]\nkind = \"antigravity\"\n",
    )
    .unwrap();
    assert_eq!(
        got.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
        ["work", "team", "agy-main"]
    );
    assert_eq!(
        (got[0].kind, got[0].name(), got[0].login_file()),
        (
            AgentKind::Claude,
            "Work plan".to_string(),
            Some(me.join("logins/work/.credentials.json"))
        )
    );
    assert_eq!(got[1].program.as_deref(), Some("/opt/copilot"));
    assert_eq!(
        got[1].login_file(),
        Some(me.join("logins/team/config.json"))
    );
    assert_eq!(
        (got[2].login_dir.clone(), got[2].login_file()),
        (None, None)
    );
    assert_eq!(read("port = 7500\n").unwrap(), vec![]);
    let full = me.join("logins/work");
    let full = full.to_str().unwrap();
    for (text, why) in [
        ("accounts = \"work\"\n".to_string(), "a table of accounts"),
        ("[accounts]\nwork = \"claude\"\n".into(), "must be a table"),
        ("[accounts.Work]\nkind = \"claude\"\n".into(), "lower-case"),
        (
            "[accounts.claude]\nkind = \"claude\"\n".into(),
            "default login",
        ),
        (
            "[accounts.work]\nkind = \"claude\"\nreach = \"x\"\n".into(),
            "not something an account has",
        ),
        (
            "[accounts.work]\nkind = \"claude\"\ntoken = \"x\"\n".into(),
            "never written in the settings file",
        ),
        (
            "[accounts.work]\nkind = \"claude\"\nlogin_dir = 7\n".into(),
            "string in quotes",
        ),
        ("[accounts.work]\nlabel = \"x\"\n".into(), "needs its kind"),
        (
            "[accounts.work]\nkind = \"gemini\"\n".into(),
            "kind is one of",
        ),
        (
            "[accounts.agy]\nkind = \"antigravity\"\nlogin_dir = \"~/logins/agy\"\n".into(),
            "one login of this machine",
        ),
        (
            "[accounts.other]\nkind = \"acp\"\n".into(),
            "needs its program",
        ),
        (
            "[accounts.other]\nkind = \"acp\"\nprogram = \"/opt/a\"\nlogin_dir = \"~/logins/a\"\n"
                .into(),
            "has no login_dir",
        ),
        (
            "[accounts.work]\nkind = \"claude\"\nlogin_dir = \"/etc/claude\"\n".into(),
            "inside your home",
        ),
        (
            "[accounts.work]\nkind = \"claude\"\nlogin_dir = \"logins/work\"\n".into(),
            "absolute path",
        ),
        (
            "[accounts.work]\nkind = \"claude\"\nlogin_dir = \"~/data/logins\"\n".into(),
            "data folder",
        ),
        (
            "[accounts.work]\nkind = \"claude\"\nlogin_dir = \"~/site/.login\"\n".into(),
            "the project",
        ),
        (
            "[accounts.work]\nkind = \"claude\"\nlogin_dir = \"~/.claude\"\n".into(),
            "default folder",
        ),
        (
            format!(
                "[accounts.work]\nkind = \"claude\"\nlogin_dir = \"~/logins/work\"\n\n\
                 [accounts.again]\nkind = \"claude\"\nlogin_dir = \"{full}\"\n"
            ),
            "the same login as the account work",
        ),
        (
            format!(
                "[accounts.work]\nkind = \"claude\"\nlabel = \"{}\"\n",
                "x".repeat(61)
            ),
            "at most 60",
        ),
    ] {
        let said = read(&text).unwrap_err();
        assert!(said.contains(why), "{text:?}: {said}");
    }
    // A project with settings of its own in the file counts as a project, with none handed in.
    let s = from(&format!(
        "[projects.\"{}\"]\nrules.commands = \"allow\"\n\n[accounts.work]\nkind = \"claude\"\nlogin_dir = \"~/site/x\"\n",
        me.join("site").display()
    ))
    .unwrap();
    assert!(accounts_of(&s, Some(&me), &data, &[])
        .unwrap_err()
        .contains("the project"));
    std::fs::remove_dir_all(me).unwrap();
}

#[test]
fn budgets_are_tables_of_the_file_each_checked_and_written_with_numbers_as_numbers() {
    let s = from(
        "[budgets.month]\nscope = \"account:claude\"\nmeasure = \"usd\"\nlimit = 12.5\nperiod = \"month\"\n\n\
         [budgets.each]\nscope = \"item\"\nmeasure = \"turns\"\nlimit = \"30\"\nperiod = \"total\"\nwarn_at = 90\n",
    )
    .unwrap();
    let all = s.budgets().unwrap();
    assert_eq!(s.budget_ids(), ["month", "each"]);
    assert_eq!(
        (all[0].limit, all[0].warn_at, all[1].limit, all[1].warn_at),
        (12.5, 80, 30.0, 90)
    );
    // A budget that cannot be read refuses the whole file: a mistyped limit is not no limit.
    for (text, why) in [
        ("budgets = \"month\"\n", "a table of budgets"),
        ("[budgets]\nmonth = 5\n", "must be a table"),
        ("[budgets.m]\nscope = \"item\"\nmeasure = \"usd\"\nlimit = 1\nperiod = \"day\"\ncap = 3\n", "not something a budget has"),
        ("[budgets.m]\nscope = \"item\"\nmeasure = \"usd\"\nlimit = true\nperiod = \"day\"\n", "a string in quotes or a number"),
        ("[budgets.m]\nscope = \"item\"\nmeasure = \"usd\"\nlimit = \"plenty\"\nperiod = \"day\"\n", "above 0"),
        ("[budgets.m]\nscope = \"item\"\nmeasure = \"usd\"\nperiod = \"day\"\n", "needs its limit"),
        ("[budgets.m]\nscope = \"everything\"\nmeasure = \"usd\"\nlimit = 1\nperiod = \"day\"\n", "scope is"),
        ("[budgets.M]\nscope = \"item\"\nmeasure = \"usd\"\nlimit = 1\nperiod = \"day\"\n", "lower-case"),
    ] {
        let got = from(text).unwrap_err();
        assert!(got.contains(why), "{text}: {got}");
    }
    // Written, changed and taken out, with the rest of the file kept.
    let mut s = from("# mine\nport = 7500\n").unwrap();
    let text = |limit: &str, warn: &str| BudgetText {
        scope: "org:default".into(),
        measure: "usd".into(),
        limit: limit.into(),
        period: "week".into(),
        tz: "UTC".into(),
        warn_at: warn.into(),
    };
    s.put_budget("week", Some(&text("5", "")));
    assert_eq!(
        s.doc.to_string(),
        "# mine\nport = 7500\n\n[budgets.week]\nscope = \"org:default\"\nmeasure = \"usd\"\nlimit = 5\nperiod = \"week\"\ntz = \"UTC\"\n"
    );
    s.put_budget("week", Some(&text("7.5", "90")));
    let written = s.doc.to_string();
    assert!(
        written.contains("limit = 7.5\n") && written.contains("warn_at = 90\n"),
        "{written}"
    );
    assert_eq!(s.budget_text("week"), Some(text("7.5", "90")));
    assert!(check_doc(&s.doc, Path::new("x")).is_ok());
    s.put_budget("week", None);
    assert_eq!(s.doc.to_string(), "# mine\nport = 7500\n");
}

#[test]
fn tools_are_tables_of_the_file_each_checked() {
    let home = accounts_home("mcp");
    let data = home.join("data");
    let kept = vec![home.join("logins/work")];
    let read = |text: &str| from(text).and_then(|s| mcp_of(&s, Some(&home), &data, &kept));
    let both = read(
        "[mcp.docs]\ncommand = \"/opt/mcp/docs-server\"\nargs = [\"--root\", \"/srv/docs\"]\nenv = { DOCS_LANG = \"en\" }\n\n\
         [mcp.search]\nurl = \"https://mcp.example.com/mcp\"\n",
    )
    .unwrap();
    assert_eq!(
        both.iter()
            .map(|m| (m.id.as_str(), m.kind()))
            .collect::<Vec<_>>(),
        [("docs", "stdio"), ("search", "http")]
    );
    assert_eq!(both[1].place(), Some(("mcp.example.com".to_string(), 443)));
    assert_eq!(
        read("port = 7500\n").unwrap(),
        vec![],
        "no table is no tools"
    );
    // The shape of a table: the file is refused whole, as for any key this program does not know.
    for (text, why) in [
        ("mcp = \"docs\"\n", "is a table of tools"),
        (
            "[mcp]\ndocs = \"x\"\n",
            "must be a table with name, command, args, env, url, agents",
        ),
        ("[mcp.Docs]\ncommand = \"/opt/x\"\n", "not a tool's id"),
        (
            "[mcp.workspace]\ncommand = \"/opt/x\"\n",
            "keeps for a server of its own",
        ),
        // A tool of this name from before Workroom took it: the refusal says how to rename it.
        (
            "[mcp.workroom]\ncommand = \"/opt/x\"\n",
            "[mcp.workroom]: \"workroom\" is the name of Workroom's own server now",
        ),
        (
            "[mcp.docs]\ncommand = \"/opt/x\"\nheaders = { Authorization = \"x\" }\n",
            "no place for a key itself",
        ),
        (
            "[mcp.docs]\ncommand = \"/opt/x\"\ntoken = \"x\"\n",
            "is not something a tool has",
        ),
        ("[mcp.docs]\ncommand = 7\n", "must be a string in quotes"),
        (
            "[mcp.docs]\ncommand = \"/opt/x\"\nargs = \"--root /srv\"\n",
            "a list of strings",
        ),
        (
            "[mcp.docs]\ncommand = \"/opt/x\"\nargs = [1]\n",
            "a list of strings",
        ),
        (
            "[mcp.docs]\ncommand = \"/opt/x\"\nenv = [\"A\"]\n",
            "a table of strings",
        ),
        (
            "[mcp.docs]\ncommand = \"/opt/x\"\nenv = { A = 1 }\n",
            "a table of strings",
        ),
    ] {
        let err = from(text).map(|_| ()).unwrap_err();
        assert!(err.contains(why), "{text}: {err}");
    }
    // What the values mean: refused with the table named.
    let made_up = format!("sk-{}", "Zz9x".repeat(6));
    for (text, why) in [
        ("[mcp.docs]\n".to_string(), "needs command"),
        (
            "[mcp.docs]\ncommand = \"/opt/x\"\nurl = \"https://a.example\"\n".to_string(),
            "not both",
        ),
        (
            "[mcp.docs]\ncommand = \"bin/x\"\n".to_string(),
            "absolute path",
        ),
        (
            "[mcp.docs]\nurl = \"http://mcp.example.com/mcp\"\n".to_string(),
            "HTTPS only",
        ),
        (
            "[mcp.docs]\nurl = \"https://mcp.example.com/mcp?key=1\"\n".to_string(),
            "no question mark",
        ),
        (
            "[mcp.docs]\nurl = \"https://a:b@mcp.example.com/mcp\"\n".to_string(),
            "name or password",
        ),
        (
            "[mcp.docs]\ncommand = \"/opt/x\"\nenv = { API_KEY = \"x\" }\n".to_string(),
            "looks like a credential by its name",
        ),
        (
            format!("[mcp.docs]\ncommand = \"/opt/x\"\nenv = {{ SETTING = \"{made_up}\" }}\n"),
            "looks like a key",
        ),
        (
            format!("[mcp.docs]\ncommand = \"/opt/x\"\nargs = [\"{made_up}\"]\n"),
            "looks like it holds a key",
        ),
        (
            "[mcp.docs]\ncommand = \"/opt/x\"\nargs = [\"--token\", \"x\"]\n".to_string(),
            "looks like it holds a key",
        ),
        (
            format!("[mcp.docs]\ncommand = \"{}/.claude/x\"\n", home.display()),
            "~/.claude",
        ),
        (
            format!(
                "[mcp.docs]\ncommand = \"{}/logins/work/x\"\n",
                home.display()
            ),
            "one of your accounts",
        ),
        (
            format!("[mcp.docs]\ncommand = \"{}/data/x\"\n", home.display()),
            "data folder",
        ),
    ] {
        let err = read(&text).unwrap_err();
        assert!(
            err.starts_with("[mcp.docs]: ") && err.contains(why),
            "{text}: {err}"
        );
    }
    // A program that is not installed yet does not stop the settings: it is said when a task would use it.
    assert!(read("[mcp.docs]\ncommand = \"/opt/not-there-yet\"\n").is_ok());
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn a_tool_has_a_name_and_is_every_agents_only_by_its_one_word() {
    let mut s = from("[mcp.docs]\ncommand = \"docs\"\n").unwrap();
    assert!(s.mcp_every().is_empty() && s.mcp_names().is_empty());
    let docs = McpText {
        name: "Our \"own\" papers".into(),
        every: true,
        ..s.mcp_text("docs").unwrap()
    };
    s.put_mcp("docs", Some(&docs));
    let text = s.doc.to_string();
    assert!(text.contains("agents = \"every\"\n"), "{text}");
    check_doc(&s.doc, Path::new("x")).unwrap();
    assert_eq!(s.mcp_text("docs"), Some(docs.clone()));
    assert_eq!(s.mcp_every(), ["docs"]);
    assert_eq!(s.mcp_names()["docs"], docs.name);
    // Taken back: the word goes, and the rest stays.
    let back = McpText {
        every: false,
        ..docs
    };
    s.put_mcp("docs", Some(&back));
    assert!(!s.doc.to_string().contains("agents") && s.mcp_every().is_empty());
    // Any other word, or a list, is refused: nothing is read as "every agent" by a slip, nor passed over.
    for bad in ["\"all\"", "\"\"", "true", "[\"ada\"]"] {
        let err = from(&format!("[mcp.docs]\ncommand = \"docs\"\nagents = {bad}\n")).unwrap_err();
        assert!(
            err.contains("agents in [mcp.docs] must be \"every\""),
            "{err}"
        );
    }
    let home = std::env::temp_dir();
    for (name, why) in [
        ("n".repeat(61), "longer than 60"),
        ("two\\nlines".into(), "one line"),
    ] {
        let s = from(&format!(
            "[mcp.docs]\ncommand = \"docs\"\nname = \"{name}\"\n"
        ))
        .unwrap();
        let err = mcp_of(&s, None, &home, &[]).unwrap_err();
        assert!(err.contains(why), "{err}");
    }
}

#[test]
fn a_service_says_how_it_takes_its_key_and_never_the_key() {
    let text = "[mcp.docs]\nurl = \"https://mcp.example.com/mcp\"\nkey_header = \"X-API-Key\"\norgs = \"shop, default,shop\"\n";
    let mut s = from(text).unwrap();
    let home = std::env::temp_dir();
    let read = mcp_of(&s, None, &home, &[]).unwrap();
    let key = read[0].key().unwrap();
    assert_eq!(
        (key.header.header.as_str(), &key.orgs[..]),
        (
            "x-api-key",
            &["default".to_string(), "shop".to_string()][..]
        )
    );
    let docs = s.mcp_text("docs").unwrap();
    s.put_mcp("docs", Some(&docs));
    assert_eq!(s.mcp_text("docs"), Some(docs));
    for (bad, why) in [
        (
            "url = \"https://a.example\"\nkey_header = \"Cookie\"",
            "part of the request",
        ),
        (
            "url = \"https://a.example\"\norgs = \"shop\"",
            "also needs key_header",
        ),
        (
            "command = \"docs\"\nkey_header = \"x-key\"",
            "for a service on the internet",
        ),
    ] {
        let s = from(&format!("[mcp.docs]\n{bad}\n")).unwrap();
        let err = mcp_of(&s, None, &home, &[]).unwrap_err();
        assert!(err.contains(why), "{err}");
    }
    assert!(from("[mcp.docs]\nurl = \"https://a.example\"\nkey = \"x\"\n").is_err());
}

#[test]
fn a_tool_is_written_as_its_own_table_and_taken_out_with_the_rest_kept() {
    let mut s = from("# mine\nport = 7500\n\n[agent]\nkinds = \"copilot\"  # more\n").unwrap();
    let docs = McpText {
        command: "/opt/mcp/docs-server".into(),
        args: vec!["--root".into(), "/srv/docs".into()],
        env: vec![("DOCS_LANG".into(), "en".into())],
        ..McpText::default()
    };
    s.put_mcp("docs", Some(&docs));
    let text = s.doc.to_string();
    assert!(
        text.contains(
            "[mcp.docs]\ncommand = \"/opt/mcp/docs-server\"\nargs = [\"--root\", \"/srv/docs\"]\nenv = { DOCS_LANG = \"en\" }\n"
        ) && !text.contains("url")
            && !text.contains("[mcp]\n"),
        "{text}"
    );
    assert!(text.starts_with("# mine\nport = 7500\n") && text.contains("# more"));
    check_doc(&s.doc, Path::new("x")).unwrap();
    assert_eq!(s.mcp_ids(), ["docs"]);
    assert_eq!(s.mcp_text("docs"), Some(docs));
    let search = McpText {
        url: "https://mcp.example.com/mcp".into(),
        ..McpText::default()
    };
    // A change in place: what is emptied is taken out.
    s.put_mcp("docs", Some(&search));
    let text = s.doc.to_string();
    assert!(
        text.contains("[mcp.docs]\nurl = \"https://mcp.example.com/mcp\"\n")
            && !text.contains("command")
            && !text.contains("args")
            && !text.contains("env"),
        "{text}"
    );
    s.put_mcp("docs", None);
    let text = s.doc.to_string();
    assert!(
        !text.contains("mcp") && text.contains("kinds = \"copilot\""),
        "{text}"
    );
    s.put_mcp("gone", None);
    assert_eq!(s.mcp_text("docs"), None);
}

#[test]
fn an_account_is_written_as_its_own_table_and_taken_out_with_the_rest_kept() {
    let mut s = from("# mine\nport = 7500\n\n[agent]\nkinds = \"copilot\"  # more\n").unwrap();
    let work = AccountText {
        kind: "claude".into(),
        label: "Work plan".into(),
        login_dir: "~/.claude-work".into(),
        ..AccountText::default()
    };
    s.put_account("work", Some(&work));
    let text = s.doc.to_string();
    assert!(
        text.contains(
            "[accounts.work]\nkind = \"claude\"\nlabel = \"Work plan\"\nlogin_dir = \"~/.claude-work\"\n"
        ) && !text.contains("program")
            && !text.contains("[accounts]\n"),
        "{text}"
    );
    assert!(text.starts_with("# mine\nport = 7500\n") && text.contains("# more"));
    check_doc(&s.doc, Path::new("x")).unwrap();
    assert_eq!(s.account_ids(), ["work"]);
    assert_eq!(s.account_text("work"), Some(work.clone()));
    // A change in place: an emptied value is taken out, the rest stays.
    s.put_account(
        "work",
        Some(&AccountText {
            label: String::new(),
            ..work
        }),
    );
    assert!(!s.doc.to_string().contains("label"));
    s.put_account("work", None);
    let text = s.doc.to_string();
    assert!(
        !text.contains("accounts") && text.contains("kinds = \"copilot\""),
        "{text}"
    );
    s.put_account("gone", None);
    assert_eq!(s.account_text("work"), None);
}
