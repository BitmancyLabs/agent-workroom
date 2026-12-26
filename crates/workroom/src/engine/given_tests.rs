//! Area: Accounts and agents.
//!
//! What stands in the way of giving an agent or a workflow to a workspace, from the files alone, and the one line of a
//! workflow's text that says whose it is. With projects, webhooks and tasks: `tests/flow_workspace_give.py`.

use super::*;

const ENDS: &str = "  - {id: end, name: End, category: done}\n";

/// The organization `tea` with two workspaces: Research names `ann` and `plain`, and so do these workflows.
fn tea(name: &str) -> testdir::TestDir {
    let root = testdir::TestDir::new("wr", name);
    let put = |file: &str, text: &str| {
        let at = root.join("orgs/tea").join(file);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    };
    let head = "---\nschema_version: 1\nname:";
    put("org.md", &format!("{head} Tea\n---\n"));
    put(
        "workspaces/marketing/workspace.md",
        &format!("{head} Marketing\n---\n"),
    );
    put(
        "workspaces/research/workspace.md",
        &format!("{head} Research\nagent: ann\nworkflow: plain\n---\n"),
    );
    let flow = |id: &str, workspace: &str, step: &str| {
        let text = format!(
            "schema: 1\nid: {id}\nname: The {id}\n{workspace}start: one\nsteps:\n{step}{ENDS}"
        );
        put(&format!("workflows/{id}.yaml"), &text);
    };
    let ann = "  - {id: one, name: First, category: active, agent: ann, outcomes: {ok: end}}\n";
    flow("all", "", ann);
    flow("theirs", "workspace: marketing\n", ann);
    let makes = "  - id: one\n    name: Split\n    category: active\n    on:\n      enter:\n        - create_items: [{title: A, workflow: plain}]\n    outcomes: {ok: end}\n";
    flow("splits", "", makes);
    root
}

fn giving<'a>(what: What<'a>, id: &'a str, was: &'a str, to: &'a str) -> Giving<'a> {
    Giving {
        org: "tea",
        what,
        id,
        name: id,
        was,
        to,
        with: "",
    }
}

#[test]
fn each_file_that_could_not_go_on_naming_it_is_said_with_where_that_is_changed() {
    let root = tea("given-files");
    let uses = |what, id, was, to| giving(what, id, was, to).files_in_the_way(&root);
    // From everybody to Marketing: Research's new tasks and the organization's workflow, and not Marketing's own.
    let said = uses(What::Agent, "ann", "", "marketing");
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said[0].contains("\"Research\"") && said[0].contains("under Organizations"));
    assert!(said[1].contains("\"The all\" has it in the step \"First\""));
    let said = uses(What::Workflow(&[]), "plain", "", "marketing");
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said[0].contains("\"Research\""));
    assert!(said[1].contains("\"The splits\" makes tasks on it in \"Split\""));
    // To Research: only Marketing's workflow and the organization's are in the way, and its own word is not.
    let said = uses(What::Agent, "ann", "", "research");
    assert!(
        said.len() == 2 && said.iter().all(|s| !s.contains("new tasks")),
        "{said:?}"
    );
    // One that is Marketing's already: who could not choose it before loses nothing.
    let said = uses(What::Agent, "ann", "marketing", "research");
    assert!(
        said.len() == 1 && said[0].contains("\"The theirs\""),
        "{said:?}"
    );
    // Back to everybody ends no use, and neither does a file nobody names.
    for (id, was, to) in [("ann", "marketing", ""), ("bob", "", "marketing")] {
        assert_eq!(uses(What::Agent, id, was, to), Vec::<String>::new());
    }
}

#[test]
fn only_the_line_of_the_workspace_is_another() {
    let of = |its: &str| {
        format!("# Ours\nschema: 1\nid: x\nname: X\n{its}start: one\nsteps:\n  - {{id: one, name: One, category: backlog}}\n{ENDS}")
    };
    let to = |its: &str, id: &str| text_for("x", &of(its), id);
    assert_eq!(to("", "lab").unwrap(), of("workspace: lab\n"));
    assert_eq!(to("workspace: lab\n", "").unwrap(), of(""));
    assert_eq!(to("", "").unwrap(), of(""));
    assert_eq!(
        to("workspace: \"lab\"  # theirs\n", "shop").unwrap(),
        of("workspace: shop # theirs\n")
    );
    // A folder's name that YAML would read as a number, or as yes and no, stands in quotes.
    for id in ["2025", "true"] {
        assert_eq!(
            to("", id).unwrap(),
            of(&format!("workspace: \"{id}\"\n")),
            "{id}"
        );
    }
    let windows = of("").replace('\n', "\r\n");
    assert_eq!(
        text_for("x", &windows, "lab").unwrap(),
        of("workspace: lab\n").replace('\n', "\r\n")
    );
    assert_eq!(text_for("x", "id: x\n", "lab"), None);
}

#[test]
fn a_word_is_left_out_taken_out_or_an_id() {
    let said = |v: Value| word_of(&v, "agent").map_err(|no| no.status);
    assert_eq!(said(json!({})), Ok(None));
    assert_eq!(said(json!({"agent": null})), Ok(None));
    assert_eq!(said(json!({"agent": " "})), Ok(Some(String::new())));
    assert_eq!(said(json!({"agent": " mia "})), Ok(Some("mia".into())));
    for odd in [json!(1), json!(true), json!(["mia"])] {
        assert_eq!(said(json!({"agent": odd})), Err(400));
    }
}
