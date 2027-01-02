//! The settings table: one variable per key, its defaults, its words, and the README made from it.

use super::*;
use crate::sandbox_off::{AGENT_SANDBOX, SANDBOX_OFF};

#[test]
fn every_key_has_one_variable() {
    for Setting { key, var, .. } in SETTINGS {
        assert_eq!(env_of_key(key), Some(var));
        assert_eq!(key_of_env(var), Some(key));
    }
    for k in PROJECT_KEYS {
        assert!(
            setting(k).is_some_and(|s| s.widening),
            "a project's own setting widens: {k}"
        );
    }
    for (key, _) in CHOICE_LABELS {
        assert!(
            setting(key).is_some_and(|s| matches!(s.shape, Shape::Word(_))),
            "{key}"
        );
    }
    // The agent's rules are read by these names.
    for kind in agent::rules::Kind::ALL {
        let (key, var) = kind.setting();
        assert_eq!(env_of_key(key), Some(var));
    }
    assert_eq!(
        env_of_key("rules.read_commands"),
        Some(agent::rules::READ_COMMANDS_VAR)
    );
}

#[test]
fn the_lists_the_table_makes_are_the_ones_it_replaced() {
    let keys = |f: fn(&Setting) -> bool| -> Vec<&str> {
        SETTINGS.iter().filter(|s| f(s)).map(|s| s.key).collect()
    };
    assert_eq!(
        keys(|s| s.widening),
        [
            "agent.kind",
            "agent.kinds",
            "agent.program",
            "agent.args",
            "agent.login_file",
            "agent.egress",
            "agent.commands_egress",
            "agent.tools",
            "agent.extra_ro",
            "rules.edits",
            "rules.commands",
            "rules.read_commands",
            "rules.other_tools",
            INTAKE_SCHEDULES,
            INTAKE_HOOKS_START,
            SANDBOX_OFF,
            AGENT_SANDBOX,
            MESSAGES_REACH,
            SESSIONS_REACH,
            WEB_SEARCH,
            WEB_SEARXNG,
            WEB_ACCOUNT,
        ]
    );
    assert_eq!(
        PROJECT_KEYS.join(", "),
        "agent.kind, agent.program, agent.args, agent.egress, agent.commands_egress, agent.tools, agent.extra_ro, \
         rules.edits, rules.commands, rules.read_commands, rules.other_tools, agent.sandbox"
    );
    assert_eq!(
        FOLLOW_THE_KIND,
        [
            "WORKROOM_AGENT_PROGRAM",
            "WORKROOM_AGENT_ARGS",
            "WORKROOM_AGENT_LOGIN_FILE",
            "WORKROOM_AGENT_EGRESS"
        ]
    );
    let mut empty = EMPTY_IS_DEFAULT.to_vec();
    empty.sort();
    assert_eq!(
        empty,
        [
            "agent.default",
            "agent.kept_goes_on",
            "agent.kind",
            "agent.program",
            "agent.quiet_minutes",
            "agent.sandbox",
            "agent.warm_minutes",
            "backup.keep",
            "base.check_remote",
            "home",
            "host",
            "https.serve",
            "intake.hooks_start",
            "intake.schedules",
            "machine.builds_days",
            "machine.command_memory",
            "machine.command_minutes",
            "machine.commands",
            "machine.copy_size",
            "machine.free_disk",
            "machine.free_memory",
            "machine.pause_below",
            "machine.sandbox_memory",
            "machine.turns",
            "messages.reach",
            "port",
            "restart.wait_minutes",
            "rules.commands",
            "rules.edits",
            "rules.other_tools",
            "rules.project_allow_days",
            "rules.read_commands",
            "sandbox.off",
            "sessions.reach",
            "tasks.maker_quiet_hours",
            "web.search",
        ]
    );
    assert_eq!(
        keys(|s| s.at_start),
        [
            "home",
            "host",
            "port",
            "https.serve",
            "https.cert",
            "https.key",
            "https.names"
        ]
    );
    assert_eq!(
        keys(|s| s.terminal_only),
        [
            "home",
            "host",
            "https.serve",
            "https.cert",
            "https.key",
            "https.names"
        ]
    );
    let choices: Vec<(&str, Vec<&str>)> = SETTINGS
        .iter()
        .filter_map(|s| s.choices().map(|c| (s.key, c)))
        .collect();
    assert_eq!(
        choices,
        [
            ("https.serve", vec!["auto", "on", "off"]),
            (
                "agent.kind",
                vec!["claude", "antigravity", "copilot", "acp"]
            ),
            (KEPT_GOES_ON, vec!["off", "on"]),
            ("base.check_remote", vec!["on", "update", "off"]),
            ("rules.edits", vec!["allow", "ask", "deny"]),
            ("rules.commands", vec!["allow", "ask", "deny"]),
            ("rules.read_commands", vec!["allow", "ask"]),
            ("rules.other_tools", vec!["allow", "ask", "deny"]),
            (INTAKE_SCHEDULES, vec!["off", "on"]),
            (INTAKE_HOOKS_START, vec!["wait", "run"]),
            (SANDBOX_OFF, vec!["never", "attended", "always"]),
            (AGENT_SANDBOX, vec!["on", "off"]),
            (MESSAGES_REACH, vec!["project", "goal", "family", "off"]),
            (SESSIONS_REACH, vec!["project", "goal", "family", "off"]),
            (
                WEB_SEARCH,
                vec!["exa", "parallel", "searxng", "account", "off"],
            ),
        ]
    );
    // Hermes Agent is a kind agent.kind takes, but runs only as an account: the page does not offer it.
    assert!(AgentKind::parse(Some("hermes")).is_ok());
    assert_eq!(
        check_value(setting("agent.kind").unwrap(), "hermes"),
        Ok(())
    );
}

#[test]
fn every_default_is_a_value_its_setting_takes_and_its_sentence_says_it() {
    for s in &SETTINGS {
        let Some(d) = s.default else { continue };
        check_value(s, d).unwrap_or_else(|why| panic!("{}: {why}", s.key));
        if let Some(words) = s.choices() {
            assert!(words.contains(&d), "{}: {d}", s.key);
        }
        assert!(
            s.what.contains(&format!("(default {d}")),
            "{}: its sentence says another default than {d}: {}",
            s.key,
            s.what
        );
        assert!(SECTIONS.iter().any(|(k, _)| *k == s.section), "{}", s.key);
    }
    assert_eq!(
        setting("port").unwrap().default,
        Some(DEFAULT_PORT.to_string().as_str())
    );
    // The data folder's default is where `home_folder` looks: $XDG_DATA_HOME first.
    assert!(setting("home")
        .unwrap()
        .what
        .contains("$XDG_DATA_HOME/workroom, else ~/.local/share/workroom"));
    // What the accessors read when nothing is set is the table's default.
    let none = from("").unwrap();
    if std::env::var_os("WORKROOM_AGENT_QUIET_MINUTES").is_none() {
        assert_eq!(none.quiet_secs(), 30 * 60);
    }
    if std::env::var_os("WORKROOM_BACKUP_KEEP").is_none() {
        assert_eq!(none.backup_keep(), 7);
    }
    // A number over the most reads as the default too, as the file check would refuse it.
    let over = from("[agent]\nquiet_minutes = \"1441\"\n[backup]\nkeep = \"367\"\n").unwrap();
    if std::env::var_os("WORKROOM_AGENT_QUIET_MINUTES").is_none() {
        assert_eq!(over.quiet_secs(), 30 * 60);
    }
    if std::env::var_os("WORKROOM_BACKUP_KEEP").is_none() {
        assert_eq!(over.backup_keep(), 7);
    }
}

#[test]
fn messages_reach_is_one_of_its_words_and_another_is_refused() {
    if std::env::var_os("WORKROOM_MESSAGES_REACH").is_some() {
        return;
    }
    let t = AccountCli::new();
    assert_eq!(t.settings().messages_reach(), "project");
    let mut s = t.settings();
    s.put(MESSAGES_REACH, Some("everyone"));
    assert_eq!(
        check_all(&s, Some(MESSAGES_REACH)).unwrap_err(),
        "messages.reach is project, goal, family or off, not \"everyone\""
    );
    for word in ["project", "goal", "family", "off", ""] {
        let mut s = t.settings();
        s.put(MESSAGES_REACH, Some(word));
        check_all(&s, Some(MESSAGES_REACH)).unwrap();
    }
    // One written into the file by hand is read as the narrowest.
    let mut s = t.settings();
    s.put(MESSAGES_REACH, Some("everyone"));
    assert_eq!(s.messages_reach(), "off");
    s.put(MESSAGES_REACH, Some("family"));
    assert_eq!(s.messages_reach(), "family");
    s.put(MESSAGES_REACH, Some(""));
    assert_eq!(s.messages_reach(), "project");
}

#[test]
fn searches_go_to_the_service_that_is_named_and_never_to_another_in_its_place() {
    use crate::web_search::Service;
    if std::env::var_os("WORKROOM_WEB_SEARCH").is_some()
        || std::env::var_os("WORKROOM_WEB_SEARXNG").is_some()
        || std::env::var_os("WORKROOM_WEB_ACCOUNT").is_some()
    {
        return;
    }
    let t = AccountCli::new();
    let mut s = t.settings();
    assert_eq!(s.searches(), Some(Service::Exa));
    s.put(WEB_SEARCH, Some("parallel"));
    assert_eq!(s.searches(), Some(Service::Parallel));
    for word in ["off", "google"] {
        s.put(WEB_SEARCH, Some(word));
        assert_eq!(s.searches(), None, "{word}");
    }
    // The person's own server: its address first, and not taken away while it is the one searches go to.
    s.put(WEB_SEARCH, Some("searxng"));
    assert_eq!(s.searches(), None);
    let why = check_all(&s, Some(WEB_SEARCH)).unwrap_err();
    assert!(why.contains("web.searxng"), "{why}");
    assert!(check_all(&s, Some(WEB_SEARXNG)).is_err());
    check_all(&s, Some("port")).unwrap();
    s.put(WEB_SEARXNG, Some("http://127.0.0.1:8888"));
    check_all(&s, Some(WEB_SEARCH)).unwrap();
    assert_eq!(
        s.searches().unwrap().said(),
        "your own SearXNG server (127.0.0.1:8888)"
    );
    s.put(WEB_SEARXNG, Some("http://me:pw@searx.local/"));
    let why = check_all(&s, Some(WEB_SEARXNG)).unwrap_err();
    assert!(why.contains("name or password"), "{why}");
    assert_eq!(s.searches(), None);
    // One of the person's accounts: named first, and not cleared while it is the one searches go to.
    s.put(WEB_SEARXNG, None);
    s.put(WEB_SEARCH, Some("account"));
    assert_eq!(s.searches(), None);
    let why = check_all(&s, Some(WEB_SEARCH)).unwrap_err();
    assert!(why.contains("web.account"), "{why}");
    s.put(WEB_ACCOUNT, Some("claude"));
    check_all(&s, Some(WEB_SEARCH)).unwrap();
    assert_eq!(s.searches(), Some(Service::Account("claude".into())));
    assert_eq!(
        s.searches().unwrap().said_named("Claude Code"),
        "your account Claude Code (claude, its own web search)"
    );
    s.put(WEB_ACCOUNT, None);
    assert!(check_all(&s, Some(WEB_ACCOUNT)).is_err());
    check_all(&s, Some("port")).unwrap();
}

#[test]
fn a_word_none_of_its_settings_refuses_only_its_own_save_and_reads_as_the_narrowest() {
    if std::env::var_os("WORKROOM_MESSAGES_REACH").is_some() {
        return;
    }
    let t = AccountCli::new();
    let mut s = t.settings();
    // An old or hand-written word (`none` for off, say) does not stop a save of another setting, nor a reload.
    s.put(MESSAGES_REACH, Some("none"));
    s.put("port", Some("7481"));
    check_all(&s, Some("port")).unwrap();
    check_all(&s, None).unwrap();
    assert!(check_all(&s, Some(MESSAGES_REACH)).is_err());
    // What agents run with after that reload: the narrowest, not the wider value from before, and it is said.
    let agents = Agents::of(&s, None, &t.data).unwrap();
    assert_eq!(agents.messages_reach, "off");
    assert_eq!(
        word_warnings(&s).as_deref(),
        Some(
            "A setting holds a word it does not take: messages.reach is project, goal, family or off, not \"none\", \
             so it reads as off."
        )
    );
    s.put(MESSAGES_REACH, Some("family"));
    assert_eq!(word_warnings(&s), None);
}

#[test]
fn every_setting_with_words_to_choose_refuses_another_when_saved() {
    let t = AccountCli::new();
    for one in SETTINGS.iter().filter(|s| s.choices().is_some()) {
        if std::env::var_os(one.var).is_some() {
            continue;
        }
        let mut s = t.settings();
        s.put(one.key, Some("sometimes"));
        let why = check_all(&s, Some(one.key)).unwrap_err();
        assert!(why.contains(one.key), "{}: {why}", one.key);
    }
    for one in SETTINGS
        .iter()
        .filter(|s| matches!(s.shape, Shape::Count { .. }))
    {
        let mut s = t.settings();
        s.put(one.key, Some("many"));
        let why = check_all(&s, Some(one.key)).unwrap_err();
        assert!(why.contains("whole number"), "{}: {why}", one.key);
    }
}

#[test]
fn the_memory_heavy_commands_wait_for_is_the_machines_own_until_it_is_set() {
    if [
        "WORKROOM_MACHINE_COMMANDS",
        "WORKROOM_MACHINE_COMMAND_MEMORY",
    ]
    .iter()
    .any(|v| std::env::var_os(v).is_some())
    {
        return;
    }
    let read = |text: &str| {
        let s = from(text).unwrap();
        (s.machine_commands(), s.machine_command_memory())
    };
    assert_eq!(read(""), (0, None));
    assert_eq!(read("[machine]\ncommand_memory = \"\"\n"), (0, None));
    assert_eq!(
        read("[machine]\ncommands = \"2\"\ncommand_memory = \"0\"\n"),
        (2, Some(0))
    );
    assert_eq!(read("[machine]\ncommand_memory = \"6\"\n"), (0, Some(6)));
}

#[test]
fn the_limits_turns_wait_in_line_for_are_off_and_name_accounts_that_are_there() {
    if [
        "WORKROOM_AGENT_TURNS_AT_ONCE",
        "WORKROOM_MACHINE_TURNS",
        "WORKROOM_MACHINE_FREE_MEMORY",
    ]
    .iter()
    .any(|v| std::env::var_os(v).is_some())
    {
        return;
    }
    let none = from("").unwrap();
    assert_eq!(
        (
            none.turns_at_once(),
            none.machine_turns(),
            none.machine_free_memory()
        ),
        (Vec::new(), 0, 0)
    );
    let set = from(
        "[agent]\nturns_at_once = \"qwen=1, claude = 3\"\n[machine]\nturns = \"2\"\nfree_memory = \"8\"\n",
    )
    .unwrap();
    assert_eq!(
        set.turns_at_once(),
        [("qwen".to_string(), 1), ("claude".to_string(), 3)]
    );
    assert_eq!((set.machine_turns(), set.machine_free_memory()), (2, 8));
    let t = AccountCli::new();
    let save = |v: &str| {
        let mut s = t.settings();
        s.put(TURNS_AT_ONCE, Some(v));
        check_all(&s, Some(TURNS_AT_ONCE))
    };
    save("claude=2").unwrap();
    for bad in [
        "claude",
        "claude=0",
        "claude=many",
        "=2",
        "claude=1,claude=2",
        "nobody-here=1",
    ] {
        assert!(save(bad).unwrap_err().contains(TURNS_AT_ONCE), "{bad}");
    }
}

#[test]
fn the_part_of_a_plan_kept_for_the_person_is_off_and_a_percent_of_an_account_that_is_there() {
    if std::env::var_os("WORKROOM_AGENT_KEEP_FOR_ME").is_some() {
        return;
    }
    assert!(from("").unwrap().keep_for_me().is_empty());
    let set = from("[agent]\nkeep_for_me = \"claude=20\"\n").unwrap();
    assert_eq!(set.keep_for_me(), [("claude".to_string(), 20)]);
    let t = AccountCli::new();
    let save = |v: &str| {
        let mut s = t.settings();
        s.put(KEEP_FOR_ME, Some(v));
        check_all(&s, Some(KEEP_FOR_ME))
    };
    save("claude=20").unwrap();
    for (bad, why) in [
        ("claude=0", "the percent kept is from 1 to 99"),
        ("claude=100", "the percent kept is from 1 to 99"),
        ("claude=half", "the percent kept is from 1 to 99"),
        ("claude=20,claude=30", "named already"),
        ("nobody-here=20", "there is no account"),
    ] {
        let said = save(bad).unwrap_err();
        assert!(said.contains(KEEP_FOR_ME) && said.contains(why), "{said}");
    }
}

/// The table in docs/settings.md, made from [`SETTINGS`].
fn docs_table() -> String {
    let mut out = String::from(
        "| Setting | Variable | What it is | A project may set it |\n|---|---|---|---|\n",
    );
    for s in &SETTINGS {
        let mut what = s.what.chars();
        let first = what.next().map(|c| c.to_uppercase().to_string());
        out.push_str(&format!(
            "| `{}` | `{}` | {}{} |{}|\n",
            s.key,
            s.var,
            first.unwrap_or_default(),
            what.as_str(),
            if s.project { " yes " } else { " " }
        ));
    }
    out
}

/// The table in docs/settings.md is the one [`SETTINGS`] makes. `WORKROOM_WRITE_SETTINGS=1 cargo test -p settings
/// docs_say` writes it there.
#[test]
fn docs_say_every_setting_as_the_table_does() {
    const START: &str = "<!-- settings: made from SETTINGS in crates/settings/src/table.rs; WORKROOM_WRITE_SETTINGS=1 cargo test -p settings docs_say writes it -->\n";
    const END: &str = "<!-- end of settings -->";
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/settings.md");
    let text = std::fs::read_to_string(&path).unwrap();
    let (Some(a), Some(b)) = (text.find(START), text.find(END)) else {
        panic!("docs/settings.md has no table between {START:?} and {END:?}");
    };
    // Blank lines around it, so the comments are blocks of their own beside the table.
    let made = format!("\n{}\n", docs_table());
    let now = &text[a + START.len()..b];
    if now != made && std::env::var_os("WORKROOM_WRITE_SETTINGS").is_some() {
        let new = format!("{}{START}{made}{}", &text[..a], &text[b..]);
        std::fs::write(&path, new).unwrap();
        return;
    }
    assert_eq!(
        now, made,
        "docs/settings.md's table is not the one SETTINGS makes: WORKROOM_WRITE_SETTINGS=1 cargo test -p settings \
         docs_say writes it"
    );
}

#[test]
fn a_file_with_nothing_set_is_not_blank_and_says_so_only_while_it_is() {
    let mut s = from("port = 7500\n").unwrap();
    let path =
        std::env::temp_dir().join(format!("workroom-nothing-set-{}.toml", std::process::id()));
    s.path = Some(path.clone());
    s.put("port", None);
    assert!(s.is_blank());
    s.save().unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), NOTHING_SET);
    let mut s = Settings::load_from(Some(path.clone())).unwrap();
    assert!(!s.is_blank());
    s.put("port", Some("7500"));
    s.save().unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "port = 7500\n");
    std::fs::remove_file(path).unwrap();
}

#[test]
fn a_command_that_finds_the_file_empty_looks_again_before_it_writes() {
    let path = std::env::temp_dir().join(format!("workroom-to-change-{}.toml", std::process::id()));
    let load = || Settings::load_to_change_from(Some(path.clone())).unwrap();
    // Not there: a computer's first, and nothing is waited for.
    let begun = std::time::Instant::now();
    assert!(load().is_blank() && begun.elapsed().as_secs() < 2);
    std::fs::write(&path, "").unwrap();
    std::thread::scope(|threads| {
        threads.spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(200));
            std::fs::write(&path, "port = 7500\n").unwrap();
        });
        assert_eq!(load().file_value("port").as_deref(), Some("7500"));
    });
    // Empty on purpose: it goes on.
    std::fs::write(&path, "").unwrap();
    assert!(load().is_blank());
    std::fs::remove_file(path).unwrap();
}
