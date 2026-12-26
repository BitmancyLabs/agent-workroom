//! The files of an organization and the layout beside them.

use super::*;

#[test]
fn a_workflow_is_checked_against_its_organization_and_a_wrong_one_is_left_out_alone() {
    let root = scratch("org");
    let folder = folder_of(&root, orgs::DEFAULT);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::create_dir_all(root.join("agents")).unwrap();
    std::fs::create_dir_all(root.join("prompts")).unwrap();
    // With no file there is the built-in one, and it is the default.
    let all = list(&root, orgs::DEFAULT);
    assert_eq!(all.len(), 1);
    assert!(all[0].builtin() && all[0].id == BUILTIN && all[0].read.is_ok());
    assert_eq!(default_of(&root, orgs::DEFAULT), BUILTIN);

    // The agent and the prompt it names are not there yet.
    let wrong = save(&root, orgs::DEFAULT, "build-and-check", FULL).unwrap_err();
    assert!(first(&wrong).contains("agent \"builder\""), "{wrong:?}");
    assert!(
        !file_of(&root, orgs::DEFAULT, "build-and-check").exists(),
        "a refused text is not written"
    );
    std::fs::write(
        root.join("agents/builder.md"),
        "---\nname: Builder\nkind: claude\n---\nBuild.\n",
    )
    .unwrap();
    let wrong = save(&root, orgs::DEFAULT, "build-and-check", FULL).unwrap_err();
    assert!(first(&wrong).contains("there is no such file"), "{wrong:?}");
    std::fs::write(root.join("prompts/build.md"), "Build it.\n").unwrap();
    let (file, parsed) = save(&root, orgs::DEFAULT, "build-and-check", FULL).unwrap();
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        FULL,
        "the text is written as it was given"
    );
    assert_eq!(parsed.warnings, []);

    // A prompt that is a link out of the folder is not read, whatever its name says.
    let outside = scratch("outside");
    std::fs::write(outside.join("secret.md"), "x").unwrap();
    std::os::unix::fs::symlink(outside.join("secret.md"), root.join("prompts/link.md")).unwrap();
    std::os::unix::fs::symlink(&outside, root.join("prompts/far")).unwrap();
    for path in ["prompts/link.md", "prompts/far/secret.md"] {
        let text = FULL.replace("prompts/build.md", path);
        let wrong = save(&root, orgs::DEFAULT, "build-and-check", &text).unwrap_err();
        assert!(
            first(&wrong).contains("leads out of the organization's folder"),
            "{path}: {wrong:?}"
        );
    }
    // A link that stays inside is a file of the folder.
    std::os::unix::fs::symlink(root.join("prompts/build.md"), root.join("prompts/same.md"))
        .unwrap();
    assert!(prompt_in(&root, orgs::DEFAULT, "prompts/same.md").is_ok());
    assert!(prompt_in(&root, orgs::DEFAULT, "orgs/other/prompts/x.md")
        .unwrap_err()
        .contains("another organization"));
    // Nor through a link whose own name does not say so.
    std::fs::create_dir_all(root.join("orgs/other/prompts")).unwrap();
    std::fs::write(root.join("orgs/other/prompts/x.md"), "theirs").unwrap();
    std::os::unix::fs::symlink(root.join("orgs/other/prompts"), root.join("prompts/theirs"))
        .unwrap();
    std::os::unix::fs::symlink("../orgs/other/prompts/x.md", root.join("prompts/one.md")).unwrap();
    for path in ["prompts/theirs/x.md", "prompts/one.md"] {
        assert!(
            prompt_in(&root, orgs::DEFAULT, path)
                .unwrap_err()
                .contains("into another organization's folder"),
            "{path}"
        );
    }
    // Their own folder is theirs to name.
    assert!(prompt_in(&root.join("orgs/other"), "other", "prompts/x.md").is_ok());
    assert!(prompt_in(&root, orgs::DEFAULT, "prompts").is_err());
    std::fs::write(
        root.join("prompts/long.md"),
        "x".repeat(agent_files::MAX_INSTRUCTIONS + 1),
    )
    .unwrap();
    assert!(prompt_in(&root, orgs::DEFAULT, "prompts/long.md")
        .unwrap_err()
        .contains("longer"));

    // Files by hand: one wrong, one with the built-in one's name, one .yml, and things that are no workflow.
    std::fs::write(folder.join("plain.yaml"), PLAIN).unwrap();
    std::fs::write(
        folder.join("broken.yaml"),
        PLAIN.replace("id: plain", "id: broken\nrules: allow"),
    )
    .unwrap();
    std::fs::write(
        folder.join("simple.yaml"),
        PLAIN.replace("id: plain", "id: simple"),
    )
    .unwrap();
    std::fs::write(
        folder.join("old.yml"),
        PLAIN.replace("id: plain", "id: old"),
    )
    .unwrap();
    std::fs::write(folder.join("Not Ok.yaml"), PLAIN).unwrap();
    std::fs::write(folder.join("README.md"), "notes").unwrap();
    std::fs::write(folder.join(".hidden.yaml"), "x").unwrap();
    let all = list(&root, orgs::DEFAULT);
    let seen: Vec<(&str, bool)> = all
        .iter()
        .map(|l| (l.id.as_str(), l.read.is_ok()))
        .collect();
    assert_eq!(
        seen,
        [
            ("simple", true),
            ("Not Ok", false),
            ("broken", false),
            ("build-and-check", true),
            ("old", false),
            ("plain", true),
            ("simple", false)
        ]
    );
    let why = |i: usize| all[i].usable().unwrap_err();
    assert!(why(1).contains("file name"), "{}", why(1));
    assert!(why(2).contains("\"rules\" is not a key"), "{}", why(2));
    assert!(why(4).contains("not .yml"), "{}", why(4));
    assert!(why(6).contains("built-in"), "{}", why(6));
    assert_eq!(all[5].sha, ledger::hex::sha256_hex(PLAIN));
    // By id: the built-in one is never the file of its name; a name that is no id finds nothing.
    assert!(load(&root, orgs::DEFAULT, BUILTIN).unwrap().builtin());
    assert!(load(&root, orgs::DEFAULT, "plain").unwrap().read.is_ok());
    assert!(load(&root, orgs::DEFAULT, "broken").unwrap().read.is_err());
    for none in ["nobody", "../plain", "Not Ok", "", ".hidden"] {
        assert!(load(&root, orgs::DEFAULT, none).is_none(), "{none}");
    }
    assert!(first(&save(&root, orgs::DEFAULT, "simple", PLAIN).unwrap_err()).contains("built-in"));
    assert!(save(&root, orgs::DEFAULT, "../x", PLAIN).is_err());
    // The agent's file taken away: the workflow that names it says so and is not used; the others still load.
    std::fs::remove_file(root.join("agents/builder.md")).unwrap();
    assert!(load(&root, orgs::DEFAULT, "build-and-check")
        .unwrap()
        .read
        .is_err());
    assert!(load(&root, orgs::DEFAULT, "plain").unwrap().read.is_ok());
    // An organization's default.yaml is what its new tasks get.
    std::fs::write(
        folder.join("default.yaml"),
        PLAIN.replace("id: plain", "id: default"),
    )
    .unwrap();
    assert_eq!(default_of(&root, orgs::DEFAULT), ORG_DEFAULT);
    // Another organization has its own folder, agents and prompts.
    assert_eq!(
        folder_of(&root, "newsroom"),
        root.join("orgs/newsroom/workflows")
    );
    assert_eq!(list(&root, "newsroom").len(), 1);
    assert_eq!(default_of(&root, "newsroom"), BUILTIN);
    assert!(std::fs::read_dir(&folder)
        .unwrap()
        .flatten()
        .all(|e| !e.file_name().to_string_lossy().ends_with(".new")));
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&outside);
}

/// A workflow for one workspace: the word is read, its workspace must be one that can be used, and it names everybody's
/// agents and that workspace's own; one that is for everybody names everybody's alone.
#[test]
fn a_workflow_may_be_for_a_workspace_and_names_no_other_ones_agent() {
    let root = scratch("whose");
    let put = |file: &str, text: &str| {
        let at = root.join("orgs/tea").join(file);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    };
    put("org.md", "---\nschema_version: 1\nname: Tea\n---\n");
    for (id, more) in [
        ("marketing", ""),
        ("research", ""),
        ("odd", "rules.odd: ask\n"),
    ] {
        let text = format!("---\nschema_version: 1\nname: The {id} lab\n{more}---\n");
        put(&format!("workspaces/{id}/workspace.md"), &text);
    }
    let own = |org: &str, id: &str| crate::workspaces::folder_of(&root, org).join(id);
    std::os::unix::fs::symlink(own("tea", "research"), own("tea", "linked")).unwrap();
    for (id, its) in [
        ("ann", ""),
        ("mia", "workspace: marketing\n"),
        ("rex", "workspace: research\n"),
    ] {
        let text = format!("---\nname: {id}\nkind: claude\n{its}---\nWork.\n");
        put(&format!("agents/{id}.md"), &text);
    }
    let text = |workspace: &str, step: &str, schedule: &str| {
        format!(
            "schema: 1\nid: letter\nname: Letter\n{workspace}start: write\nsteps:\n  - id: write\n    name: Write\n    \
             category: active\n    agent: {step}\nschedules:\n  - id: weekly\n    cron: \"0 9 * * 1\"\n    title: Letter\n    \
             project: letters\n    agent: {schedule}\n"
        )
    };
    let wrong = |workspace: &str, step: &str, schedule: &str| -> Vec<(usize, String)> {
        match save(&root, "tea", "letter", &text(workspace, step, schedule)) {
            Ok(_) => Vec::new(),
            Err(said) => said.into_iter().map(|s| (s.line, s.text)).collect(),
        }
    };
    let marketing = "workspace: marketing\n";
    assert_eq!(wrong("", "ann", "ann"), []);
    assert_eq!(wrong(marketing, "mia", "ann"), []);
    assert_eq!(wrong(marketing, "ann", "mia"), []);
    let l = load(&root, "tea", "letter").unwrap();
    assert_eq!(l.usable().unwrap().workspace, "marketing");
    assert_eq!(l.usable().unwrap().json()["workspace"], "marketing");
    // At the line of the step, or of the schedule, that names it.
    for (workspace, line, whose) in [
        ("", 6, "the whole organization"),
        (marketing, 7, "\"The marketing lab\""),
    ] {
        let said = wrong(workspace, "rex", "ann");
        assert!(said.len() == 1 && said[0].0 == line, "{said:?}");
        assert!(
            said[0].1.contains("for the workspace \"The research lab\""),
            "{said:?}"
        );
        assert!(said[0].1.contains(whose), "{said:?}");
        let said = wrong(workspace, "ann", "rex");
        assert!(said.len() == 1 && said[0].0 > line, "{said:?}");
        assert!(
            said[0].1.starts_with("schedule weekly: agent \"rex\""),
            "{said:?}"
        );
    }
    // A workspace that is not there, is another organization's, is wrong, or is a link.
    let other = own("milk", "dairy");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(
        other.join("workspace.md"),
        "---\nschema_version: 1\nname: Dairy\n---\n",
    )
    .unwrap();
    for (id, why) in [
        ("gone", "no workspace"),
        ("dairy", "no workspace"),
        ("odd", "rules.odd"),
        ("linked", "is a link"),
        ("Big Lab", "is the id of a workspace"),
    ] {
        let said = wrong(&format!("workspace: {id}\n"), "ann", "ann");
        assert!(said.len() == 1 && said[0].0 == 4, "{id}: {said:?}");
        assert!(said[0].1.contains(why), "{id}: {said:?}");
    }
    // `default.yaml` is what every project of the organization gets.
    let default = text(marketing, "ann", "ann").replace("id: letter", "id: default");
    let said = save(&root, "tea", "default", &default).unwrap_err();
    assert!(said.len() == 1 && said[0].line == 4, "{said:?}");
    assert!(said[0].text.contains("for no workspace"), "{said:?}");
}

#[test]
fn the_layout_is_a_side_file_that_changes_nothing_else() {
    let root = scratch("layout");
    let w = parse("plain", PLAIN).unwrap().workflow;
    assert_eq!(
        read_layout(&root, orgs::DEFAULT, &w),
        (Positions::new(), None)
    );
    // A step the workflow does not have is passed over.
    let asked = json!({"todo": {"x": 10, "y": -20.5}, "done": {"x": 300, "y": 0}, "gone": {"x": 1, "y": 1}});
    let p = positions_of(&w, &asked).unwrap();
    assert_eq!(p.len(), 2);
    let file = write_layout(&root, orgs::DEFAULT, "plain", &p).unwrap();
    assert_eq!(file, root.join("workflows/.layout/plain.json"));
    let stored: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(
        stored,
        json!({"schema": 1, "positions": {"todo": {"x": 10.0, "y": -20.5}, "done": {"x": 300.0, "y": 0.0}}})
    );
    assert_eq!(read_layout(&root, orgs::DEFAULT, &w), (p.clone(), None));
    // The side file is not a workflow of the folder.
    assert_eq!(list(&root, orgs::DEFAULT).len(), 1);
    for bad in [
        json!({"todo": {"x": "left", "y": 0}}),
        json!({"todo": {"x": 1}}),
        json!({"todo": {"x": 1e9, "y": 0}}),
        json!([1, 2]),
    ] {
        assert!(positions_of(&w, &bad).is_err(), "{bad}");
    }
    // A wrong file gives no positions and says why; a file with a step from before keeps the rest.
    std::fs::write(&file, "{not json").unwrap();
    let (none, why) = read_layout(&root, orgs::DEFAULT, &w);
    assert!(none.is_empty() && why.unwrap().contains("not JSON"));
    std::fs::write(&file, "{\"schema\": 2, \"positions\": {}}").unwrap();
    assert!(read_layout(&root, orgs::DEFAULT, &w)
        .1
        .unwrap()
        .contains("schema"));
    std::fs::write(&file, "{\"schema\": 1, \"positions\": {\"was\": {\"x\": 1, \"y\": 1}, \"doing\": {\"x\": 5, \"y\": 6}}}").unwrap();
    let (kept, why) = read_layout(&root, orgs::DEFAULT, &w);
    assert_eq!((kept.len(), kept["doing"], why), (1, (5.0, 6.0), None));
    std::fs::remove_file(&file).unwrap();
    assert_eq!(read_layout(&root, orgs::DEFAULT, &w).0.len(), 0);
    let _ = std::fs::remove_dir_all(&root);
}
