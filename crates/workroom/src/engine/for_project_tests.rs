//! Area: Accounts and agents.
//!
//! What may be used for a project and what its new tasks get, from the files alone; and that whoever reads a named agent or
//! a workflow is known here with what it does. With agents at work: `tests/flow_workspace_own.py`.

use super::*;
use crate::test_script::{name_in_source, sources};

/// The organization `tea` with two workspaces that can be used, one that cannot, and these files.
fn tea(name: &str) -> testdir::TestDir {
    let root = testdir::TestDir::new("wr", name);
    put(&root, "org.md", "---\nschema_version: 1\nname: Tea\n---\n");
    bench(&root, "marketing", "Marketing", "");
    bench(&root, "research", "Research", "");
    bench(&root, "odd", "Odd", "rules.odd: ask\n");
    agent(&root, "ann", "Ann", "");
    agent(&root, "mia", "Mia", "marketing");
    flow(&root, "plain", "Plain", "");
    flow(&root, "letter", "Letter", "marketing");
    root
}

fn put(root: &Path, file: &str, text: &str) {
    let at = root.join("orgs/tea").join(file);
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(at, text).unwrap();
}

fn bench(root: &Path, id: &str, name: &str, more: &str) {
    let text = format!("---\nschema_version: 1\nname: {name}\n{more}---\n");
    put(root, &format!("workspaces/{id}/workspace.md"), &text);
}

/// The line that says whose a file is, or none for everybody's.
fn its(workspace: &str) -> String {
    match workspace {
        "" => String::new(),
        id => format!("workspace: {id}\n"),
    }
}

fn agent(root: &Path, id: &str, name: &str, workspace: &str) {
    let its = its(workspace);
    let text = format!("---\nname: {name}\nkind: claude\n{its}---\nWork.\n");
    put(root, &format!("agents/{id}.md"), &text);
}

fn flow(root: &Path, id: &str, name: &str, workspace: &str) {
    let its = its(workspace);
    let text = format!(
        "schema: 1\nid: {id}\nname: {name}\n{its}start: todo\nsteps:\n  - {{id: todo, name: To do, category: backlog}}\n"
    );
    put(root, &format!("workflows/{id}.yaml"), &text);
}

fn an_agent(root: &Path, id: &str) -> NamedAgent {
    agent_files::load(&crate::orgs::agents_of(root, "tea"), id).unwrap()
}

#[test]
fn the_first_of_task_project_workspace_and_organization_that_says_it_counts() {
    let words = |word: &'static str| [None, Some(word)];
    let mut seen = 0;
    for task in [None, Some(""), Some("t")] {
        for project in [None, Some(""), Some("p")] {
            for workspace in [Ok(""), Ok("w"), Err("broken")] {
                for org in words("o") {
                    let asked = std::cell::Cell::new(false);
                    let its = || {
                        asked.set(true);
                        workspace.map(str::to_string).map_err(str::to_string)
                    };
                    let got = first_said(task, project, its, org, "simple");
                    let want = match (task, project, workspace, org) {
                        (Some(t), ..) => Ok((t, SaidBy::Task)),
                        (None, Some(p), ..) => Ok((p, SaidBy::Project)),
                        (None, None, Err(why), _) => Err(why.to_string()),
                        (None, None, Ok("w"), _) => Ok(("w", SaidBy::Workspace)),
                        (None, None, Ok(_), Some(o)) => Ok((o, SaidBy::Organization)),
                        (None, None, Ok(_), None) => Ok(("simple", SaidBy::BuiltIn)),
                    };
                    let want = want.map(|(id, by)| Gets { id: id.into(), by });
                    assert_eq!(got, want, "{task:?} {project:?} {workspace:?} {org:?}");
                    // A broken workspace stands in nobody's way who has said it.
                    assert_eq!(asked.get(), task.is_none() && project.is_none());
                    seen += 1;
                }
            }
        }
    }
    assert_eq!(seen, 54);
}

#[test]
fn it_is_offered_in_the_projects_of_its_workspace_only() {
    let root = tea("for-project-may");
    let may = |put: &Put, org: &str, workspace: Option<&str>| {
        may_be_used(Some(&root), put, &At::project("Letters", org, workspace))
    };
    let (ann, mia) = (an_agent(&root, "ann"), an_agent(&root, "mia"));
    let letter = workflows::named_usable(&root, "tea", "letter").unwrap();
    for workspace in [None, Some("marketing"), Some("research"), Some("gone")] {
        assert_eq!(may(&Put::agent(&ann), "tea", workspace), Ok(()));
    }
    assert_eq!(may(&Put::agent(&mia), "tea", Some("marketing")), Ok(()));
    assert_eq!(
        may(&Put::workflow(&letter), "tea", Some("marketing")),
        Ok(())
    );
    assert_eq!(
        may(&Put::agent(&mia), "tea", Some("research")).unwrap_err(),
        "the named agent \"Mia\" is offered only in projects of the workspace \"Marketing\", and the project \"Letters\" \
         is in the workspace \"Research\""
    );
    assert_eq!(
        may(&Put::workflow(&letter), "tea", None).unwrap_err(),
        "the workflow \"Letter\" is offered only in projects of the workspace \"Marketing\", and the project \"Letters\" \
         is in no workspace"
    );
    // For a workspace that cannot be used, or that the organization has not, it is offered nowhere.
    for id in ["odd", "gone"] {
        agent(&root, "lost", "Lost", id);
        let why = may(&Put::agent(&an_agent(&root, "lost")), "tea", Some(id)).unwrap_err();
        assert!(why.contains("\"Lost\" cannot be used"), "{why}");
        assert!(why.contains(id), "{why}");
    }
    // The same id in another organization is another workspace.
    let why = may(&Put::agent(&mia), crate::orgs::DEFAULT, Some("marketing")).unwrap_err();
    assert!(why.contains("cannot be used"), "{why}");
}

#[test]
fn the_two_words_of_a_workspace_name_what_is_there_and_may_be_used() {
    let root = tea("for-project-words");
    let wrong = |agent: &str, workflow: &str| {
        let head = format!("agent: {agent}\nworkflow: {workflow}\n");
        bench(&root, "research", "Research", &head);
        let w = workspaces::load(&root, "tea", "research").expect("it stays usable");
        wrong_words(&root, "tea", &w)
    };
    assert_eq!(wrong("ann", "plain"), Vec::<String>::new());
    let said = wrong("mia", "letter");
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said[0].starts_with("agent: the named agent \"Mia\" is offered only"));
    assert!(said[1].starts_with("workflow: the workflow \"Letter\" is offered only"));
    for (said, word) in said.iter().zip(["agent", "workflow"]) {
        let who = format!("neither the task nor its project says which {word} it gets");
        assert!(said.ends_with(&who), "{said}");
    }
    let said = wrong("nobody", "nothing");
    assert!(
        said.len() == 2 && said[1].contains("no workflow \"nothing\""),
        "{said:?}"
    );
    // Who is for a workspace, and which workspaces name something: a file that is wrong counts with its word.
    agent(&root, "bad", "Bad", "marketing\nodd: 1");
    let held = what_is_for(&root, "tea", "marketing");
    assert_eq!(
        held,
        [
            "the named agent \"bad\"",
            "the named agent \"Mia\"",
            "the workflow \"Letter\""
        ]
    );
    assert_eq!(what_is_for(&root, "tea", "research"), Vec::<String>::new());
    wrong("ann", "plain");
    let naming = |id: &str| workspaces_naming(&root, "tea", id, |w| &w.agent);
    assert_eq!(naming("ann"), ["Research"]);
    let broken = "agent: ann\nworkflow: plain\nrules.odd: ask\n";
    bench(&root, "research", "Research", broken);
    assert_eq!(naming("ann"), ["Research"]);
    let flows = workspaces_naming(&root, "tea", "plain", |w| &w.workflow);
    assert_eq!(flows, ["Research"]);
    assert_eq!(naming("mia"), Vec::<String>::new());
}

#[test]
fn a_project_moves_only_where_what_it_names_for_itself_could_be_used() {
    let root = tea("for-project-moves");
    let settings = |more: &str| {
        let file = root.join("config.toml");
        let text =
            format!("[projects.\"/srv/x\"]\norg = \"tea\"\nworkspace = \"marketing\"\n{more}");
        std::fs::write(&file, text).unwrap();
        Settings::load_from(Some(file)).unwrap()
    };
    let goes = |more: &str, org: &str, workspace: Option<&str>, lead: &str| {
        may_move(
            Some(&root),
            &settings(more),
            "/srv/x",
            (org, workspace),
            lead,
        )
    };
    let away = [("tea", Some("research")), ("tea", None), ("default", None)];
    let flow = "workflow = \"letter\"\n";
    let hook = "[hooks.post]\nproject = \"/srv/x\"\nworkflow = \"letter\"\n";
    for (org, workspace) in away {
        assert_eq!(goes("", org, workspace, ""), Ok(()));
        // Each is said in words, and as the place where it is changed. The words are the page's too: no command in them.
        let stands = |more: &str, lead: &str, said: &str, what: &str, id: &str| {
            let why = goes(more, org, workspace, lead).unwrap_err();
            assert!(
                why.text.contains(said) && why.text.contains("first"),
                "{why:?}"
            );
            assert!(!why.text.contains("workroom config"), "{why:?}");
            assert_eq!(why.change, Some(json!({"what": what, "id": id})));
        };
        stands(
            flow,
            "",
            "\"letter\" for its new tasks",
            "workflow",
            "letter",
        );
        let lead = "coordinator runs as the named agent \"mia\"";
        stands("", "mia", lead, "coordinator", "mia");
        stands(hook, "", "the webhook \"post\"", "webhook", "post");
    }
    let all = format!("{flow}{hook}");
    assert_eq!(goes(&all, "tea", Some("marketing"), "mia"), Ok(()));
    // Everybody's goes anywhere in its organization, and what is gone already is no worse elsewhere in it.
    let plain = "workflow = \"plain\"\n";
    assert_eq!(goes(plain, "tea", Some("research"), "ann"), Ok(()));
    assert_eq!(goes("workflow = \"gone\"\n", "tea", None, "gone"), Ok(()));
    assert!(goes(plain, "default", None, "").is_err());
}

/// Why a function reads a named agent's or a workflow's file.
enum Reads {
    /// To put it to new use for a project: it asks the one rule.
    Asks,
    /// For something else, which is said here.
    Not(&'static str),
}
use Reads::{Asks, Not};

#[rustfmt::skip]
const READS: [(&str, &str, Reads); 64] = [
    ("api/apart.rs", "workflows_elsewhere", Not("a list of workflows")),
    ("config_cli.rs", "change_project_workflow", Asks),
    ("config_cli.rs", "schedules_main", Asks),
    ("config_cli.rs", "workflows_main", Not("a list of an organization's")),
    ("engine/account_users.rs", "named_agent_file", Not("what an agent's file says of its account")),
    ("engine/actions/agents.rs", "put_step_agent", Not("work under way: the agent of a step of the version the task follows")),
    ("engine/actions/agents.rs", "reply_to", Not("who answers in a task under way")),
    ("engine/actions/by_lead.rs", "agent_hears", Not("whether the agent of a task under way is given messages")),
    ("engine/actions/room.rs", "limits_now", Not("the limits of a workflow that tasks are on")),
    ("engine/agent_notes.rs", "notes_of", Not("an agent's notes")),
    ("engine/agent_notes.rs", "put_note", Not("an agent's notes")),
    ("engine/agent_notes.rs", "life_there", Not("an agent's notes")),
    ("engine/agent_pause.rs", "paused_by_file", Not("whether an agent is paused")),
    ("engine/agent_stop.rs", "agent_meant", Not("which agent is stopped")),
    ("engine/agent_stop.rs", "named_agents_shown", Not("a list of an organization's")),
    ("engine/agent_stop.rs", "agent_anew", Not("a task under way goes on as its own agent")),
    ("engine/agents_page.rs", "named_agent", Not("the reader itself")),
    ("engine/agents_page.rs", "named_agents", Not("a list of an organization's")),
    ("engine/budgets.rs", "budget_name", Not("the workflow's name, for a sentence")),
    ("engine/chats.rs", "carry_chat", Not("what fills the form of a new task, which asks as it is made")),
    ("engine/examples.rs", "add_workflow_example", Not("which files are there already")),
    ("engine/for_project.rs", "wrong_word", Asks),
    ("engine/for_project.rs", "what_is_for", Not("what stands in the way of a workspace's removal")),
    ("engine/for_project.rs", "may_move", Asks),
    ("engine/for_project.rs", "usual_agent_refused", Asks),
    ("engine/for_project.rs", "agent_for_project", Asks),
    ("engine/for_project.rs", "new_tasks_get", Asks),
    ("engine/from_message.rs", "first_agent", Not("what fills the form of a new task, which asks as it is made")),
    ("engine/given.rs", "make_each_other", Not("which workflows go to a workspace together")),
    ("engine/given.rs", "files_in_the_way", Not("which workflows use one that is to be given to a workspace")),
    ("engine/intake.rs", "schedules_found", Not("every schedule there is: each is asked as it is shown and as it makes a task")),
    ("engine/intake.rs", "hook_project", Asks),
    ("engine/intake.rs", "hook_save", Asks),
    ("engine/lead_choices.rs", "workflow_problem", Not("the agents of a workflow's steps, whose callers ask for the workflow")),
    ("engine/lead_choices.rs", "lead_choices", Asks),
    ("engine/lead_choices.rs", "lead_chosen", Asks),
    ("engine/leads.rs", "set_coordinator", Asks),
    ("engine/mcp.rs", "agents_to_change", Not("which agents have a tool")),
    ("engine/new_task.rs", "named_of_new_task", Asks),
    ("engine/new_task.rs", "step_accounts", Not("the agents of the version a task is made on")),
    ("engine/orgs.rs", "named_agents_for", Asks),
    ("engine/orgs.rs", "remove_org_files", Not("what is removed")),
    ("engine/prompts.rs", "used_by", Not("which steps name a prompt")),
    ("engine/room_project.rs", "agents_for_room", Asks),
    ("engine/rooms.rs", "create_room", Asks),
    ("engine/suggestions.rs", "may_suggest_for", Not("what a task's agent may suggest")),
    ("engine/suggestions.rs", "list_agent_notes", Not("the notes an agent may read")),
    ("engine/suggestions.rs", "agent_seen", Not("the notes of an agent")),
    ("engine/task_agent.rs", "tools_of_task", Not("the tools of a task's own agent")),
    ("engine/track.rs", "unread", Not("how agents have done")),
    ("engine/track.rs", "note_agent_folders", Not("how agents have done")),
    ("engine/trials.rs", "tasks_to_try", Not("a list, whose tasks are asked by `not_again`")),
    ("engine/workflows.rs", "load_workflow", Not("the reader itself")),
    ("engine/workflows.rs", "place_new_task", Asks),
    ("engine/workflows.rs", "first_steps_agent", Not("what fills the form of a new task, which asks as it is made")),
    ("engine/workflows.rs", "workflows_view", Not("a list of an organization's")),
    ("engine/workflows.rs", "workflows_for_project", Asks),
    ("engine/workflows.rs", "workflow_view", Not("one workflow as it is")),
    ("engine/workflows.rs", "set_workflow_layout", Not("where its steps are drawn")),
    ("engine/workflows.rs", "set_project_workflow", Asks),
    ("engine/workflows.rs", "board", Not("the board of tasks that are on it")),
    ("engine/writer.rs", "next_agent", Not("who writes next in a task under way")),
    ("engine/writer.rs", "called", Not("the name of a task's agent")),
    ("engine/writer.rs", "cannot_run", Not("whether a task's agent can take its next turn")),
];

/// The calls that read one, and those that ask. A new way to read one belongs in the first list.
const READ: [&str; 11] = [
    "named_agent(",
    "named_agents(",
    "load_workflow(",
    "first_steps_agent(",
    "agent_files::load(",
    "agent_files::list(",
    "agent_files::find(",
    "agent_files::find_with_learned(",
    "workflows::load(",
    "workflows::list(",
    "workflows::named_usable(",
];
const ASK: [&str; 4] = [
    "may_be_used(",
    "agent_for_project(",
    "agents_for_room(",
    "may_move(",
];

/// Whether the line calls one of these: the whole word, and not where it is made.
fn calls(line: &str, words: &[&str]) -> bool {
    words.iter().any(|word| {
        line.match_indices(word).any(|(at, _)| {
            let before = &line[..at];
            !before.ends_with("fn ") && !before.ends_with(|c: char| c.is_alphanumeric() || c == '_')
        })
    })
}

/// The functions of a source that read one, by name, and whether each asks. A function in another one is one by itself.
fn readers(source: &str) -> Vec<(String, bool)> {
    let code = source.split("#[cfg(test)]\nmod ").next().unwrap();
    let mut all = vec![(String::new(), false, false)];
    for line in code.lines().filter(|l| !l.trim_start().starts_with("//")) {
        if let Some((before, rest)) = line.split_once("fn ") {
            let named = rest.split(['(', '<']).next().unwrap_or("");
            let one = !named.is_empty() && named.chars().all(|c| c.is_alphanumeric() || c == '_');
            if one && (before.is_empty() || before.ends_with([' ', '('])) {
                all.push((named.to_string(), false, false));
            }
        }
        let now = all.last_mut().unwrap();
        now.1 |= calls(line, &READ);
        now.2 |= calls(line, &ASK);
    }
    let read = all.into_iter().filter(|(_, reads, _)| *reads);
    read.map(|(name, _, asks)| (name, asks)).collect()
}

/// What is wrong with a source's readers, by the table.
fn wrong_in(file: &str, source: &str) -> Vec<String> {
    let known = |name: &str| READS.iter().find(|(f, n, _)| *f == file && *n == name);
    let found = readers(source).into_iter();
    found
        .filter_map(|(name, asks)| match known(&name) {
            None => Some(format!("{file}: {name} reads one and is not named here")),
            Some((_, _, Asks)) if !asks => Some(format!("{file}: {name} does not ask")),
            _ => None,
        })
        .collect()
}

#[test]
fn whoever_puts_an_agent_or_a_workflow_to_use_for_a_project_asks() {
    let (mut folders, mut read, mut wrong) = (sources(), Vec::new(), Vec::new());
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let file = name_in_source(&path);
            // The files' own readers are below the engine, and pick nothing for a project.
            let own =
                file.starts_with("workflows/") || file == "orgs.rs" || file == "agent_files.rs";
            if !file.ends_with(".rs")
                || file.ends_with("tests.rs")
                || file.contains("/tests/")
                || own
            {
                continue;
            }
            let source = std::fs::read_to_string(&path).unwrap();
            wrong.extend(wrong_in(&file, &source));
            let found = readers(&source).into_iter();
            read.extend(found.map(|(name, _)| (file.clone(), name)));
        }
    }
    for (file, name, reads) in &READS {
        if !read.iter().any(|(f, n)| f == file && n == name) {
            wrong.push(format!("{file}: {name} reads none any more"));
        }
        assert!(!matches!(reads, Not("")), "{file}: {name} has no reason");
    }
    assert!(
        wrong.is_empty(),
        "a named agent or a workflow may be for one workspace: whoever puts it to new use for a project asks \
         `for_project::may_be_used`, or says here what else it reads it for: {wrong:#?}"
    );
    // A new place that picks one is refused, and so is one that stops asking.
    let new = "fn hand_over(&self) {\n    let a = agents_page::named_agent(org, id)?;\n}\n";
    assert_eq!(wrong_in("engine/tasks.rs", new).len(), 1);
    let quiet = "    fn hook_project(&self) {\n        self.load_workflow(org, id)\n    }\n";
    assert_eq!(wrong_in("engine/intake.rs", quiet).len(), 1);
}
