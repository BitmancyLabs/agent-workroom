//! What the text says: the program, its sign-in, the rules, the projects, the agents and accounts offered.

use super::*;

#[test]
fn the_text_names_what_is_true_here() {
    let one_line = |f: &Facts| render(f).split_whitespace().collect::<Vec<_>>().join(" ");
    let text = one_line(&facts());
    assert!(text.contains("/usr/local/bin/claude"), "{text}");
    assert!(
        text.contains("Connect to api.anthropic.com, and nowhere else"),
        "{text}"
    );
    assert!(
        text.contains("Network: api.anthropic.com:443."),
        "the port is in the details: {text}"
    );
    assert!(text.contains("nobody has yet tested that"), "{text}");
    assert!(text.contains("/srv/me/.claude/.credentials.json"), "{text}");
    assert!(text.contains("not a separate virtual computer"), "{text}");
    assert!(
        !text.contains("no password yet"),
        "the page has a password now: {text}"
    );
    let mut f = facts();
    f.network.clear();
    assert!(one_line(&f).contains("no network at all"));
    f.tools.push("/opt/node".into());
    assert!(render(&f).contains("/opt/node"));
    // The page reads the same text: a summary, and the details it rests on.
    let t = super::text(&facts());
    for key in [
        "intro",
        "can",
        "cannot",
        "rules",
        "rules_note",
        "good_to_know",
        "details",
    ] {
        assert!(!t[key].is_null(), "{key} is in the text");
    }
    assert!(
        t["projects"].is_null(),
        "no project has settings of its own"
    );
    let summary = [&t["can"], &t["cannot"], &t["good_to_know"]]
        .map(|v| v.to_string())
        .join(" ");
    assert!(
        !summary.contains("/srv/"),
        "paths stay in the details: {summary}"
    );
}

/// No sign-in file is shown: either the settings say none, which is what a person asked for, or none was found,
/// which reads as something being wrong. The text says the two apart.
#[test]
fn no_sign_in_says_which_of_the_two_it_is() {
    let said = |sign_in_none: bool| {
        let mut f = facts();
        f.sign_in = None;
        f.sign_in_none = sign_in_none;
        let t = text(&f);
        let row = t["details"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["label"] == "Sign-in file shown to agents")
            .unwrap_or_else(|| panic!("no sign-in row in {}", t["details"]));
        (
            row["items"][0].as_str().unwrap().to_string(),
            t["good_to_know"].to_string(),
        )
    };
    let (row, good) = said(true);
    assert_eq!(row, "none: your settings say none (agent.login_file)");
    assert!(
        good.contains("because your settings say none (agent.login_file)"),
        "{good}"
    );
    let (row, good) = said(false);
    assert_eq!(row, "none found");
    assert!(
        good.contains("No Claude sign-in file is shown to agents, because none was found.")
            && !good.contains("your settings say none"),
        "{good}"
    );
    // A file that is there names it, whichever the settings say.
    let mut f = facts();
    f.sign_in_none = true;
    let t = text(&f);
    assert!(t["details"]
        .to_string()
        .contains("/srv/me/.claude/.credentials.json"));
}

#[test]
fn another_agent_is_named_with_its_account_and_what_its_commands_can_reach() {
    let one_line = |f: &Facts| render(f).split_whitespace().collect::<Vec<_>>().join(" ");
    let mut f = facts();
    f.kind = AgentKind::Copilot;
    f.program = "/usr/local/bin/copilot".into();
    f.sign_in = Some("/srv/me/.copilot/config.json".into());
    let text = one_line(&f);
    assert!(
        text.contains("Run GitHub Copilot CLI with your sign-in"),
        "{text}"
    );
    assert!(text.contains("your GitHub Copilot plan"), "{text}");
    assert!(
        text.contains("- Reach the network from a command they run -"),
        "{text}"
    );
    assert!(!text.contains("Reach the same places"), "{text}");
    assert!(
        text.contains("takes the file out of the sandbox before the agent gets your prompt"),
        "{text}"
    );
    assert!(text.contains("over the Agent Client Protocol"), "{text}");
    assert!(text.contains("/etc/ssl/certs"), "{text}");
    assert!(!text.contains("Claude"), "{text}");
    assert_ne!(hash(&f), hash(&facts()), "another agent is another text");
}

#[test]
fn the_program_is_named_as_found_and_the_sign_in_only_when_it_is_there() {
    let dir = scratch("facts");
    let login = dir.join("credentials.json");
    let mut agent = AgentEntry {
        id: "claude".into(),
        kind: AgentKind::Claude,
        args: vec![],
        program: "/opt/claude/versions/2.1.300".into(),
        program_named: "/usr/local/bin/claude".into(),
        login_file: Some(login.clone()),
        egress: vec![],
        commands_egress: vec![],
        extra_ro: vec![],
        tools: vec![],
        user_home: None,
        rules: agent::rules::Rules::default(),
        kept: vec![],
        server: None,
        mcp: vec![],
        hermes: None,
        pi: None,
    };
    let before = Facts::of(&agent, &dir);
    assert_eq!(before.program, "/usr/local/bin/claude");
    assert_eq!(
        before.sign_in, None,
        "a sign-in file that is not there is not shown"
    );
    agent.program = "/opt/claude/versions/2.1.301".into();
    assert_eq!(
        hash(&Facts::of(&agent, &dir)),
        hash(&before),
        "an update does not ask again"
    );
    std::fs::write(&login, "{}").unwrap();
    let now = Facts::of(&agent, &dir);
    assert_eq!(now.sign_in.as_deref(), login.to_str());
    assert_ne!(hash(&now), hash(&before));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_text_says_the_persons_rules_and_a_change_of_them_asks_again() {
    let one_line = |f: &Facts| render(f).split_whitespace().collect::<Vec<_>>().join(" ");
    let text = one_line(&facts());
    for rule in [
        "Change files: Asks you first",
        "Run commands: Asks you first",
        "Use other tools, such as fetching a web page: Asks you first",
        "Run commands that only read files, such as ls, cat or grep: Goes ahead",
        "Put a task's work into your project: Only when you press Finish or Keep the work",
    ] {
        assert!(text.contains(rule), "{rule}: {text}");
    }
    assert_eq!(text.matches("Goes ahead").count(), 1, "{text}");
    let mut asks = facts();
    asks.rules = rules_facts(&Rules {
        read_commands: false,
        ..Rules::default()
    });
    assert!(
        one_line(&asks).contains("such as ls, cat or grep: Asks you first"),
        "{}",
        one_line(&asks)
    );
    assert_ne!(hash(&asks), hash(&facts()));
    assert!(
        text.contains("you can let it change files without asking"),
        "{text}"
    );
    let mut f = facts();
    f.rules = rules_facts(&Rules {
        edits: agent::rules::Answer::Allow,
        commands: agent::rules::Answer::Deny,
        ..Rules::default()
    });
    let text = one_line(&f);
    assert!(text.contains("Change files: Goes ahead"), "{text}");
    assert!(text.contains("Run commands: Refused"), "{text}");
    assert!(
        !text.contains("only read files"),
        "refused commands are refused, reading or not: {text}"
    );
    assert!(
        text.contains(
            "Put a task's work into your project: Only when you press Finish or Keep the work"
        ),
        "{text}"
    );
    assert!(
        !text.contains("you can let it change files without asking"),
        "{text}"
    );
    let rows = &super::text(&f)["rules"];
    assert_eq!(rows[0]["tone"], "ok");
    assert_eq!(rows[1]["tone"], "no");
    assert_ne!(hash(&f), hash(&facts()));
}

#[test]
fn a_project_with_settings_of_its_own_is_named_with_them_and_none_reads_as_before() {
    // A text with no such project does not mention them, and its hash moves only with VERSION.
    assert_eq!(hash(&facts()), TEXT_OF_THIS_VERSION);
    assert!(!render(&facts()).contains("own settings"));
    let mut game = AgentEntry {
        id: "claude".into(),
        kind: AgentKind::Claude,
        args: vec![],
        program: "/usr/local/bin/claude".into(),
        program_named: "/usr/local/bin/claude".into(),
        login_file: None,
        egress: vec![
            ("api.anthropic.com".into(), 443),
            ("apis.roblox.com".into(), 443),
        ],
        commands_egress: vec![],
        extra_ro: vec![],
        tools: vec!["/opt/rokit".into()],
        user_home: None,
        rules: Rules {
            commands: agent::rules::Answer::Allow,
            ..Rules::default()
        },
        kept: vec![],
        server: None,
        mcp: vec![],
        hermes: None,
        pi: None,
    };
    let own = || {
        BTreeMap::from([(
            "/srv/game".to_string(),
            ["agent.egress", "agent.tools", "rules.commands"]
                .iter()
                .map(|k| (*k, String::new()))
                .collect::<Vec<_>>(),
        )])
    };
    let agents = BTreeMap::from([("/srv/game".to_string(), game.clone())]);
    let f = facts().with_projects(&agents, &own());
    let text = render(&f).split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        text.contains("Projects with their own settings * game has settings of its own, in place of the ones above.")
            && text.contains(
                "Project game: /srv/game; connects only to api.anthropic.com:443, apis.roblox.com:443; tool folders, \
                 read-only: /opt/rokit; running commands: allow."
            ),
        "{text}"
    );
    assert!(
        !text.contains("changing files: ask"),
        "only what the project sets is named: {text}"
    );
    assert_ne!(hash(&f), hash(&facts()));
    game.egress.pop();
    let narrower =
        facts().with_projects(&BTreeMap::from([("/srv/game".to_string(), game)]), &own());
    assert_ne!(
        hash(&narrower),
        hash(&f),
        "a change of a project's settings asks again"
    );
    let last = Last {
        action: "consent.accept".into(),
        ts: 1,
        hash: hash(&facts()),
        version: VERSION,
        facts: {
            // As an acceptance from before projects had settings wrote its facts.
            let mut v = facts().to_json();
            v.as_object_mut().unwrap().remove("projects");
            v
        },
    };
    let s = status_of(Some(&last), &f);
    assert_eq!(s["accepted"], false);
    assert_eq!(s["changed"], json!(["the settings of a project"]));
    assert_eq!(status_of(Some(&last), &facts())["accepted"], true);
}

#[test]
fn words_given_to_start_an_acp_agent_are_accepted_with_it() {
    let agent = |args: &[&str]| AgentEntry {
        id: "antigravity".into(),
        kind: AgentKind::Antigravity,
        args: args.iter().map(|a| a.to_string()).collect(),
        program: "/usr/local/bin/agy".into(),
        program_named: "/usr/local/bin/agy".into(),
        login_file: None,
        egress: vec![("aicode.googleapis.com".into(), 443)],
        commands_egress: vec![],
        extra_ro: vec![],
        tools: vec![],
        user_home: None,
        rules: Rules::default(),
        kept: vec![],
        server: None,
        mcp: vec![],
        hermes: None,
        pi: None,
    };
    let usual: Vec<&str> = AgentKind::Antigravity.acp_args().to_vec();
    let mut changed = usual.clone();
    changed.retain(|w| *w != "--sandbox");
    changed.push("--yolo");
    let data = Path::new("/srv/workroom");
    let (plain, given) = (
        Facts::of(&agent(&usual), data),
        Facts::of(&agent(&changed), data),
    );
    // Words of the person's own (`agent.args`) can take away the program's own sandbox or its questions: they are
    // part of what is accepted, and said.
    assert!(
        !covers(&plain.to_json(), &given),
        "words given since ask again"
    );
    assert_ne!(hash(&plain), hash(&given));
    let text = render(&given)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(text.contains("--yolo"), "{text}");
    let mut other = changed.clone();
    other.push("--more");
    assert!(
        !covers(&given.to_json(), &Facts::of(&agent(&other), data)),
        "other words ask again"
    );
    assert!(covers(&given.to_json(), &given));
    // Going back to Workroom's own words asks nothing, and an acceptance from before the words were kept holds
    // for them, not for words of the person's.
    assert!(covers(&given.to_json(), &plain));
    let mut older = plain.to_json();
    older.as_object_mut().unwrap().remove("args");
    assert!(covers(&older, &plain) && !covers(&older, &given));
    // A task's other agent too.
    let choices = |args: &[&str]| {
        BTreeMap::from([(("".to_string(), "antigravity".to_string()), agent(args))])
    };
    let (a, b) = (
        facts().with_choices(&choices(&usual)),
        facts().with_choices(&choices(&changed)),
    );
    assert!(!covers(&a.to_json(), &b));
}

#[test]
fn another_agent_offered_for_a_task_is_named_with_its_reach_and_asks_again() {
    let copilot = AgentEntry {
        id: "copilot".into(),
        kind: AgentKind::Copilot,
        args: AgentKind::Copilot
            .acp_args()
            .iter()
            .map(|s| s.to_string())
            .collect(),
        program: "/usr/local/bin/copilot".into(),
        program_named: "/usr/local/bin/copilot".into(),
        login_file: None,
        egress: vec![("api.githubcopilot.com".into(), 443)],
        commands_egress: vec![],
        extra_ro: vec![],
        tools: vec![],
        user_home: None,
        rules: Rules::default(),
        kept: vec![],
        server: None,
        mcp: vec![],
        hermes: None,
        pi: None,
    };
    let choices = BTreeMap::from([
        (("".to_string(), "copilot".to_string()), copilot.clone()),
        (
            ("/srv/game".to_string(), "copilot".to_string()),
            copilot.clone(),
        ),
    ]);
    let f = facts().with_choices(&choices);
    // A second login of the same program is a line of its own, named by its account, so offering it asks again.
    let mut with_account = choices.clone();
    with_account.insert(
        ("".to_string(), "team".to_string()),
        AgentEntry {
            id: "team".into(),
            ..copilot
        },
    );
    let g = facts().with_choices(&with_account);
    assert!(
        g.choices
            .iter()
            .any(|l| l.starts_with("GitHub Copilot CLI, account team: ")),
        "{:?}",
        g.choices
    );
    assert!(covers(&f.to_json(), &f) && !covers(&f.to_json(), &g));
    let text = render(&f).split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        text.contains("Run GitHub Copilot CLI instead, in a task you choose it for")
            && text.contains(
                "Also offered for a task: GitHub Copilot CLI: /usr/local/bin/copilot; no sign-in file; connects \
                 only to api.githubcopilot.com:443"
            )
            && text.contains("Also offered for a task: GitHub Copilot CLI in /srv/game:"),
        "{text}"
    );
    assert_ne!(
        hash(&f),
        hash(&facts()),
        "a task that can run another program, with its own places, asks again"
    );
    let last = Last {
        action: "consent.accept".into(),
        ts: 1,
        hash: hash(&facts()),
        version: VERSION,
        facts: {
            // As an acceptance from before tasks could choose their agent wrote its facts.
            let mut v = facts().to_json();
            v.as_object_mut().unwrap().remove("choices");
            v
        },
    };
    let s = status_of(Some(&last), &f);
    assert_eq!(s["accepted"], false);
    assert_eq!(s["changed"], json!(["the other agents a task can run"]));
    assert_eq!(
        status_of(Some(&last), &facts())["accepted"],
        true,
        "with none offered, an earlier acceptance still holds"
    );
    // Settings are read again while Workroom runs: a change that only takes away needs no new acceptance, one that
    // adds an agent a task may choose does.
    assert!(
        !covers(&facts().to_json(), &f),
        "a new agent a task may choose asks again"
    );
    assert!(
        covers(&f.to_json(), &facts()),
        "taking one away needs nothing"
    );
    assert!(covers(&f.to_json(), &f));
}

/// The setup of a real run: the default account has no sign-in and no network, and the one account a task
/// runs as is a model server of the person's own. The text follows the accounts that are there.
#[test]
fn a_hermes_install_shown_from_other_folders_asks_again() {
    let install = |env: &str| agent::hermes::Install {
        root: "/srv/me/.hermes/hermes-agent".into(),
        python: format!("{env}/bin/python").into(),
        folders: vec![
            "/srv/me/.hermes/hermes-agent".into(),
            env.into(),
            "/srv/me/.hermes/tools/python-3.14".into(),
        ],
        home: "/srv/me".into(),
        private: vec![],
    };
    let hermes = |env: &str| AgentEntry {
        id: "local".into(),
        kind: AgentKind::Hermes,
        args: vec![],
        program: "/srv/me/.local/bin/hermes".into(),
        program_named: "/srv/me/.local/bin/hermes".into(),
        login_file: None,
        egress: vec![],
        commands_egress: vec![],
        extra_ro: vec![],
        tools: vec![],
        user_home: None,
        rules: Rules::default(),
        kept: vec![],
        server: None,
        mcp: vec![],
        hermes: Some(install(env)),
        pi: None,
    };
    let with = |env: &str| {
        facts().with_choices(&BTreeMap::from([(
            (String::new(), "local".to_string()),
            hermes(env),
        )]))
    };
    let before = with("/srv/me/.hermes/installs/k/environments/e1/venv");
    let last = Last {
        action: "consent.accept".into(),
        ts: 1,
        hash: hash(&before),
        version: VERSION,
        facts: before.to_json(),
    };
    assert!(before.choices[0].contains("its install shown read-only: /srv/me/.hermes/hermes-agent, /srv/me/.hermes/installs/k/environments/e1/venv"));
    assert!(accepts(
        Some(&last),
        &with("/srv/me/.hermes/installs/k/environments/e1/venv")
    ));
    // After `hermes update` made another environment: another folder is shown, and it is asked again.
    assert!(!accepts(
        Some(&last),
        &with("/srv/me/.hermes/installs/k/environments/e2/venv")
    ));
}

#[test]
fn the_text_follows_the_accounts_offered_and_names_no_sign_in_that_is_not_there() {
    let one_line = |f: &Facts| render(f).split_whitespace().collect::<Vec<_>>().join(" ");
    let entry =
        |id: &str, login: Option<PathBuf>, server: Option<agent::server::ModelServer>| AgentEntry {
            id: id.into(),
            kind: AgentKind::Claude,
            args: vec![],
            program: "/usr/local/bin/claude".into(),
            program_named: "/usr/local/bin/claude".into(),
            login_file: login,
            egress: vec![("api.anthropic.com".into(), 443)],
            commands_egress: vec![],
            extra_ro: vec![],
            tools: vec![],
            user_home: None,
            rules: Rules::default(),
            kept: vec![],
            server,
            mcp: vec![],
            hermes: None,
            pi: None,
        };
    let server = |key: Option<&str>| agent::server::ModelServer {
        scheme: if key.is_some() {
            agent::server::Scheme::Https
        } else {
            agent::server::Scheme::Http
        },
        host: if key.is_some() {
            "gateway.example".into()
        } else {
            "127.0.0.1".into()
        },
        port: if key.is_some() { 443 } else { 8080 },
        model: "qwen".into(),
        key: key.map(|h| agent::server::KeyHeader {
            api: None,
            header: h.into(),
        }),
        password: None,
        context_tokens: None,
    };
    let local = entry("local", None, Some(server(None)));
    let mut f = facts();
    f.sign_in = None;
    f.network.clear();
    let none = one_line(&f);
    assert!(
        none.contains(
            "Use the network: they have no network at all, so they can't reach their model either"
        ) && none.contains(
            "Use a sign-in of yours on Claude Code's default account: none is shown to them"
        ) && none.contains("with no sign-in shown to it"),
        "with no other account the text says there is no way to a model: {none}"
    );
    let f = f.with_choices(&BTreeMap::from([(
        ("".to_string(), "local".to_string()),
        local.clone(),
    )]));
    let text = one_line(&f);
    for wrong in [
        "Use your Claude sign-in",
        "your Claude plan",
        "can't reach their model",
        "with your sign-in",
        "signed in as you",
    ] {
        assert!(!text.contains(wrong), "{wrong:?} is not true here: {text}");
    }
    assert!(
        text.contains("Run Claude Code, account local instead, in a task you choose it for, on a model server of your own: with no sign-in and no key")
            && text.contains("Use the network on Claude Code's default account: it has none.")
            && text.contains("connects only to your own model server http://127.0.0.1:8080 (model qwen)"),
        "{text}"
    );
    // Each way to a model is said as what it is: a sign-in, a key, a server of the person's own.
    let dir = scratch("ways");
    let login = dir.join("credentials.json");
    std::fs::write(&login, "{}").unwrap();
    let all = facts().with_choices(&BTreeMap::from([
        (("".to_string(), "local".to_string()), local),
        (
            ("".to_string(), "gate".to_string()),
            entry("gate", None, Some(server(Some("x-api-key")))),
        ),
        (
            ("".to_string(), "work".to_string()),
            entry("work", Some(login), None),
        ),
        (
            ("".to_string(), "lost".to_string()),
            entry("lost", Some(dir.join("gone.json")), None),
        ),
    ]));
    let text = one_line(&all);
    assert!(
        text.contains("Use your Claude sign-in: their work counts against your Claude plan or API account")
            && text.contains("Run Claude Code, account work instead, in a task you choose it for: with your sign-in")
            && text.contains("Run Claude Code, account lost instead, in a task you choose it for: no sign-in file was found for it")
            && text.contains("Run Claude Code, account local instead, in a task you choose it for, on a model server of your own")
            && text.contains("Run Claude Code, account gate instead, in a task you choose it for, with an API key you stored: their work is billed to that key's account"),
        "{text}"
    );
    // An account the person named is said by its name, with its program; the details keep its id, and the name
    // is no fact of what agents can do: an acceptance of the text without it still holds.
    let named = all.clone().with_names(&[agent::accounts::Account {
        id: "local".into(),
        kind: AgentKind::Claude,
        label: "Qwen 4 on this machine".into(),
        login_dir: None,
        program: None,
        server: None,
        acp: Default::default(),
    }]);
    let text = one_line(&named);
    assert!(
        text.contains("Run Qwen 4 on this machine (Claude Code) instead, in a task you choose it for, on a model server of your own")
            && !text.contains("Run Claude Code, account local instead")
            && text.contains("Claude Code, account local: "),
        "{text}"
    );
    let last = Last {
        action: "consent.accept".into(),
        version: VERSION,
        hash: hash(&all),
        facts: all.to_json(),
        ts: 1,
    };
    assert!(
        accepts(Some(&last), &named),
        "a new name for an account asks nothing again"
    );
    // Labels need not be unique: accounts of one label are each said, told apart by their ids, and one with the
    // label of the account new work runs as is still said, as what it is (a key's billing too).
    let work = |id: &str| agent::accounts::Account {
        id: id.into(),
        kind: AgentKind::Claude,
        label: "Work".into(),
        login_dir: None,
        program: None,
        server: None,
        acp: Default::default(),
    };
    let mut same =
        all.clone()
            .with_names(&[work("local"), work("gate"), work("work"), work("lost")]);
    same.new_work = same
        .choices
        .iter()
        .find(|l| l.contains("account local:"))
        .cloned();
    let text = one_line(&same);
    assert!(
        text.contains("Run Work (Claude Code, account local) for new work")
            && text.contains("Run Work (Claude Code, account gate) instead, in a task you choose it for, with an API key you stored: their work is billed to that key's account")
            && text.contains("Run Work (Claude Code, account work) instead, in a task you choose it for: with your sign-in")
            && text.contains("Run Work (Claude Code, account lost) instead, in a task you choose it for: no sign-in file was found for it"),
        "{text}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// A machine with no agent program: when new work runs as another account, nothing is said of what the program's own
/// account can do, as it runs nothing; when it does not, its sentences are there. The good to know follows the
/// program that is missing, but the settings' own "none" is said before that.
#[test]
fn with_no_agent_program_its_own_account_is_spoken_of_only_when_new_work_runs_as_it() {
    let line = "Claude Code, account local: /usr/local/bin/claude; no sign-in file; connects only to your own model \
                server http://127.0.0.1:8010 (model qwen)";
    let mut f = facts();
    f.program = String::new();
    f.sign_in = None;
    f.choices = vec![line.into()];
    let own = [
        "Claude Code's default account",
        "Connect to api.anthropic.com",
        "Reach the network from a command they run",
    ];
    let said = |f: &Facts| {
        let t = text(f);
        format!("{} {}", t["can"], t["cannot"])
    };
    let before = said(&f);
    for sentence in own {
        assert!(before.contains(sentence), "{sentence}: {before}");
    }
    f.new_work = Some(line.into());
    let after = said(&f);
    for sentence in own {
        assert!(!after.contains(sentence), "{sentence}: {after}");
    }
    assert_eq!(
        text(&f)["good_to_know"][1],
        "No agent program is on this machine, so no sign-in of one is shown to agents."
    );
    f.sign_in_none = true;
    let good = text(&f)["good_to_know"][1].to_string();
    assert!(good.contains("because your settings say none"), "{good}");
}

/// The account new work runs as, offered in a project too: the summary says it once, as new work's, while the
/// details keep a line for each place it is offered in and call only the very line new work runs as that.
#[test]
fn new_works_account_offered_in_a_project_too_is_said_once_and_keeps_both_details() {
    let line = |place: &str| {
        format!("GitHub Copilot CLI{place}: /usr/local/bin/copilot; no sign-in file; connects only to a.example:443")
    };
    let mut f = facts();
    f.choices = vec![line(""), line(" in /srv/game")];
    f.new_work = Some(line(""));
    let t = text(&f);
    let can = t["can"].to_string();
    assert!(
        can.contains("Run GitHub Copilot CLI for new work") && !can.contains("instead, in a task"),
        "{can}"
    );
    let labels: Vec<&str> = t["details"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|d| d["label"].as_str())
        .filter(|l| l.contains("GitHub Copilot CLI"))
        .collect();
    assert_eq!(
        labels,
        [
            "New work runs as: GitHub Copilot CLI",
            "Also offered for a task: GitHub Copilot CLI in /srv/game"
        ]
    );
}

/// The sentences on what a command reaches, of both lists: those agents can, then those they can't.
fn on_commands(f: &Facts) -> (Vec<String>, Vec<String>) {
    let t = text(f);
    let of = |list: &Value| -> Vec<String> {
        list.as_array()
            .unwrap()
            .iter()
            .filter_map(|l| l.as_str())
            .filter(|l| l.contains("from a command") || l.contains("from a tool program"))
            .map(str::to_string)
            .collect()
    };
    (of(&t["can"]), of(&t["cannot"]))
}

const OWN_SERVER: &str =
    "no sign-in file; connects only to your own model server http://127.0.0.1:1 (model m)";
const CANNOT: &str = "Reach the network from a command they run";
const SAME: &str = "Reach the same places from a command they run";

#[test]
fn where_every_agent_is_claude_code_no_command_reaches_the_network() {
    let whole = (
        vec![],
        vec!["Reach the network from a command they run".to_string()],
    );
    let mut f = facts();
    assert_eq!(on_commands(&f), whole);
    // An account on a model server of the person's own runs Claude Code too, for new work as well.
    f.choices = vec![format!("Claude Code, account local: /c; {OWN_SERVER}")];
    assert_eq!(on_commands(&f), whole);
    f.new_work = f.choices.first().cloned();
    assert_eq!(on_commands(&f), whole);
}

#[test]
fn what_a_command_reaches_is_said_of_each_program_beside_claude_code() {
    // A program with a sign-in: only the program itself gets out, so its commands reach no more than Claude Code's.
    let none = (vec![], vec![CANNOT.to_string()]);
    let copilot = "GitHub Copilot CLI: /c; no sign-in file; connects only to a.example:443";
    let mut f = facts();
    f.choices = vec![copilot.into()];
    assert_eq!(on_commands(&f), none);
    f.new_work = Some(copilot.into());
    assert_eq!(on_commands(&f), none, "as new work");
    // Each program once, however many accounts and projects it is offered in.
    f.new_work = None;
    f.choices = vec![
        copilot.into(),
        copilot.replacen(": ", " in /srv/game: ", 1),
        copilot.replacen(": ", ", account team: ", 1),
        format!("Hermes Agent, account h: /h; {OWN_SERVER}"),
        format!("Model only, account m: /m; {OWN_SERVER}"),
        format!("Claude Code, account local: /c; {OWN_SERVER}"),
    ];
    // On a model server of the person's own the commands reach that server, as before.
    assert_eq!(
        on_commands(&f),
        (
            vec![format!(
                "{SAME}, when Hermes Agent or Model only runs the task"
            )],
            vec![format!(
                "{CANNOT}, when Claude Code or GitHub Copilot CLI runs the task"
            )],
        )
    );
    // A program with no place on the network has none for its commands either.
    f.choices = vec!["Antigravity CLI: /a; no sign-in file; no network at all".into()];
    assert_eq!(on_commands(&f), none);
}

/// Places the person opened to commands (`agent.commands_egress`): said as what they reach, and what they can't
/// reach says no more than that.
#[test]
fn a_place_opened_to_commands_is_said_with_who_reaches_it() {
    let mut f = facts();
    f.commands_egress = vec!["pypi.example:443".into(), "files.example:8443".into()];
    let places = "pypi.example and files.example:8443";
    // Claude Code's commands stay without network: only its tool programs get there.
    assert_eq!(
        on_commands(&f),
        (
            vec![format!("Reach {places} from a tool program they run")],
            vec![CANNOT.to_string()]
        )
    );
    let t = text(&f);
    assert!(
        t["can"].to_string().contains(
            "Connect to api.anthropic.com, pypi.example and files.example:8443, and nowhere else"
        ),
        "{t}"
    );
    assert!(
        t["details"]
            .to_string()
            .contains("open to commands and tool programs too"),
        "{t}"
    );
    let mut copilot = f.clone();
    copilot.kind = AgentKind::Copilot;
    copilot.program = "/c".into();
    assert_eq!(
        on_commands(&copilot),
        (
            vec![format!(
                "Reach {places} from a command or a tool program they run"
            )],
            vec!["Reach any other place from a command they run".to_string()]
        )
    );
    // Beside each other, and beside an account on a model server of the person's own, which the setting leaves alone.
    copilot.choices = vec![
        "Claude Code: /c; sign-in /s; connects only to api.anthropic.com:443".into(),
        format!("Hermes Agent, account h: /h; {OWN_SERVER}"),
    ];
    assert_eq!(
        on_commands(&copilot),
        (
            vec![
                format!("{SAME}, when Hermes Agent runs the task"),
                format!(
                    "Reach {places} from a command or a tool program they run, when GitHub Copilot CLI runs the task"
                ),
                format!("Reach {places} from a tool program they run, when Claude Code runs the task"),
            ],
            vec![
                format!("{CANNOT}, when Claude Code runs the task"),
                "Reach any other place from a command they run, when GitHub Copilot CLI runs the task".to_string(),
            ],
        )
    );
}

/// What the check of who connects does not hold is said on every computer, whatever runs there.
#[test]
fn a_command_may_still_use_the_agent_program_is_always_said() {
    let said = "A command an agent runs may still be able to use the agent program itself to reach the places that \
                program reaches";
    let mut copilot = facts();
    copilot.kind = AgentKind::Copilot;
    let mut none = facts();
    none.network.clear();
    none.program.clear();
    for f in [facts(), copilot, none] {
        let good = text(&f)["good_to_know"].to_string();
        assert!(good.contains(said), "{good}");
    }
}

#[test]
fn what_a_command_reaches_is_said_the_other_way_round_too() {
    let mut f = facts();
    f.kind = AgentKind::Copilot;
    f.program = "/usr/local/bin/copilot".into();
    assert_eq!(on_commands(&f), (vec![], vec![CANNOT.to_string()]));
    // Claude Code beside it, by its own login or on a model server of the person's own.
    for line in [
        "Claude Code: /c; sign-in /s; connects only to api.anthropic.com:443".to_string(),
        format!("Claude Code, account local: /c; {OWN_SERVER}"),
    ] {
        f.choices = vec![line];
        assert_eq!(on_commands(&f), (vec![], vec![CANNOT.to_string()]));
    }
    // No agent program on the computer: only the account that runs counts, and it is not Claude Code.
    let mut f = facts();
    f.program = String::new();
    f.sign_in = None;
    f.network.clear();
    f.choices = vec![format!("Model only, account m: /m; {OWN_SERVER}")];
    f.new_work = f.choices.first().cloned();
    assert_eq!(on_commands(&f), (vec![SAME.to_string()], vec![]));
}

/// A project can run another program than every other one (`agent.kind` of its own), with none offered for a task.
#[test]
fn what_a_command_reaches_counts_the_program_a_project_sets_for_itself() {
    let mut f = facts();
    let project = |kind: &str, program: &str| json!({"kind": kind, "program": program, "network": ["a.example:443"]});
    f.each_project = BTreeMap::from([("/srv/site".to_string(), project("claude", "/c"))]);
    assert_eq!(
        on_commands(&f).1,
        ["Reach the network from a command they run"]
    );
    f.each_project = BTreeMap::from([
        ("/srv/game".to_string(), project("copilot", "/c")),
        ("/srv/shop".to_string(), project("acp", "/opt/goose")),
    ]);
    assert_eq!(on_commands(&f), (vec![], vec![CANNOT.to_string()]));
    // Beside an account whose commands do reach its server, each program is named, the project's too.
    f.choices = vec![format!("Hermes Agent, account h: /h; {OWN_SERVER}")];
    assert_eq!(
        on_commands(&f).1,
        [format!(
            "{CANNOT}, when Claude Code, GitHub Copilot CLI or the agent program of the project shop runs the task"
        )]
    );
}

#[test]
fn a_service_is_sent_what_was_allowed_and_no_sandbox_reaches_it() {
    let mut f = facts();
    f.mcp = vec!["docs: the remote server https://docs.example/mcp".into()];
    let good = text(&f)["good_to_know"].to_string();
    assert!(
        good.contains(
            "Workroom sends it, outside the sandbox, when your rules or you allow the call; the sandbox itself does \
             not reach the tool's address."
        ),
        "{good}"
    );
}

#[test]
fn a_tool_with_a_key_is_said_with_the_organizations_it_works_in() {
    let mut f = facts();
    f.mcp = vec!["docs: the remote server https://docs.example/mcp with your key in the header authorization for the organizations default shop; Workroom reaches it".into()];
    let mut may = MayUse {
        name: "Papers".into(),
        every: true,
        key_for: Some(vec!["Default".into(), "The shop".into()]),
        ..MayUse::default()
    };
    let said = |may: &MayUse| {
        let mut f = f.clone();
        f.mcp_users.insert("docs".into(), may.clone());
        text(&f)
    };
    let t = said(&may);
    let can = t["can"].to_string().replace('\\', "");
    assert!(
        can.contains("only in the organizations \"Default\" and \"The shop\"")
            && can.contains("done in your name")
            && can.contains("never shown the key"),
        "{can}"
    );
    let good = t["good_to_know"].to_string();
    assert!(
        good.contains("sends it to that tool's address alone") && !good.contains("adds no key"),
        "{good}"
    );
    let details = t["details"].to_string();
    assert!(
        details.contains("for every agent, only in the organizations"),
        "{details}"
    );
    // For no organization: nobody uses it, so nothing says that anybody can.
    may.key_for = Some(Vec::new());
    let t = said(&may);
    assert!(!t["can"].to_string().contains("Papers"));
    assert!(t["details"].to_string().contains("in no organization"));
}

/// A program the person added has no name Workroom knows: no sentence puts "an ACP agent" where a name belongs.
#[test]
fn a_program_the_person_added_is_never_named_an_acp_agent() {
    let account = |id: &str| {
        format!("an ACP agent, account {id}: /opt/{id}; no sign-in file; connects only to a.example:443")
    };
    let mut f = facts();
    f.kind = AgentKind::Acp;
    f.program = "/opt/agent".into();
    f.choices = vec![
        account("goose"),
        account("other"),
        account("third"),
        format!("Claude Code, account local: /c; {OWN_SERVER}"),
    ];
    f.names = BTreeMap::from([("goose".to_string(), "Goose".to_string())]);
    f.projects = vec![
        "/srv/game: runs an ACP agent; program /opt/x; started as an ACP agent's own words".into(),
    ];
    let mut seen = Vec::new();
    let mut look = |f: &Facts| {
        let said = text(f).to_string();
        assert!(!said.contains("ACP agent"), "{said}");
        seen.push(said);
    };
    look(&f);
    // New work as another account, and no network of the program's own.
    f.new_work = Some(account("third"));
    look(&f);
    f.network.clear();
    look(&f);
    // No sign-in: none found, then none by the settings.
    f.sign_in = None;
    look(&f);
    f.sign_in_none = true;
    look(&f);
    for (at, sentence) in [
        (0, "Run the agent program with your sign-in: their work counts"),
        (0, "The agent program reads your sign-in file when it starts."),
        (0, "Agent program (over the Agent Client Protocol), unmodified, signed in as you"),
        (0, "Run Goose (a program you added), the agent program of account other or the agent program of account third instead"),
        (0, "Also offered for a task: the agent program of account goose"),
        (0, "runs a program you added"),
        (0, "started as the agent program's own words"),
        (1, "when a task runs as the agent program's default account, which you choose for it"),
        (1, "Run the agent program of account third for new work"),
        (2, "Use the network on the agent program's default account"),
        (3, "Use a sign-in of yours on the agent program's default account"),
        (4, "No sign-in file of the agent program is shown to agents, because your settings say none"),
    ] {
        assert!(seen[at].contains(sentence), "{sentence}: {}", seen[at]);
    }
}

#[test]
fn with_no_agent_program_the_details_say_none_on_this_computer() {
    let row = |f: &Facts| text(f)["details"][0].clone();
    let mut f = facts();
    assert_eq!(row(&f)["items"], json!(["/usr/local/bin/claude"]));
    f.program = String::new();
    assert!(row(&f)["label"]
        .as_str()
        .unwrap()
        .starts_with("Agent program"));
    assert_eq!(row(&f)["items"], json!(["none on this computer"]));
}

#[test]
fn the_intro_says_when_workroom_asks_again() {
    let intro = text(&facts())["intro"].to_string();
    assert!(
        intro.contains(
            "on this machine. Workroom asks you again only if agents could do more than you accepted, or if this \
             text changes."
        ) && !intro.contains("read this once"),
        "{intro}"
    );
}

/// The whole order of the two lists, where each step has something to say.
#[test]
fn what_agents_can_and_cannot_do_is_said_in_one_order() {
    let mut f = facts();
    f.kind = AgentKind::Copilot;
    f.choices = vec![
        "Pi, account gate: /p; no sign-in file; connects only to https://g.example, where Workroom's proxy adds your API key (header x)".into(),
        "Pi, account mine: /p; no sign-in file; connects only to your own model server http://127.0.0.1:1 (model m)".into(),
        "Claude Code, account lost: /p; no sign-in file; connects only to a.example:443".into(),
        "Claude Code, account work: /p; sign-in /s; connects only to a.example:443".into(),
        "Pi, account new: /p; no sign-in file; connects only to your own model server http://127.0.0.1:2 (model m)".into(),
    ];
    f.new_work = f.choices.last().cloned();
    f.tools = vec!["/opt/node".into()];
    f.mcp = vec!["files: the program /opt/files in the sandbox".into()];
    f.mcp_users.insert(
        "files".into(),
        MayUse {
            every: true,
            ..MayUse::default()
        },
    );
    f.searches = Some("a search service".into());
    let t = text(&f);
    let starts = |list: &Value, with: &[&str]| {
        let lines = list.as_array().unwrap();
        assert_eq!(lines.len(), with.len(), "{list}");
        for (line, start) in lines.iter().zip(with) {
            assert!(line.as_str().unwrap().starts_with(start), "{start}: {line}");
        }
    };
    starts(
        &t["can"],
        &[
            "Work on a copy",
            "Run Pi, account new for new work",
            "Look back through",
            "Run GitHub Copilot CLI with your sign-in",
            "Connect to api.anthropic.com",
            "Run Claude Code, account work instead",
            "Run Claude Code, account lost instead",
            "Run Pi, account mine instead",
            "Run Pi, account gate instead",
            "Reach the same places from a command they run, when Pi runs the task",
            "Read the tool and other folders",
            "Use the tool files, which you added for every agent",
            "Ask Workroom to search the web",
            "Ask Workroom to read any public web page",
        ],
    );
    f.sign_in = None;
    f.network.clear();
    starts(
        &text(&f)["cannot"],
        &[
            "See your home folder",
            "Use a sign-in of yours",
            "Use the network on GitHub Copilot CLI's default account",
            "Reach the network from a command they run, when Claude Code runs the task",
            "Change your project's own files",
            "Push your work",
            "Change your rules",
        ],
    );
}

/// New work that runs as a model server of the person's own (`agent.default`) is said as that, first, with the one
/// place it reaches: not as an account "you choose for a task", and the program's own network list is said as
/// that account's. It is what the text says, not what agents can reach, so picking it asks nothing again.
#[test]
fn new_work_on_another_account_is_said_first_with_its_place_and_asks_nothing_again() {
    let one_line = |f: &Facts| render(f).split_whitespace().collect::<Vec<_>>().join(" ");
    let mut local = AgentEntry {
        id: "local".into(),
        kind: AgentKind::Claude,
        args: vec![],
        program: "/usr/local/bin/claude".into(),
        program_named: "/usr/local/bin/claude".into(),
        login_file: None,
        egress: vec![],
        commands_egress: vec![],
        extra_ro: vec![],
        tools: vec![],
        user_home: None,
        rules: Rules::default(),
        kept: vec![],
        server: None,
        mcp: vec![],
        hermes: None,
        pi: None,
    };
    local = local
        .with_server(agent::server::ModelServer::parse("http://127.0.0.1:8010", "qwen").unwrap());
    assert_eq!(local.reaches(), ["127.0.0.1:8010"]);
    let offered = facts().with_choices(&BTreeMap::from([(
        ("".to_string(), "local".to_string()),
        local.clone(),
    )]));
    let mut runs_local = offered.clone();
    runs_local.new_work = Some(choice_line("", &local));
    let before = one_line(&offered);
    let text = one_line(&runs_local);
    assert!(
        before.contains("account local instead, in a task you choose it for")
            && !before.contains("for new work")
            && !before.contains("when a task runs as"),
        "{before}"
    );
    assert!(
        text.contains(
            "Run Claude Code, account local for new work, which is any task, quick chat or item that names no \
             other agent: on a model server of your own, with no sign-in and no key, connecting to \
             http://127.0.0.1:8010 and nowhere else"
        ) && text.contains(
            "Connect to api.anthropic.com, and nowhere else when a task runs as Claude Code's default account, \
             which you choose for it"
        ) && text.contains(
            "Use your Claude sign-in when a task runs as Claude Code's default account, which you choose for it"
        ) && text.contains("New work runs as: Claude Code, account local:"),
        "{text}"
    );
    assert!(
        !text.contains("account local instead")
            && !text.contains("Also offered for a task: Claude Code, account local"),
        "what new work runs as is not said as a choice for a task: {text}"
    );
    // The first line after the copy is what new work runs as.
    let can = super::text(&runs_local)["can"].clone();
    assert!(
        can[1]
            .as_str()
            .unwrap()
            .starts_with("Run Claude Code, account local for new work"),
        "{can}"
    );
    // The picture draws the same: new work reaches the server alone, and the program's own account its list.
    let drawn = super::text(&runs_local)["picture"].clone();
    assert_eq!(
        drawn,
        json!({"new_work": {"name": "Claude Code, account local", "places": ["127.0.0.1:8010"]},
            "others": [{"name": "Claude Code", "places": ["api.anthropic.com:443"]}]}),
        "{drawn}"
    );
    assert_eq!(
        super::text(&offered)["picture"],
        json!({"new_work": {"name": "Claude Code", "places": ["api.anthropic.com:443"]},
            "others": [{"name": "Claude Code, account local", "places": ["127.0.0.1:8010"]}]})
    );
    // The text is another, and an acceptance of the one before covers it: no agent reaches more.
    assert_ne!(hash(&offered), hash(&runs_local));
    let accepted = Last {
        action: "consent.accept".into(),
        ts: 1,
        hash: hash(&offered),
        version: VERSION,
        facts: offered.to_json(),
    };
    assert!(accepts(Some(&accepted), &runs_local));
    assert_eq!(
        status_of(Some(&accepted), &runs_local)["covered"],
        json!(true)
    );
    // With no other account for new work, the text is the one of this version.
    assert_eq!(hash(&facts()), TEXT_OF_THIS_VERSION);
}
