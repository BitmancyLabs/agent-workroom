//! Example workflows a person may start from: a workflow file with the prompt files and named agents it names,
//! the same files `docs/examples/workflows` shows. Nothing of them is built in: choosing one writes ordinary files
//! into the organization's folder, each as the page's own forms would, and each in the record. A named agent or a
//! prompt file the organization has already is kept as it is and used, never written over. An example is written
//! whole or not at all: one refused after some of its files were written takes them back, each in the record.

use serde_json::{json, Value};

use super::orgs::{root, usable};
use super::*;
use crate::agent_files::NamedAgent;
use crate::workflows;

/// One example: its id, what it is, its workflow's text, and the files that text names.
struct Example {
    id: &'static str,
    name: &'static str,
    about: &'static str,
    workflow: &'static str,
    prompts: &'static [(&'static str, &'static str)],
    agents: &'static [(&'static str, &'static str)],
    /// Whether the dialog offers a check command for it (`with_check`).
    takes_check: bool,
}

const EXAMPLES: &[Example] = &[
    // Those that suit any kind of work first, then those for changing a project's files (code, most often).
    Example {
        id: "draft-and-approve",
        name: "Draft and approve",
        about: "An agent writes a draft, then you approve it or say what to change",
        workflow: include_str!("../../../../docs/examples/workflows/draft-and-approve.yaml"),
        prompts: &[
            ("prompts/draft.md", include_str!("../../../../docs/examples/workflows/prompts/draft.md")),
        ],
        agents: &[
            ("writer", include_str!("../../../../docs/examples/workflows/agents/writer.md")),
        ],
        // Writing, not code: nothing to check before you read it.
        takes_check: false,
    },
    Example {
        id: "research-and-decide",
        name: "Research and decide",
        about: "An agent researches and recommends, another looks for what it missed, then you decide",
        workflow: include_str!("../../../../docs/examples/workflows/research-and-decide.yaml"),
        prompts: &[
            ("prompts/research.md", include_str!("../../../../docs/examples/workflows/prompts/research.md")),
            ("prompts/challenge.md", include_str!("../../../../docs/examples/workflows/prompts/challenge.md")),
        ],
        agents: &[
            ("researcher", include_str!("../../../../docs/examples/workflows/agents/researcher.md")),
            ("challenger", include_str!("../../../../docs/examples/workflows/agents/challenger.md")),
        ],
        // It changes nothing in the work: nothing for a check to run on.
        takes_check: false,
    },
    Example {
        id: "plan-build-review",
        name: "Plan, build and review",
        about: "An agent plans with a done-when list you approve, an agent builds, another checks it against the plan, then you decide",
        workflow: include_str!("../../../../docs/examples/workflows/plan-build-review.yaml"),
        prompts: &[
            ("prompts/outline.md", include_str!("../../../../docs/examples/workflows/prompts/outline.md")),
            ("prompts/do-the-work.md", include_str!("../../../../docs/examples/workflows/prompts/do-the-work.md")),
            ("prompts/check-the-work.md", include_str!("../../../../docs/examples/workflows/prompts/check-the-work.md")),
        ],
        agents: &[
            ("planner", include_str!("../../../../docs/examples/workflows/agents/planner.md")),
            ("builder", include_str!("../../../../docs/examples/workflows/agents/builder.md")),
            ("reviewer", include_str!("../../../../docs/examples/workflows/agents/reviewer.md")),
        ],
        takes_check: true,
    },
    Example {
        id: "software-factory",
        name: "Software factory",
        about: "Requests are sorted, planned when they are big, built, tried out by another agent, and wait for you",
        workflow: include_str!("../../../../docs/examples/workflows/software-factory.yaml"),
        prompts: &[
            ("prompts/sort.md", include_str!("../../../../docs/examples/workflows/prompts/sort.md")),
            ("prompts/outline.md", include_str!("../../../../docs/examples/workflows/prompts/outline.md")),
            ("prompts/build-the-item.md", include_str!("../../../../docs/examples/workflows/prompts/build-the-item.md")),
            ("prompts/check-by-trying.md", include_str!("../../../../docs/examples/workflows/prompts/check-by-trying.md")),
        ],
        agents: &[
            ("sorter", include_str!("../../../../docs/examples/workflows/agents/sorter.md")),
            ("planner", include_str!("../../../../docs/examples/workflows/agents/planner.md")),
            ("builder", include_str!("../../../../docs/examples/workflows/agents/builder.md")),
            ("reviewer", include_str!("../../../../docs/examples/workflows/agents/reviewer.md")),
        ],
        // It has a step for the check the project has already (`run_check`).
        takes_check: false,
    },
    Example {
        id: "build-and-review",
        name: "Build and review",
        about: "An agent builds, a second agent reviews the change, then you decide",
        workflow: include_str!("../../../../docs/examples/workflows/build-and-review.yaml"),
        prompts: &[
            (
                "prompts/build.md",
                include_str!("../../../../docs/examples/workflows/prompts/build.md"),
            ),
            (
                "prompts/review.md",
                include_str!("../../../../docs/examples/workflows/prompts/review.md"),
            ),
        ],
        agents: &[
            (
                "builder",
                include_str!("../../../../docs/examples/workflows/agents/builder.md"),
            ),
            (
                "reviewer",
                include_str!("../../../../docs/examples/workflows/agents/reviewer.md"),
            ),
        ],
        takes_check: true,
    },
    Example {
        id: "bug-review",
        name: "Bug review",
        about:
            "An agent that only reads lists what is wrong in the project as it is, then you decide",
        workflow: include_str!("../../../../docs/examples/workflows/bug-review.yaml"),
        prompts: &[(
            "prompts/bug-review.md",
            include_str!("../../../../docs/examples/workflows/prompts/bug-review.md"),
        )],
        agents: &[(
            "bug-reviewer",
            include_str!("../../../../docs/examples/workflows/agents/bug-reviewer.md"),
        )],
        // It has no build: nothing for a check to run on before its review.
        takes_check: false,
    },
];

/// The example workflows' ids.
#[cfg(test)]
pub(super) fn example_ids() -> Vec<String> {
    EXAMPLES.iter().map(|e| e.id.to_string()).collect()
}

fn example_of(id: &str) -> R<&'static Example> {
    EXAMPLES
        .iter()
        .find(|e| e.id == id)
        .ok_or_else(|| not_found("example workflow", id))
}

fn agent_of(id: &str, text: &str) -> NamedAgent {
    // The examples are this program's own files and are read by a test: one that does not read is a build error,
    // not something a person can cause.
    NamedAgent::parse(id, text).expect("an example's named agent reads")
}

/// A name as one YAML scalar in double quotes, read back as exactly that text: `Ship #2`, `Fix: crash`, `2025`
/// and `true` stay text. A name has no control characters (refused before this) and a check command none but a
/// tab, so a backslash, `"` and a tab are all there is to escape.
fn quoted(name: &str) -> String {
    format!(
        "\"{}\"",
        name.replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\t', "\\t")
    )
}

/// A workflow's name as a person gives it: one line of text.
fn name_ok(name: &str) -> R<()> {
    if name.chars().any(char::is_control) {
        return Err(no(
            400,
            "a workflow's name is one line, with no control characters",
        ));
    }
    Ok(())
}

/// The longest check command the dialog takes: as long as a project's check command may be.
const MAX_CHECK: usize = 2000;

/// The Build and review example with a step of its own that runs the person's check command between the build and
/// the review: a finished build goes to it, a command that ends with 0 goes on to the review, any other result goes
/// back to the builder, who is then shown what the command printed. So the reviewer, which runs nothing itself, is
/// given that output (its step shows `command_output`). The command is one line for `sh -c`, as a project's check
/// command is. A tab is taken, as the shell takes it (a project's check command may have one, and the dialog starts
/// from that); refused with a 400 when it is not one line; the example's text is this program's own, so a text
/// these lines are not found in is a mistake here, not the person's. The step may be entered as often as the build
/// (`max_visits`), and then the item comes to the person, as from the build: every step of a
/// loop says where the item goes when its tries are used up.
fn with_check(text: &str, command: &str) -> R<String> {
    if command.len() > MAX_CHECK || command.chars().any(|c| c.is_control() && c != '\t') {
        return Err(no(
            400,
            format!("a check command is one line of at most {MAX_CHECK} bytes"),
        ));
    }
    let step = format!(
        "  - id: check\n    name: Checking\n    about: Workroom runs your check command on the work\n    category: active\n    manual: false                  \
         # only a finished build leads here\n    max_visits: 3\n    on_cap: needs-me\n    on:\n      enter:\n        - run_command: {{ run: [\"sh\", \"-c\", {}], \
         timeout: 600 }}\n        - use_outcome\n    outcomes:\n      ok:     review\n      failed: build                \
         # back to the builder, who is shown the output; build's max_visits bounds the loop\n\n",
        quoted(command)
    );
    let swaps = [
        ("      done:    review\n", "      done:    check\n".to_string()),
        (
            "    show: [last_message]           # when the change comes back: what the reviewer wrote\n",
            "    show: [last_message, command_output]   # when the change comes back: what the reviewer wrote, or what the check printed\n"
                .to_string(),
        ),
        ("  - id: review\n", format!("{step}  - id: review\n")),
    ];
    let mut out = text.to_string();
    for (from, to) in swaps {
        // An example whose builder is shown the command's output already has no such line: that is checked below.
        if from.starts_with("    show:") && !out.contains(from) {
            continue;
        }
        if out.matches(from).count() != 1 {
            return Err(no(
                500,
                format!("the example's text has no one line {from:?}"),
            ));
        }
        out = out.replacen(from, &to, 1);
    }
    // The builder sent back by a failed check must be shown what it printed.
    let id = out
        .lines()
        .find_map(|l| l.strip_prefix("id: "))
        .unwrap_or("");
    let shown = workflows::parse(id, &out).ok().is_some_and(|p| {
        p.workflow
            .steps
            .iter()
            .any(|s| s.id == "build" && s.show.iter().any(|w| w == "command_output"))
    });
    if !shown {
        return Err(no(
            500,
            "the example's builder is not shown what the check printed",
        ));
    }
    Ok(out)
}

/// The example's text with another id and name, for a second copy in one organization.
fn renamed(text: &str, from: &Example, id: &str, name: &str) -> String {
    text.lines()
        .map(|l| {
            if l == format!("id: {}", from.id) {
                format!("id: {id}")
            } else if l == format!("name: {}", from.name) {
                format!("name: {}", quoted(name))
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

impl Engine {
    /// The examples there are, each with the files it would add.
    pub fn workflow_examples(&self) -> R<Value> {
        let list: Vec<Value> = EXAMPLES
            .iter()
            .map(|e| {
                let steps = workflows::parse(e.id, e.workflow)
                    .map(|p| p.workflow.steps.len())
                    .unwrap_or(0);
                json!({
                    "id": e.id, "name": e.name, "about": e.about, "steps": steps, "takes_check": e.takes_check,
                    "prompts": e.prompts.iter().map(|(p, _)| *p).collect::<Vec<_>>(),
                    "agents": e.agents.iter().map(|(id, t)| json!({"id": id, "name": agent_of(id, t).name})).collect::<Vec<_>>(),
                })
            })
            .collect();
        Ok(json!({"examples": list, "orgs": self.org_examples()}))
    }

    /// An example written into an organization: its named agents and prompt files where the organization has none
    /// of that name, then the workflow, under the id and name given (the example's own when none is). Each file
    /// goes through the same door as one made on the page, so each is checked and in the record; the answer says
    /// which were made and which were there already.
    pub fn add_workflow_example(&self, org: &str, example: &str, body: &Value) -> R<Value> {
        let e = example_of(example)?;
        let root = root()?;
        usable(org)?;
        let id = body["id"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(e.id);
        let name = body["name"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(e.name);
        name_ok(name)?;
        if !workflows::word_ok(id) || id == workflows::BUILTIN {
            return Err(no(400, format!("{id:?} cannot be a workflow's id")));
        }
        if workflows::file_of(&root, org, id).exists() {
            return Err(no(
                409,
                format!("there is a workflow {id:?} already: give this one another name"),
            ));
        }
        // Which login the agents it makes run as (`account`: a kind's word for that kind's own login, or an
        // account's id), as the person chose it: an example decides no provider. Left out, they run as what new work
        // runs as when nobody chooses (`agent.default`, else the default login), never a program the example's files
        // happen to name.
        let runs_as = match body["account"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            None => {
                let word = {
                    let now = self.agents();
                    if now.default.is_empty() {
                        now.every.id.clone()
                    } else {
                        now.default.clone()
                    }
                };
                self.login_for_agents(org, &word).ok()
            }
            Some(word) => Some(self.login_for_agents(org, word)?),
        };
        let mut text = renamed(e.workflow, e, id, name);
        // The person's check command, when one is given: a step that runs it before the review, so the reviewer
        // is shown its result. Only an example that has a build and a review step takes one.
        let check = body["check"].as_str().map(str::trim).unwrap_or("");
        if !check.is_empty() {
            if !e.takes_check {
                return Err(no(
                    400,
                    format!("the example {:?} takes no check command", e.id),
                ));
            }
            text = with_check(&text, check)?;
        }
        // Read the workflow before anything is written: an example that would be refused here adds nothing.
        workflows::parse(id, &text).map_err(|w| no(400, workflows::first(&w)))?;

        // Which of its files the organization has already, decided as a step that names them would read them,
        // before anything is written: a file of that name that could not be used is refused here, not found out
        // after the others were written.
        let folder = crate::orgs::folder_of(&root, org);
        let agents_dir = crate::orgs::agents_of(&root, org);
        let listed = self.named_agents(org)?;
        let mut agents = Vec::new();
        for (aid, _) in e.agents {
            let file = agents_dir.join(format!("{aid}.md"));
            let mine = listed["agents"]
                .as_array()
                .and_then(|a| a.iter().find(|v| v["id"] == json!(aid)));
            match mine {
                // The example's workflow is everybody's, so it names no workspace's agent (`workflows::check_in`).
                Some(v) if v["workspace"].as_str().is_some_and(|w| !w.is_empty()) => {
                    return Err(no(
                        409,
                        format!(
                            "your agent {aid:?} is for the workspace {}, and the example is for every project: give one of them another id, then add the example",
                            v["workspace"]
                        ),
                    ))
                }
                Some(v) if v["ok"] == json!(true) => {
                    agents.push(json!({"id": aid, "made": false}));
                }
                Some(v) => {
                    return Err(no(
                        409,
                        format!(
                            "your agent {aid:?} is there but cannot be used ({}): fix it or remove it on the Agents page, then add the example",
                            v["problem"].as_str().unwrap_or("it does not read")
                        ),
                    ))
                }
                None if std::fs::symlink_metadata(&file).is_ok() => {
                    return Err(no(
                        409,
                        format!("there is a file agents/{aid}.md that is not a named agent: move it away, then add the example"),
                    ))
                }
                None => agents.push(json!({"id": aid, "made": true})),
            }
        }
        let mut prompts = Vec::new();
        for (path, _) in e.prompts {
            if workflows::prompt_in(&folder, org, path).is_ok() {
                prompts.push(json!({"path": path, "made": false}));
            } else if std::fs::symlink_metadata(folder.join(path)).is_ok() {
                let why = workflows::prompt_in(&folder, org, path).unwrap_err();
                return Err(no(
                    409,
                    format!("{why}: the example's workflow names it, so move it away or make it a prompt file, then add the example"),
                ));
            } else {
                prompts.push(json!({"path": path, "made": true}));
            }
        }

        // Then each file the organization lacks, through the door the page uses. A step that fails after some
        // were written (a write that cannot be made, a name taken meanwhile) takes back the files this call made,
        // through the same doors, so a refused example adds nothing; the record has both.
        let mut made_agents: Vec<String> = Vec::new();
        let mut made_prompts: Vec<&str> = Vec::new();
        let written = (|| {
            for (aid, t) in e.agents {
                if !agents
                    .iter()
                    .any(|a| a["id"] == json!(aid) && a["made"] == json!(true))
                {
                    continue;
                }
                let mut a = agent_of(aid, t);
                if let Some((kind, account)) = &runs_as {
                    a.kind = kind.clone();
                    a.account = account.clone();
                }
                let made = self.add_named_agent(org, &a.json())?;
                let got = made["agent"]["id"].as_str().unwrap_or("").to_string();
                made_agents.push(got.clone());
                if got != *aid {
                    // Another file took the name meanwhile: the workflow would name the wrong agent.
                    return Err(no(
                        409,
                        format!("the agent {aid:?} was made as {got:?}: make the workflow again"),
                    ));
                }
            }
            for (path, t) in e.prompts {
                if !prompts
                    .iter()
                    .any(|m| m["path"] == json!(path) && m["made"] == json!(true))
                {
                    continue;
                }
                self.write_prompt(org, &json!({"path": path, "text": t, "new": true}))?;
                made_prompts.push(path);
            }
            self.add_workflow(org, &json!({"text": text, "id": id}))
        })();
        let mut made = match written {
            Ok(made) => made,
            Err(mut refused) => {
                let mut left = Vec::new();
                for path in made_prompts.iter().rev() {
                    if let Err(e) = self.remove_prompt(org, &json!({"path": path})) {
                        left.push(format!("{path} ({})", e.text));
                    }
                }
                for aid in made_agents.iter().rev() {
                    if let Err(e) = self.remove_named_agent(org, aid) {
                        left.push(format!("agents/{aid}.md ({})", e.text));
                    }
                }
                if !left.is_empty() {
                    refused.text = format!(
                        "{}; and what was written before could not all be taken back: {}",
                        refused.text,
                        left.join(", ")
                    );
                }
                return Err(refused);
            }
        };
        made["agents"] = json!(agents);
        made["prompts"] = json!(prompts);
        made["example"] = json!(e.id);
        Ok(made)
    }
}

impl Engine {
    /// A login an example's agents may run as: `(kind, account)` for a named agent's file. A kind's word is that kind's
    /// own login (no account); an account's id is that account, of its kind. Only one a task of the organization may
    /// choose now is taken: the agent every project runs, one `agent.kinds` offers, or the one a project of this
    /// organization runs by its own settings (not one of another organization's), so an example cannot widen what
    /// runs.
    fn login_for_agents(&self, org: &str, word: &str) -> R<(String, String)> {
        let now = self.agents();
        let offered = now.every.id == word
            || now.choices.keys().any(|(_, k)| k == word)
            || self
                .projects_in(org)?
                .iter()
                .any(|p| now.projects.get(p.folder()).is_some_and(|a| a.id == word));
        if !offered {
            return Err(no(
                400,
                format!("{word} is not offered for tasks: offer it on the Accounts page first, or choose another"),
            ));
        }
        if let Some(a) = now.accounts.iter().find(|a| a.id == word) {
            return Ok((a.kind.word().to_string(), a.id.clone()));
        }
        AgentKind::ALL
            .into_iter()
            .find(|k| k.word() == word)
            .map(|k| (k.word().to_string(), String::new()))
            .ok_or_else(|| named_in_body(not_found("account", word)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_files;

    #[test]
    fn every_example_reads_and_names_only_its_own_files() {
        for e in EXAMPLES {
            let p = workflows::parse(e.id, e.workflow).expect("the example workflow reads");
            assert!(p.warnings.is_empty(), "{:?}", p.warnings);
            for s in &p.workflow.steps {
                let (a, pr) = (&s.agent, &s.prompt);
                assert!(
                    a.is_empty() || e.agents.iter().any(|(id, _)| id == a),
                    "{} names agent {a}",
                    e.id
                );
                assert!(
                    pr.is_empty() || e.prompts.iter().any(|(path, _)| path == pr),
                    "{} names prompt {pr}",
                    e.id
                );
            }
            for (id, t) in e.agents {
                let a = agent_of(id, t);
                assert_eq!(agent_files::id_from(&a.name), *id, "the agent's file name");
            }
        }
    }

    #[test]
    fn the_examples_are_the_templates_in_order() {
        let offered: Vec<(&str, &str, bool)> = EXAMPLES
            .iter()
            .map(|e| (e.id, e.name, e.takes_check))
            .collect();
        assert_eq!(
            offered,
            [
                ("draft-and-approve", "Draft and approve", false),
                ("research-and-decide", "Research and decide", false),
                ("plan-build-review", "Plan, build and review", true),
                ("software-factory", "Software factory", false),
                ("build-and-review", "Build and review", true),
                ("bug-review", "Bug review", false),
            ]
        );
        // Bug review: one agent, which only reads, and its list waits for the person.
        let e = example_of("bug-review").unwrap();
        let p = workflows::parse(e.id, e.workflow).unwrap();
        let agents: Vec<_> = p
            .workflow
            .steps
            .iter()
            .filter(|s| !s.agent.is_empty())
            .collect();
        assert_eq!(agents.len(), 1);
        let review = agents[0];
        assert_eq!(
            (
                review.agent.as_str(),
                review.prompt.as_str(),
                review.access.as_str()
            ),
            ("bug-reviewer", "prompts/bug-review.md", "read")
        );
        let to = review
            .outcomes
            .iter()
            .find(|(w, _)| w == "done")
            .map(|(_, to)| to.clone())
            .unwrap();
        let after = p.workflow.steps.iter().find(|s| s.id == to).unwrap();
        assert_eq!(
            after.category, "waiting",
            "the findings wait for the person"
        );
        let prompt = e.prompts[0].1;
        for said in [
            "remote",
            "How sure you are",
            "duplicate",
            "Do not file issues",
            "top 5",
            "Check every finding",
        ] {
            assert!(prompt.contains(said), "the prompt says {said:?}");
        }
        assert_eq!(
            with_check(e.workflow, "make test").unwrap_err().status,
            500,
            "it has no build to check"
        );
    }

    /// Two examples that name a file of the same path share it: an organization keeps the one it has, so a second text
    /// under that name would never be read.
    #[test]
    fn a_file_that_two_examples_name_is_the_same_in_both() {
        let mut seen = std::collections::BTreeMap::new();
        for e in EXAMPLES {
            for (name, text) in e.prompts.iter().chain(e.agents) {
                let first = seen.entry(*name).or_insert(*text);
                assert!(first == text, "{} has another {name}", e.id);
            }
        }
    }

    /// What a person types to an item that waits for them goes to an agent of the workflow. With no `comment` it would go
    /// to the project's own agent, which may change the work, and nobody would check that.
    #[test]
    fn an_answer_to_a_step_that_waits_goes_to_an_agent_of_the_example() {
        for e in EXAMPLES {
            let p = workflows::parse(e.id, e.workflow).unwrap().workflow.json();
            let steps = p["steps"].as_array().unwrap();
            for s in steps.iter().filter(|s| s["category"] == "waiting") {
                let to = &s["on"]["comment"][0]["move_to"];
                let next = steps.iter().find(|n| n["id"] == *to);
                assert!(
                    next.is_some_and(|n| n["agent"].as_str().is_some_and(|a| !a.is_empty())),
                    "{} {}: {to}",
                    e.id,
                    s["id"]
                );
            }
        }
    }

    /// Where another agent reads what one built, that also holds at Finish: work that was combined there goes to the
    /// reader, and a check that failed there to the builder, whose way leads past the reader.
    #[test]
    fn what_changes_at_finish_is_read_again_where_the_example_has_a_reader() {
        let mut with_reader = Vec::new();
        for e in EXAMPLES {
            let p = workflows::parse(e.id, e.workflow).unwrap().workflow.json();
            let steps = p["steps"].as_array().unwrap();
            let step = |id: &Value| steps.iter().find(|s| s["id"] == *id).unwrap();
            let Some(review) = steps.iter().find(|s| s["agent"] == "reviewer") else {
                continue;
            };
            with_reader.push(e.id);
            let done = steps.iter().find(|s| s["category"] == "done").unwrap();
            let build = step(&done["outcomes"][workflows::COMMAND_FAILED]);
            assert_eq!(
                done["outcomes"][workflows::COMBINED],
                review["id"],
                "{}",
                e.id
            );
            assert_eq!(build["agent"], "builder", "{}", e.id);
            let next = step(&build["outcomes"]["done"]);
            assert!(
                next == review || next["outcomes"]["ok"] == review["id"],
                "{}",
                e.id
            );
        }
        assert_eq!(
            with_reader,
            ["plan-build-review", "software-factory", "build-and-review"]
        );
    }

    /// Every step that a loop goes through has its number of tries and says where the item goes after them, and the agent
    /// that checks is not the one that built.
    #[test]
    fn the_factory_bounds_its_loops_and_has_another_agent_check() {
        let e = example_of("software-factory").unwrap();
        let p = workflows::parse(e.id, e.workflow).unwrap();
        let step = |id: &str| p.workflow.steps.iter().find(|s| s.id == id).unwrap();
        for id in ["build", "test", "review"] {
            assert_eq!(
                (step(id).max_visits, step(id).on_cap.as_str()),
                (step("build").max_visits, "needs-me"),
                "{id}"
            );
        }
        assert!(step("build").max_visits > 0);
        assert_eq!(step("review").independent_of, ["build"]);
        assert_ne!(step("review").agent, step("build").agent);
    }

    #[test]
    fn a_second_copy_gets_its_own_id_and_name() {
        let e = example_of("build-and-review").unwrap();
        let t = renamed(e.workflow, e, "build-and-review-2", "Build and review 2");
        let p = workflows::parse("build-and-review-2", &t).unwrap();
        assert_eq!(p.workflow.name, "Build and review 2");
        assert!(!t.contains(&format!("\nid: {}\n", e.id)));
    }

    #[test]
    fn a_name_is_kept_as_written_whatever_yaml_would_make_of_it() {
        let e = example_of("build-and-review").unwrap();
        for name in [
            "Ship #2",
            "Fix: crash",
            "2025",
            "true",
            "null",
            "- a list",
            "[x]",
            "say \"hi\" \\ there",
            "'single'",
            "Ünïcödé — names",
        ] {
            let t = renamed(e.workflow, e, "copy", name);
            let p = workflows::parse("copy", &t).unwrap_or_else(|w| panic!("{name:?}: {w:?}"));
            assert_eq!(p.workflow.name, name, "{t}");
        }
    }

    #[test]
    fn a_check_command_becomes_a_step_between_build_and_review() {
        let e = example_of("build-and-review").unwrap();
        let t = with_check(e.workflow, r#"python3 -m unittest -k "a \\ b""#).unwrap();
        let p = workflows::parse(e.id, &t).unwrap_or_else(|w| panic!("{w:?}\n{t}"));
        assert!(p.warnings.is_empty(), "{:?}", p.warnings);
        let ids: Vec<&str> = p.workflow.steps.iter().map(|s| s.id.as_str()).collect();
        let at = |id: &str| ids.iter().position(|s| *s == id).unwrap();
        assert!(
            at("build") < at("check") && at("check") < at("review"),
            "{ids:?}"
        );
        let v = p.workflow.json();
        let step = |id: &str| {
            v["steps"]
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["id"] == id)
                .unwrap()
                .clone()
        };
        assert_eq!(step("build")["outcomes"]["done"], "check");
        assert_eq!(step("check")["outcomes"]["ok"], "review");
        assert_eq!(step("check")["outcomes"]["failed"], "build");
        let enter = &step("check")["on"]["enter"];
        assert_eq!(
            enter[0]["run_command"]["run"],
            json!(["sh", "-c", r#"python3 -m unittest -k "a \\ b""#]),
            "{enter}"
        );
        assert_eq!(enter[1], "use_outcome");
        // The builder sent back by a failed check is shown what it printed; the reviewer was shown it already.
        assert!(words(&step("build")["show"]).contains(&"command_output".to_string()));
        assert!(words(&step("review")["show"]).contains(&"command_output".to_string()));
        // A copy keeps it.
        let r = renamed(&t, e, "copy", "Copy");
        assert!(workflows::parse("copy", &r).is_ok());
    }

    fn words(v: &Value) -> Vec<String> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|w| w.as_str().unwrap().to_string())
            .collect()
    }

    /// Every step an item comes back to by the workflow's own moves (build, check, review: each an `active` step a
    /// loop goes through) says where it goes once it has been there `max_visits` times; one that did not would leave
    /// the item flagged where it stands.
    #[test]
    fn every_step_of_a_loop_in_the_example_with_a_check_names_its_on_cap() {
        let e = example_of("build-and-review").unwrap();
        for t in [
            e.workflow.to_string(),
            with_check(e.workflow, "make test").unwrap(),
        ] {
            let p = workflows::parse(e.id, &t).unwrap_or_else(|w| panic!("{w:?}\n{t}"));
            let ids: Vec<&str> = p.workflow.steps.iter().map(|s| s.id.as_str()).collect();
            let looping: Vec<_> = p
                .workflow
                .steps
                .iter()
                .filter(|s| s.category == "active")
                .collect();
            assert!(looping.len() >= 2, "{ids:?}");
            for s in looping {
                assert!(
                    ids.contains(&s.on_cap.as_str()),
                    "step {} names no on_cap a step has: {:?}",
                    s.id,
                    s.on_cap
                );
            }
        }
        let p = workflows::parse(e.id, &with_check(e.workflow, "make test").unwrap()).unwrap();
        let check = p.workflow.steps.iter().find(|s| s.id == "check").unwrap();
        let build = p.workflow.steps.iter().find(|s| s.id == "build").unwrap();
        assert_eq!(
            (check.max_visits, check.on_cap.as_str()),
            (build.max_visits, "needs-me")
        );
    }

    /// What the dialog takes as a check command, and the command the step runs is that text exactly: a tab a
    /// project's check command has is kept, as the shell would read it.
    #[test]
    fn a_check_command_with_a_tab_is_taken_as_it_is() {
        let e = example_of("build-and-review").unwrap();
        for good in [
            "make test",
            "make\ttest",
            "cargo test -- --nocapture\t# all",
            "echo \"a\\tb\"",
            "ünï\tcödé",
        ] {
            let t = with_check(e.workflow, good).unwrap_or_else(|r| panic!("{good:?}: {}", r.text));
            let p = workflows::parse(e.id, &t).unwrap_or_else(|w| panic!("{good:?}: {w:?}"));
            let v = p.workflow.json();
            let check = v["steps"]
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["id"] == "check")
                .unwrap()
                .clone();
            assert_eq!(
                check["on"]["enter"][0]["run_command"]["run"],
                json!(["sh", "-c", good]),
                "{good:?}"
            );
        }
    }

    #[test]
    fn a_check_command_is_one_line() {
        let e = example_of("build-and-review").unwrap();
        for bad in ["make test\nrm -rf x", "a\rb", "\u{1b}[31m"] {
            assert_eq!(
                with_check(e.workflow, bad).unwrap_err().status,
                400,
                "{bad:?}"
            );
        }
        assert_eq!(
            with_check(e.workflow, &"x".repeat(MAX_CHECK + 1))
                .unwrap_err()
                .status,
            400
        );
    }

    #[test]
    fn a_name_with_a_new_line_is_refused() {
        for name in ["Ship\nstart: other", "a\rb", "tab\there", "\u{1b}[31m"] {
            assert_eq!(name_ok(name).unwrap_err().status, 400, "{name:?}");
        }
        assert!(name_ok("Ship #2: the fix").is_ok());
    }
}
