//! Which changes ask again and which an acceptance covers.

use super::*;

#[test]
fn schedules_turned_on_are_named_as_what_changed() {
    let accepted = |f: &Facts, drop_intake: bool| Last {
        action: "consent.accept".into(),
        ts: 1,
        hash: hash(f),
        version: VERSION,
        facts: {
            let mut v = f.to_json();
            if drop_intake {
                v.as_object_mut().unwrap().remove("intake");
            }
            v
        },
    };
    let on = facts().with_intake(true, false);
    for last in [accepted(&facts(), false), accepted(&facts(), true)] {
        let s = status_of(Some(&last), &on);
        assert_eq!(s["accepted"], false);
        assert_eq!(
            s["changed"],
            json!(["what starts work with nobody at the page (schedules, webhooks, messages between agents)"]),
            "schedules turned on are named, not \"the text itself\""
        );
    }
}

#[test]
fn a_wider_reach_is_a_different_text() {
    let mut f = facts();
    let before = hash(&f);
    f.network.push("example.com:443".into());
    assert_ne!(hash(&f), before);
    let mut g = facts();
    g.tools.push("/opt/node".into());
    assert_ne!(hash(&g), before);
    let mut k = facts();
    k.sign_in = Some("/srv/me/.ssh/id_ed25519".into());
    assert_ne!(
        hash(&k),
        before,
        "another file shown as the sign-in asks again"
    );
    assert_eq!(hash(&facts()), before, "the same facts give the same hash");
}

#[test]
fn what_starts_by_itself_is_named_and_turning_it_on_asks_again() {
    let one_line = |f: &Facts| render(f).split_whitespace().collect::<Vec<_>>().join(" ");
    let off = facts();
    assert!(!one_line(&off).contains("Starts by itself"));
    assert_eq!(
        off.clone().with_intake(false, false),
        off,
        "off says nothing, and reads as before there was intake"
    );
    let schedules = facts().with_intake(true, false);
    let both = facts().with_intake(true, true);
    assert!(one_line(&schedules).contains("Starts by itself: Schedules are on (intake.schedules)"));
    assert!(!one_line(&schedules).contains("intake.hooks_start"));
    assert!(
        one_line(&both).contains("Items made by webhooks run by themselves (intake.hooks_start)")
    );
    assert_ne!(hash(&schedules), hash(&off));
    assert_ne!(hash(&both), hash(&schedules));
    // An acceptance from before covers neither; one given with both on covers turning either off again.
    assert!(!covers(&off.to_json(), &schedules));
    assert!(!covers(&schedules.to_json(), &both));
    assert!(!covers(
        &schedules.to_json(),
        &facts().with_intake(false, true)
    ));
    assert!(covers(&both.to_json(), &schedules) && covers(&both.to_json(), &off));
    let mut older = off.to_json();
    older.as_object_mut().unwrap().remove("intake");
    assert!(
        covers(&older, &off) && !covers(&older, &schedules),
        "an acceptance from before there was intake"
    );
}

#[test]
fn the_text_names_each_tool_and_a_new_or_changed_one_asks_again() {
    use agent::mcp::McpServer;
    let accepted = |f: &Facts| Last {
        action: "consent.accept".into(),
        ts: 1,
        hash: hash(f),
        version: VERSION,
        facts: f.to_json(),
    };
    let docs = |root: &str| {
        McpServer::parse(
            "docs",
            "/opt/mcp/docs-server",
            &["--root".to_string(), root.to_string()],
            &[("DOCS_LANG".to_string(), "en".to_string())],
            "",
        )
        .unwrap()
    };
    let search = McpServer::parse("search", "", &[], &[], "https://mcp.example.com/mcp").unwrap();
    let none = facts();
    let one = facts().with_mcp(&[docs("/srv/docs")]);
    let two = facts().with_mcp(&[docs("/srv/docs"), search.clone()]);
    // The text: each tool by its id, what it runs or reaches, and what that means.
    let shown = text(&two).to_string();
    for part in [
        "Tool (MCP server) docs, for no agent yet",
        "the program /opt/mcp/docs-server --root /srv/docs in the sandbox",
        "with DOCS_LANG=en",
        "the remote server https://mcp.example.com/mcp",
        "Workroom reaches it for a task whose agent uses it, call by call",
        "A tool that is a program runs inside the agent's sandbox",
        "A tool on the internet is sent whatever the agent passes to it",
    ] {
        assert!(shown.contains(part), "{part}: {shown}");
    }
    let plain = text(&none).to_string();
    assert!(
        !plain.contains("MCP") && !plain.contains("tool on the internet"),
        "{plain}"
    );
    assert!(render(&two).contains("Tool (MCP server) search"));
    // With no tools the text is what it was before there were any: an acceptance from then still holds.
    let mut before = none.to_json();
    before.as_object_mut().unwrap().remove("mcp");
    let old = Last {
        facts: before,
        ..accepted(&none)
    };
    assert!(accepts(Some(&old), &none));
    // A first tool, a second one, and a changed one each ask again, and the change is named.
    assert!(
        !accepts(Some(&old), &one),
        "an acceptance from before tools covers none"
    );
    assert!(!accepts(Some(&accepted(&none)), &one));
    assert!(!accepts(Some(&accepted(&one)), &two));
    let moved = facts().with_mcp(&[docs("/srv/other")]);
    assert!(
        !accepts(Some(&accepted(&one)), &moved),
        "other words for the program"
    );
    for last in [old, accepted(&one)] {
        let s = status_of(Some(&last), &two);
        assert_eq!(s["accepted"], false);
        assert_eq!(
            s["changed"],
            json!(["the tools (MCP servers) an agent can be given"])
        );
    }
    // One taken away is covered, and asks nothing.
    assert!(accepts(Some(&accepted(&two)), &one));
    assert!(accepts(Some(&accepted(&two)), &none));
    let s = status_of(Some(&accepted(&two)), &one);
    assert_eq!(
        (&s["accepted"], &s["covered"]),
        (&json!(true), &json!(true))
    );
    // The tools are no part of what a project's own agent reaches: they are weighed on their own.
    assert!(two.reach().get("mcp").is_none());
}

/// Who may use a tool is named with it. Giving it to more agents asks again; taking it back, and another name for it,
/// do not.
#[test]
fn a_tool_given_to_more_agents_asks_again_and_one_taken_back_does_not() {
    let search =
        agent::mcp::McpServer::parse("search", "", &[], &[], "https://mcp.example.com/mcp")
            .unwrap();
    let with = |every: bool, agents: &[(&str, &str)]| {
        let mut f = facts().with_mcp(std::slice::from_ref(&search));
        let may = MayUse {
            name: "Library".into(),
            every,
            agents: agents
                .iter()
                .map(|(id, name)| (id.to_string(), name.to_string()))
                .collect(),
            key_for: None,
        };
        f.mcp_users.insert("search".into(), may);
        f
    };
    let accepted = |facts: Value| Last {
        action: "consent.accept".into(),
        ts: 1,
        hash: "of another text".into(),
        version: VERSION,
        facts,
    };
    let (ada, bo) = (("default/ada", "Ada"), ("shop/bo", "Bo"));
    let nobody = with(false, &[]);
    let one = with(false, &[ada]);
    let two = with(false, &[ada, bo]);
    let every = with(true, &[]);
    let every_and_one = with(true, &[ada]);
    for (then, now, holds) in [
        (&nobody, &nobody, true),
        (&nobody, &one, false),
        (&nobody, &every, false),
        (&one, &two, false),
        (&one, &every, false),
        (&one, &every_and_one, false),
        (&two, &one, true),
        (&two, &nobody, true),
        (&every, &every_and_one, true),
        (&every, &two, true),
        (&every, &nobody, true),
    ] {
        let last = accepted(then.to_json());
        assert_eq!(
            accepts(Some(&last), now),
            holds,
            "{:?} then, {:?} now",
            then.mcp_users,
            now.mcp_users
        );
        let changed = status_of(Some(&last), now)["changed"].clone();
        let said = if holds {
            json!([])
        } else {
            json!(["who may use a tool you added"])
        };
        assert_eq!(changed, said);
    }
    let mut renamed = one.clone();
    renamed.mcp_users.get_mut("search").unwrap().name = "Archive".into();
    assert!(accepts(Some(&accepted(one.to_json())), &renamed));
    // An acceptance from before this was kept was of "a named agent whose file lists them": of any of those, and
    // never of every agent.
    let mut before = one.to_json();
    before.as_object_mut().unwrap().remove("mcp_users");
    assert!(accepts(Some(&accepted(before.clone())), &two));
    assert!(!accepts(Some(&accepted(before)), &every));
    // With no tool the facts are what they were, so nothing new is kept.
    assert!(facts().to_json().get("mcp_users").is_none());

    // The text says who, by name, and never more than there is.
    let shown = |f: &Facts| text(f).to_string().replace('\\', "");
    assert!(shown(&two).contains(
        "Use the tool \"Library\" (search), which you added, in the tasks of Ada and Bo (of shop)."
    ));
    assert!(
        shown(&two).contains("Tool (MCP server) search (\"Library\"), for Ada and Bo (of shop)")
    );
    let all = shown(&every);
    assert!(all.contains("which you added for every agent, in any task and any quick chat"));
    assert!(all.contains("not in a step that only reads the work"));
    assert!(all.contains("Tool (MCP server) search (\"Library\"), for every agent"));
    assert!(!shown(&nobody).contains("which you added"));
    assert!(shown(&nobody).contains("for no agent yet"));
}

#[test]
fn an_acceptance_covers_a_change_that_only_takes_away() {
    let accepted = |f: &Facts| Last {
        action: "consent.accept".into(),
        ts: 1,
        hash: hash(f),
        version: VERSION,
        facts: f.to_json(),
    };
    let with_rules = |r: Rules| Facts {
        rules: rules_facts(&r),
        ..facts()
    };
    let open = with_rules(Rules {
        edits: agent::rules::Answer::Allow,
        ..Rules::default()
    });
    let last = accepted(&open);
    // Stricter rules, fewer places, no sign-in: covered, and nothing asks again.
    for narrower in [
        facts(),
        with_rules(Rules {
            edits: agent::rules::Answer::Deny,
            commands: agent::rules::Answer::Deny,
            read_commands: false,
            ..Rules::default()
        }),
        Facts {
            network: vec![],
            sign_in: None,
            ..open.clone()
        },
    ] {
        assert!(accepts(Some(&last), &narrower), "{:?}", narrower.to_json());
        let s = status_of(Some(&last), &narrower);
        assert_eq!(s["accepted"], true);
        assert_eq!(s["covered"], hash(&narrower) != hash(&open));
    }
    // Back to what was accepted: covered too.
    assert!(!accepts(Some(&accepted(&facts())), &open));
    assert!(accepts(Some(&last), &open));
    // Anything that lets an agent do more asks again.
    for wider in [
        with_rules(Rules {
            edits: agent::rules::Answer::Allow,
            commands: agent::rules::Answer::Allow,
            ..Rules::default()
        }),
        Facts {
            network: vec!["api.anthropic.com:443".into(), "example.com:443".into()],
            ..open.clone()
        },
        Facts {
            tools: vec!["/opt/node".into()],
            ..open.clone()
        },
        Facts {
            sign_in: Some("/srv/me/.ssh/id_ed25519".into()),
            ..open.clone()
        },
        Facts {
            program: "/usr/local/bin/other".into(),
            ..open.clone()
        },
        Facts {
            data: "/srv/elsewhere".into(),
            ..open.clone()
        },
    ] {
        assert!(!accepts(Some(&last), &wider), "{:?}", wider.to_json());
    }
    // Another version of the text is never covered, nor is a withdrawal.
    let old = Last {
        version: VERSION - 1,
        ..accepted(&open)
    };
    assert!(!accepts(Some(&old), &facts()));
    let gone = Last {
        action: "consent.withdraw".into(),
        ..accepted(&open)
    };
    assert!(!accepts(Some(&gone), &facts()));
}

/// An acceptance of version 12 from before commands lost the network: it knows nothing of `agent.commands_egress`.
/// It holds with the text as it is now while that setting is empty, and filling it in asks again, for the whole
/// computer and for one project.
#[test]
fn an_acceptance_from_before_commands_lost_the_network_holds_until_a_place_is_opened_to_them() {
    // The hash of version 12 as it was then, for `facts()`: the text changed since, and the number did not.
    let hash_then = "f0a283350e26f753109cbd3920453c2a4ab8cb32fdedd8940f6d6168a2c0642c";
    let old = |f: &Facts| {
        let mut then = f.to_json();
        then.as_object_mut().unwrap().remove("commands_egress");
        for (_, project) in then["each_project"].as_object_mut().unwrap() {
            project.as_object_mut().unwrap().remove("commands_egress");
        }
        Last {
            action: "consent.accept".into(),
            ts: 1,
            hash: hash_then.into(),
            version: 12,
            facts: then,
        }
    };
    let now = facts();
    assert_ne!(hash(&now), hash_then);
    let s = status_of(Some(&old(&now)), &now);
    assert_eq!(
        (&s["accepted"], &s["changed"]),
        (&json!(true), &json!([])),
        "it still counts, and nothing is asked again"
    );
    // The computer's setting.
    let opened = Facts {
        commands_egress: vec!["pypi.example:443".into()],
        ..facts()
    };
    let s = status_of(Some(&old(&now)), &opened);
    assert_eq!(s["accepted"], false);
    assert_eq!(
        s["changed"],
        json!(["where commands and tool programs can connect"])
    );
    // Once accepted, fewer places or none ask nothing.
    let last = Last {
        hash: hash(&opened),
        facts: opened.to_json(),
        ..old(&now)
    };
    assert!(accepts(Some(&last), &opened) && accepts(Some(&last), &now));
    // A project's: whether or not it had settings of its own then.
    let project = |places: Vec<(String, u16)>, keys: &[&'static str]| {
        let agent = AgentEntry {
            id: "claude".into(),
            kind: AgentKind::Claude,
            args: vec![],
            program: "/usr/local/bin/claude".into(),
            program_named: "/usr/local/bin/claude".into(),
            login_file: None,
            egress: vec![("api.anthropic.com".into(), 443)],
            commands_egress: places,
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
        let own = keys.iter().map(|k| (*k, String::new())).collect::<Vec<_>>();
        facts().with_projects(
            &BTreeMap::from([("/srv/game".to_string(), agent)]),
            &BTreeMap::from([("/srv/game".to_string(), own)]),
        )
    };
    let had_own = project(vec![], &["agent.egress"]);
    assert!(accepts(Some(&old(&had_own)), &had_own));
    let place = vec![("files.example".to_string(), 443)];
    for (then, keys) in [
        (&now, &["agent.commands_egress"][..]),
        (&had_own, &["agent.egress", "agent.commands_egress"][..]),
    ] {
        let opened = project(place.clone(), keys);
        let s = status_of(Some(&old(then)), &opened);
        assert_eq!(s["accepted"], false);
        assert_eq!(s["changed"], json!(["the settings of a project"]));
        let said = text(&opened)["details"].to_string();
        assert!(
            said.contains("commands and tool programs may connect to files.example:443 too"),
            "{said}"
        );
    }
}

fn choice_agent(kind: AgentKind, id: &str, egress: &[(&str, u16)], rules: Rules) -> AgentEntry {
    let program = format!("/usr/local/bin/{}", kind.word());
    AgentEntry {
        id: id.into(),
        kind,
        args: kind.acp_args().iter().map(|s| (*s).into()).collect(),
        program: program.clone().into(),
        program_named: program.into(),
        login_file: None,
        egress: egress.iter().map(|(h, p)| ((*h).into(), *p)).collect(),
        commands_egress: vec![],
        extra_ro: vec![],
        tools: vec![],
        user_home: None,
        rules,
        kept: vec![],
        server: None,
        mcp: vec![],
        hermes: None,
        pi: None,
    }
}

#[test]
fn a_project_may_take_away_but_not_add_without_asking() {
    // No sign-in file here, so a project's agent is shown none either.
    let base = || Facts {
        sign_in: None,
        ..facts()
    };
    let agent = |egress: Vec<(&str, u16)>, commands| {
        let rules = Rules {
            commands,
            ..Rules::default()
        };
        choice_agent(AgentKind::Claude, "claude", &egress, rules)
    };
    let own = |keys: &[&'static str]| {
        BTreeMap::from([(
            "/srv/game".to_string(),
            keys.iter().map(|k| (*k, String::new())).collect::<Vec<_>>(),
        )])
    };
    let with = |a: AgentEntry, keys: &[&'static str]| {
        base().with_projects(&BTreeMap::from([("/srv/game".to_string(), a)]), &own(keys))
    };
    let accepted = |f: &Facts| Last {
        action: "consent.accept".into(),
        ts: 1,
        hash: hash(f),
        version: VERSION,
        facts: f.to_json(),
    };
    let api = ("api.anthropic.com", 443);
    let roblox = ("apis.roblox.com", 443);
    let game = with(
        agent(vec![api, roblox], agent::rules::Answer::Allow),
        &["agent.egress", "rules.commands"],
    );
    let last = accepted(&game);
    // The project asks before commands now, and reaches one place fewer: covered.
    let narrower = with(
        agent(vec![api], agent::rules::Answer::Ask),
        &["agent.egress", "rules.commands"],
    );
    assert!(accepts(Some(&last), &narrower));
    // Its own settings taken out: it is as every project, which was accepted, and reaches less than it did.
    assert!(accepts(Some(&last), &base()));
    // A place added for it asks again.
    let wider = with(
        agent(
            vec![api, roblox, ("example.com", 443)],
            agent::rules::Answer::Allow,
        ),
        &["agent.egress", "rules.commands"],
    );
    assert!(!accepts(Some(&last), &wider));
    // A project that had none of its own and now refuses commands: covered. One that now allows them: not.
    let plain = accepted(&base());
    assert!(accepts(
        Some(&plain),
        &with(
            agent(vec![api], agent::rules::Answer::Deny),
            &["rules.commands"]
        )
    ));
    assert!(!accepts(
        Some(&plain),
        &with(
            agent(vec![api], agent::rules::Answer::Allow),
            &["rules.commands"]
        )
    ));
    // An acceptance from before each project's reach was kept covers no change of the projects.
    let mut older = base().to_json();
    older.as_object_mut().unwrap().remove("each_project");
    let older = Last {
        facts: older,
        ..accepted(&base())
    };
    assert!(accepts(Some(&older), &base()));
    assert!(!accepts(
        Some(&older),
        &with(
            agent(vec![api], agent::rules::Answer::Deny),
            &["rules.commands"]
        )
    ));
}

fn with_pc(ps: &[(&str, AgentEntry, &'static str)], cs: &[(&str, AgentEntry)]) -> Facts {
    let (mut agents, mut own, mut choices) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    for (d, a, k) in ps {
        agents.insert((*d).into(), a.clone());
        own.insert((*d).into(), vec![(*k, String::new())]);
    }
    for (d, a) in cs {
        choices.insert(((*d).into(), a.id.clone()), a.clone());
    }
    Facts {
        sign_in: None,
        ..facts()
    }
    .with_projects(&agents, &own)
    .with_choices(&choices)
}

fn rule_with(f: impl FnOnce(&mut Rules)) -> Rules {
    let mut r = Rules::default();
    f(&mut r);
    r
}

fn last_of(f: &Facts) -> Last {
    Last {
        action: "consent.accept".into(),
        ts: 1,
        hash: hash(f),
        version: VERSION,
        facts: f.to_json(),
    }
}

#[test]
fn a_projects_first_own_setting_keeps_an_accepted_second_agent() {
    use agent::rules::Answer::{Ask, Deny};
    let api = ("api.anthropic.com", 443);
    let extra = ("extra.example", 443);
    let cl = |r| choice_agent(AgentKind::Claude, "claude", &[api], r);
    let cop = || {
        choice_agent(
            AgentKind::Copilot,
            "copilot",
            &[("api.githubcopilot.com", 443)],
            Rules::default(),
        )
    };
    let deny = rule_with(|r| r.other_tools = Deny);
    let ask = rule_with(|r| r.commands = Ask);
    let plain_f = with_pc(&[], &[("", cop())]);
    let plain = last_of(&plain_f);
    let c2 = [("", cop()), ("/srv/one", cop())];
    let p_deny = ("/srv/one", cl(deny.clone()), "rules.other_tools");
    let one_deny = with_pc(std::slice::from_ref(&p_deny), &c2);
    let one_ask = with_pc(&[("/srv/one", cl(ask), "rules.commands")], &c2);
    let two_deny = with_pc(
        &[p_deny.clone(), ("/srv/two", cl(deny), "rules.other_tools")],
        &[("", cop()), ("/srv/one", cop()), ("/srv/two", cop())],
    );
    let team = |e: &[(&str, u16)]| choice_agent(AgentKind::Claude, "team", e, Rules::default());
    let acct_plain = last_of(&with_pc(&[], &[("", team(&[api, extra]))]));
    let acct_one = with_pc(
        &[p_deny],
        &[("", team(&[api, extra])), ("/srv/one", team(&[api]))],
    );
    // g, h, i, l fail before this change; j stays accepted.
    assert!(accepts(Some(&plain), &one_deny), "g");
    assert!(accepts(Some(&plain), &one_ask), "h");
    assert!(accepts(Some(&plain), &two_deny), "i");
    assert!(accepts(Some(&last_of(&one_ask)), &plain_f), "j");
    assert!(accepts(Some(&acct_plain), &acct_one), "l");
    // f. An acceptance JSON exactly as written before this change (sentences only) still covers both.
    let old_json: Value = serde_json::from_str(concat!(
        r#"{"kind":"claude","program":"/usr/local/bin/claude","args":null,"network":["api.anthropic.com:443"],"#,
        r#""commands_egress":[],"data":"/srv/workroom","tools":[],"extra_ro":[],"sign_in":null,"sign_in_none":false,"#,
        r#""rules":["edits=ask","commands=ask","other_tools=ask","read_commands=allow"],"projects":[],"#,
        r#""choices":["GitHub Copilot CLI: /usr/local/bin/copilot; no sign-in file; connects only to api.githubcopilot.com:443"],"#,
        r#""new_work":null,"each_project":{},"intake":[],"searches":null,"mcp":[]}"#,
    )).unwrap();
    assert_eq!(old_json, plain.facts, "f matches current JSON");
    let old = Last {
        facts: old_json,
        ..plain
    };
    assert!(
        accepts(Some(&old), &plain_f) && accepts(Some(&old), &one_deny),
        "f"
    );
}

#[test]
fn a_projects_second_agent_that_differs_or_widens_asks_again() {
    let cop_api = ("api.githubcopilot.com", 443);
    let extra = ("extra.example", 443);
    let cl = |r| {
        choice_agent(
            AgentKind::Claude,
            "claude",
            &[("api.anthropic.com", 443)],
            r,
        )
    };
    let cop = |e: &[(&str, u16)]| choice_agent(AgentKind::Copilot, "copilot", e, Rules::default());
    let with_one = |dir, p| {
        with_pc(
            &[(dir, cl(Rules::default()), "rules.other_tools")],
            &[("", cop(&[cop_api])), (dir, p)],
        )
    };
    let asks = |last: &Last, now: &Facts, label| {
        let s = status_of(Some(last), now);
        let c = s["changed"].as_array().unwrap();
        assert!(
            s["accepted"] == false && c.iter().any(|x| x == "the other agents a task can run"),
            "{label}: {c:?}"
        );
    };
    let plain = last_of(&with_pc(&[], &[("", cop(&[cop_api]))]));
    let other_prog = || {
        let mut a = cop(&[cop_api]);
        a.program = "/usr/local/bin/other".into();
        a.program_named = a.program.clone();
        a
    };
    // a. Wider network; b. Another program or sign-in file; c. No accepted line for this agent.
    asks(&plain, &with_one("/srv/one", cop(&[cop_api, extra])), "a");
    asks(&plain, &with_one("/srv/one", other_prog()), "b program");
    let dir = scratch("choice-sign-in");
    let login = dir.join("creds.json");
    std::fs::write(&login, "{}").unwrap();
    let mut with_login = cop(&[cop_api]);
    with_login.login_file = Some(login);
    asks(&plain, &with_one("/srv/one", with_login), "b sign-in");
    let _ = std::fs::remove_dir_all(dir);
    let agy = choice_agent(
        AgentKind::Antigravity,
        "antigravity",
        &[extra],
        Rules::default(),
    );
    asks(&plain, &with_one("/srv/one", agy.clone()), "c");
    // New agent offered both without a place and in a project getting its first own setting.
    let agy_both = with_pc(
        &[("/srv/one", cl(Rules::default()), "rules.other_tools")],
        &[
            ("", cop(&[cop_api])),
            ("/srv/one", cop(&[cop_api])),
            ("", agy.clone()),
            ("/srv/one", agy),
        ],
    );
    asks(&plain, &agy_both, "c both");
    // Different words to start the agent (`agent.args`).
    let mut other_args = cop(&[cop_api]);
    other_args.args.push("--yolo".into());
    asks(&plain, &with_one("/srv/one", other_args), "args");
    // e. Crafted folder or id names never make two different agents look the same.
    for fake_dir in ["/srv/x: runs /usr/local/bin/other", "/srv/a in /srv/b"] {
        asks(&plain, &with_one(fake_dir, other_prog()), "e folder");
    }
    let tc = |id| choice_agent(AgentKind::Copilot, id, &[cop_api], Rules::default());
    let tp = last_of(&with_pc(&[], &[("", tc("team in /srv/one"))]));
    let ts = [("", tc("team in /srv/one")), ("/srv/one", tc("team"))];
    let tn = with_pc(
        &[("/srv/one", cl(Rules::default()), "rules.other_tools")],
        &ts,
    );
    asks(&tp, &tn, "e");
    // k. A project that already had own settings when accepted, with fewer places: widening asks.
    let own = |pe| {
        with_pc(
            &[("/srv/own", cl(Rules::default()), "rules.commands")],
            &[("", cop(&[cop_api, extra])), ("/srv/own", cop(pe))],
        )
    };
    asks(&last_of(&own(&[cop_api])), &own(&[cop_api, extra]), "k");
}

#[test]
fn a_projects_first_looser_setting_asks_with_or_without_a_second_agent() {
    let (api, cop_api) = (("api.anthropic.com", 443), ("api.githubcopilot.com", 443));
    let cl = |e: &[(&str, u16)], r| choice_agent(AgentKind::Claude, "claude", e, r);
    let cop = || choice_agent(AgentKind::Copilot, "copilot", &[cop_api], Rules::default());
    let edits = cl(&[api], rule_with(|r| r.edits = agent::rules::Answer::Allow));
    let mut tool = cl(&[api], Rules::default());
    tool.tools = vec!["/opt/node".into()];
    let place = cl(&[api, ("example.com", 443)], Rules::default());
    let two = [("", cop()), ("/srv/one", cop())];
    // d. Each looser first own setting asks, without and with a second agent, and does not blame choices.
    for (n, label) in [(0, "alone"), (1, "with second")] {
        let plain = last_of(&with_pc(&[], &two[..n]));
        for (agent, key) in [
            (edits.clone(), "rules.edits"),
            (tool.clone(), "agent.tools"),
            (place.clone(), "agent.egress"),
        ] {
            let now = with_pc(&[("/srv/one", agent, key)], &two[..n * 2]);
            let s = status_of(Some(&plain), &now);
            assert_eq!(
                (&s["accepted"], &s["changed"]),
                (&json!(false), &json!(["the settings of a project"])),
                "{label} {key}"
            );
        }
    }
}

#[test]
fn an_accepted_goal_reach_covers_the_same_project_only() {
    let accepted = |f: &Facts| Last {
        action: "consent.accept".into(),
        ts: 1,
        hash: hash(f),
        version: VERSION,
        facts: f.to_json(),
    };
    let goal = accepted(&facts().with_messages("goal").with_sessions("goal"));
    // Same project only, for messages, for reading or both: narrower, so the acceptance of the goal covers it.
    for narrower in [
        facts().with_messages("project").with_sessions("goal"),
        facts().with_messages("goal").with_sessions("project"),
        facts().with_messages("project").with_sessions("project"),
        facts().with_messages("project"),
        facts(),
    ] {
        assert!(accepts(Some(&goal), &narrower), "{:?}", narrower.intake);
    }
    // The other way is wider: an acceptance of the project only asks again for the goal.
    let project = accepted(&facts().with_messages("project").with_sessions("project"));
    for wider in [
        facts().with_messages("project").with_sessions("goal"),
        facts().with_messages("goal").with_sessions("project"),
    ] {
        assert!(!accepts(Some(&project), &wider), "{:?}", wider.intake);
    }
    // Family is not weighed against the goal: it asks again.
    assert!(!accepts(Some(&goal), &facts().with_sessions("family")));
}

#[test]
fn where_searches_go_is_said_and_another_place_asks_again() {
    use crate::settings::web_search::{own_address, Service};
    let own = |at: &str| Service::Searxng(own_address(at).unwrap());
    let to = |service: &Service| facts().with_searches(Some(service));
    let accepted = |f: &Facts| Last {
        action: "consent.accept".into(),
        ts: 1,
        hash: hash(f),
        version: VERSION,
        facts: f.to_json(),
    };
    let exa = accepted(&to(&Service::Exa));
    assert!(render(&to(&Service::Exa)).contains("leave this computer and go to Exa (mcp.exa.ai)"));
    assert!(accepts(Some(&exa), &to(&Service::Exa)));
    // Off sends less: what was accepted covers it, and the text names no service.
    assert!(accepts(Some(&exa), &facts()));
    assert!(!render(&facts()).contains("search leave"));
    let home = own("http://127.0.0.1:8888");
    for other in [&Service::Parallel, &home] {
        assert!(!accepts(Some(&exa), &to(other)), "{other:?}");
        assert_eq!(
            status_of(Some(&exa), &to(other))["changed"],
            json!(["where web searches go"])
        );
    }
    let mine = accepted(&to(&home));
    assert!(!accepts(Some(&mine), &to(&own("http://searx.example/"))));
    // From off to a service asks too.
    assert!(!accepts(Some(&accepted(&facts())), &to(&Service::Exa)));
}

/// A key lets agents do more, so giving a tool one asks again, and so does another organization for it. Taking either
/// away does not, nor does another key in place of the old one, which is in no fact.
#[test]
fn a_key_for_a_tool_asks_again_and_one_taken_away_does_not() {
    let with = |header: &str, orgs: &[&str]| {
        let orgs: Vec<String> = orgs.iter().map(|o| o.to_string()).collect();
        let tool =
            agent::mcp::McpServer::parse("search", "", &[], &[], "https://mcp.example.com/mcp");
        facts().with_mcp(&[tool.unwrap().with_key(header, &orgs).unwrap()])
    };
    let none = with("", &[]);
    let one = with("authorization", &["shop"]);
    let two = with("authorization", &["default", "shop"]);
    assert!(!covers(&none.to_json(), &one));
    assert!(!covers(&one.to_json(), &two));
    for less in [&one, &none] {
        assert!(covers(&two.to_json(), less));
    }
    assert!(covers(&one.to_json(), &one));
}

/// Until Workroom reached a service itself, its line said that its place joins the task's network. An agent can do less
/// now, so what was accepted then still holds, for that very address and nothing else.
#[test]
fn a_service_accepted_before_workroom_reached_it_itself_is_still_accepted() {
    use agent::mcp::McpServer;
    let service = |url: &str| McpServer::parse("search", "", &[], &[], url).unwrap();
    let was = |line: &str| {
        let mut then = facts()
            .with_mcp(&[service("https://mcp.example.com/mcp")])
            .to_json();
        then["mcp"] = json!([line]);
        then
    };
    let old = was(
        "search: the remote server https://mcp.example.com/mcp; adds mcp.example.com:443 to the network of a task \
         whose agent uses it",
    );
    assert!(covers(
        &old,
        &facts().with_mcp(&[service("https://mcp.example.com/mcp")])
    ));
    for other in [
        "https://mcp.example.com/mcp2",
        "https://mcp.example.org/mcp",
    ] {
        assert!(
            !covers(&old, &facts().with_mcp(&[service(other)])),
            "{other}"
        );
    }
    // A program whose words read like one is compared whole.
    let program = |n: &str| {
        let words = ["x: the remote server y".to_string()];
        McpServer::parse(
            "docs",
            "/p",
            &words,
            &[("N".to_string(), n.to_string())],
            "",
        )
        .unwrap()
    };
    let then = facts().with_mcp(&[program("1")]).to_json();
    assert!(covers(&then, &facts().with_mcp(&[program("1")])));
    assert!(!covers(&then, &facts().with_mcp(&[program("2")])));
}
