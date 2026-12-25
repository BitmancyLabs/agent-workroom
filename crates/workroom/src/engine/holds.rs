//! What holds a project's agents beside the settings: the limits of its organization (`org.md`) and those of the workspace
//! it is in (`workspace.md`), together. A limit only narrows, so of each key the strictest word counts.
//!
//! Whoever asks what an agent may do or reach asks here ([`Engine::holds_project`], [`Engine::holds_task`]) and never one of
//! the two files alone: a test below refuses it. The files are read at each request, so a change holds for the next step of
//! a turn that runs.
//!
//! Nothing that cannot be read lets an agent do more. An `org.md` that cannot be used, and a workspace that is not there or
//! cannot be used, hold as strictly as a limit goes. The lists still show such a project as one in no workspace.
//!
//! Area: Accounts and agents.

use super::*;
use crate::orgs::{self, Org, DEFAULT};
use crate::settings::Agents;
use crate::workspaces::{self, Workspace};

/// A workspace that holds an agent.
pub(super) struct Within {
    pub id: String,
    /// Its name; the word that names it where it cannot be used.
    pub name: String,
    pub limits: Vec<(String, String)>,
    /// Why it cannot be used, in words: its limits are then the strictest there are.
    pub problem: Option<String>,
}

impl Within {
    fn of(id: &str, workspace: Result<Workspace, String>) -> Within {
        let id = id.to_string();
        match workspace {
            Ok(w) => Within {
                id,
                name: w.name,
                limits: w.limits,
                problem: None,
            },
            Err(why) => Within {
                name: id.clone(),
                id,
                limits: strictest_of(&workspaces::LIMIT_KEYS),
                problem: Some(why),
            },
        }
    }

    pub(super) fn limit(&self, key: &str) -> Option<&str> {
        let found = self.limits.iter().find(|(k, _)| k == key);
        found.map(|(_, word)| word.as_str())
    }
}

/// Everything that holds a project or a task.
pub(super) struct Holds {
    pub org: Org,
    /// The workspace its project names, if any.
    pub workspace: Option<Within>,
    /// Those of the other projects a task changes too.
    pub others: Vec<Within>,
    /// All of these limits as one.
    all: Org,
}

impl Holds {
    fn of(org: Org, workspace: Option<Within>, others: Vec<Within>) -> Holds {
        let within = workspace.iter().chain(&others);
        let all = within.fold(org.clone(), |all, w| all.with_limits(&w.limits));
        Holds {
            org,
            workspace,
            others,
            all,
        }
    }

    /// The rules the settings give, held to every limit.
    pub(super) fn rules(&self, settings: &agent::rules::Rules) -> agent::rules::Rules {
        settings.stricter(&self.all.rules_cap())
    }

    /// A reach of the settings (`messages.reach`, `sessions.reach`), held to every limit.
    pub(super) fn reach(&self, key: &str, settings: &str) -> String {
        self.all.reach_cap(key, settings).to_string()
    }
}

/// The strictest word of each of these limits.
fn strictest_of(keys: &[&str]) -> Vec<(String, String)> {
    let word = |key: &&str| (key.to_string(), orgs::strictest(key).to_string());
    keys.iter().map(word).collect()
}

/// The limits of an organization alone, as its `org.md` says now. One that is not there limits nothing.
fn org_limits(root: Option<&Path>, org: &str) -> Org {
    let org = if org.is_empty() { DEFAULT } else { org };
    let read = match root {
        Some(root) => orgs::read(root, org),
        // With no settings folder there is the built-in organization, with nothing written for it.
        None if org == DEFAULT => Ok(None),
        None => Err(String::new()),
    };
    match read {
        Ok(found) => found.unwrap_or_else(Org::builtin),
        Err(_) => Org {
            limits: strictest_of(&orgs::LIMIT_KEYS),
            ..Org::builtin()
        },
    }
}

/// The workspace that the project in `dir` names, if it names one.
fn within(root: Option<&Path>, agents: &Agents, dir: &str) -> Option<Within> {
    let id = agents.workspaces.get(dir)?;
    let read = workspaces::holding(root, agents.org_of(dir), id);
    Some(Within::of(id, read))
}

impl Engine {
    /// What holds the project in the folder `dir`, now.
    pub(super) fn holds_project(&self, agents: &Agents, dir: &str) -> Holds {
        let root = orgs::root();
        let root = root.as_deref();
        let org = org_limits(root, agents.org_of(dir));
        Holds::of(org, within(root, agents, dir), Vec::new())
    }

    /// What holds a task, now: the organization it was made in, the workspace its project is in, and those of the other
    /// projects it changes too. A side question is held as the task it is about, and a project's coordinator as that
    /// project.
    pub(super) fn holds_task(&self, task: &rows::Task) -> R<Holds> {
        let about = match task.side_of {
            0 => None,
            of => Some(self.task(of)?),
        };
        let whose = about.as_ref().unwrap_or(task);
        let project = match whose.lead_of {
            0 => whose.project_id,
            led => led,
        };
        let agents = self.agents();
        let root = orgs::root();
        let root = root.as_deref();
        let there = |project: i64| R::Ok(within(root, &agents, self.project(project)?.folder()));
        let mut others = Vec::new();
        for part in self.parts_of(whose.id)? {
            others.extend(there(part["project_id"].as_i64().unwrap_or(0))?);
        }
        Ok(Holds::of(
            org_limits(root, &task.org),
            there(project)?,
            others,
        ))
    }

    /// The name and the standing notes of the workspace that the project in `dir` names, for a new task to keep. Both empty
    /// where it names none that can be used.
    pub(super) fn workspace_told(&self, dir: &str) -> (String, String) {
        let agents = self.agents();
        let read = agents
            .workspaces
            .get(dir)
            .map(|id| workspaces::holding(orgs::root().as_deref(), agents.org_of(dir), id));
        match read {
            Some(Ok(w)) => (w.name, w.notes),
            _ => Default::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    fn write(at: PathBuf, text: &str) {
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    }

    /// The organization `lab` and its workspace `bench` with these header lines, and the agents of these settings.
    fn held(root: &Path, org: &str, bench: &str, settings: &str, dir: &str) -> Holds {
        let head = |more: &str| format!("---\nschema_version: 1\nname: Lab\n{more}---\n");
        write(root.join("orgs/lab/org.md"), &head(org));
        write(
            root.join("orgs/lab/workspaces/bench/workspace.md"),
            &head(bench),
        );
        let agents = agents(root, settings);
        let org = org_limits(Some(root), agents.org_of(dir));
        Holds::of(org, within(Some(root), &agents, dir), Vec::new())
    }

    fn agents(root: &Path, settings: &str) -> Agents {
        let file = root.join("config.toml");
        write(file.clone(), settings);
        let settings = Settings::load_from(Some(file)).unwrap();
        Agents::of(&settings, None, &root.join("home")).unwrap()
    }

    /// Every word of the computer, the project, the organization and the workspace: the project's own word takes the place
    /// of the computer's, as ever, and what comes of the two is held to the stricter of both limits.
    #[test]
    fn the_strictest_counts_in_every_combination() {
        let root = testdir::TestDir::new("wr", "holds-all");
        let rank = |w: &str| ["deny", "ask", "allow"].iter().position(|x| *x == w);
        let words = [None, Some("allow"), Some("ask"), Some("deny")];
        let line = |key: &str, word: Option<&str>, eq: &str, q: &str| match word {
            Some(w) => format!("{key}{eq}{q}{w}{q}\n"),
            None => String::new(),
        };
        for computer in words {
            for project in words {
                let settings = format!(
                    "[agent]\nprogram = \"/bin/true\"\n[rules]\n{}[projects.\"/srv/x\"]\norg = \"lab\"\nworkspace = \"bench\"\n{}",
                    line("commands", computer, " = ", "\""),
                    line("rules.commands", project, " = ", "\"")
                );
                let set = project.or(computer).unwrap_or("ask");
                let own = agents(&root, &settings).for_dir("/srv/x").rules.clone();
                assert_eq!(own.commands.word(), set);
                for org in words {
                    for bench in words {
                        let limit = |w| line("rules.commands", w, ": ", "");
                        let holds = held(&root, &limit(org), &limit(bench), &settings, "/srv/x");
                        let least = [Some(set), org, bench]
                            .into_iter()
                            .flatten()
                            .min_by_key(|w| rank(w));
                        assert_eq!(
                            Some(holds.rules(&own).commands.word()),
                            least,
                            "{computer:?} {project:?} {org:?} {bench:?}"
                        );
                    }
                }
            }
        }
        // How far it reaches is a word of the computer's alone, held the same way.
        let far = ["off", "family", "project", "goal"];
        let settings = "[projects.\"/srv/x\"]\norg = \"lab\"\nworkspace = \"bench\"\n";
        for (c, computer) in far.iter().enumerate() {
            for (o, org) in far.iter().enumerate() {
                for (b, bench) in far.iter().enumerate() {
                    let limit = |w| format!("messages.reach: {w}\n");
                    let holds = held(&root, &limit(org), &limit(bench), settings, "/srv/x");
                    let least = far[c.min(o).min(b)];
                    assert_eq!(holds.reach("messages.reach", computer), least);
                    assert_eq!(&holds.reach("sessions.reach", computer), computer);
                }
            }
        }
    }

    #[test]
    fn a_workspace_that_cannot_be_used_holds_as_strictly_as_a_limit_goes() {
        let root = testdir::TestDir::new("wr", "holds-wrong");
        let settings = |word: &str| {
            format!(
                "[agent]\nprogram = \"/bin/true\"\n[rules]\ncommands = \"allow\"\nedits = \"allow\"\n\
                 [projects.\"/srv/x\"]\norg = \"lab\"\nworkspace = \"{word}\"\n[projects.\"/srv/y\"]\norg = \"lab\"\n"
            )
        };
        write(
            root.join("workspaces/elsewhere/workspace.md"),
            "---\nschema_version: 1\nname: Elsewhere\n---\n",
        );
        std::os::unix::fs::symlink(root.join("workspaces/elsewhere"), root.join("link")).unwrap();
        std::fs::create_dir_all(root.join("orgs/lab/workspaces")).unwrap();
        std::fs::rename(root.join("link"), root.join("orgs/lab/workspaces/link")).unwrap();
        for (word, bench, why) in [
            ("bench", "rules.network: ask\n", "rules.network"),
            ("gone", "", "no workspace"),
            ("elsewhere", "", "no workspace"),
            ("link", "", "is a link"),
        ] {
            let settings = settings(word);
            let loose = agents(&root, &settings).every.rules.clone();
            let holds = held(&root, "", bench, &settings, "/srv/x");
            let rules = holds.rules(&loose);
            assert_eq!(
                (
                    rules.edits.word(),
                    rules.commands.word(),
                    rules.other_tools.word(),
                    rules.read_commands
                ),
                ("ask", "ask", "ask", false),
                "{word}"
            );
            assert_eq!(holds.reach("messages.reach", "goal"), "off");
            assert_eq!(holds.reach("sessions.reach", "goal"), "off");
            let its = holds.workspace.unwrap();
            assert_eq!((its.id.as_str(), its.name.as_str()), (word, word));
            assert!(its.problem.unwrap().contains(why), "{word}");
            // Its neighbour, which names none, is held to nothing by it.
            let beside = held(&root, "", bench, &settings, "/srv/y");
            assert_eq!(beside.rules(&loose), loose);
            assert!(beside.workspace.is_none());
        }
    }

    /// The organization's limits alone are not what holds a project: whoever asks for them, or takes a file's limits past
    /// this one, would leave the workspace out.
    #[test]
    fn nobody_asks_for_an_organizations_limits_alone() {
        fn look(at: &Path, wrong: &mut Vec<String>) {
            for entry in std::fs::read_dir(at).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    look(&path, wrong);
                } else if path.extension().is_some_and(|e| e == "rs")
                    && !path.ends_with("engine/holds.rs")
                    && !path.ends_with("src/orgs.rs")
                {
                    let text = std::fs::read_to_string(&path).unwrap();
                    for asked in ["org_limits(", ".rules_cap(", ".reach_cap("] {
                        if text.contains(asked) {
                            wrong.push(format!("{}: {asked}", path.display()));
                        }
                    }
                }
            }
        }
        let mut wrong = Vec::new();
        look(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut wrong,
        );
        assert_eq!(wrong, [""; 0], "ask holds_project or holds_task instead");
    }
}
