//! A project's own table of the file: its settings, its organization, its workflow and its intake word.

use super::*;

impl Settings {
    /// The word schedules name each project by, by the project's folder.
    pub fn project_intakes(&self) -> BTreeMap<String, String> {
        self.project_tables()
            .into_iter()
            .filter_map(|(dir, _)| {
                let word = self.project_word(&dir, PROJECT_INTAKE)?;
                Some((dir, word))
            })
            .collect()
    }

    /// Give the project the word schedules name it by, or (none) take it away.
    pub fn put_project_intake(&mut self, dir: &str, new: Option<&str>) {
        self.put_project_word(dir, PROJECT_INTAKE, new)
    }

    /// The project folders that have settings of their own, in the file's order. A project whose table only says
    /// which organization it is in, or which workflow its tasks get, has none: its agents run with what every
    /// project's run with.
    pub fn project_dirs(&self) -> Vec<String> {
        self.project_tables()
            .into_iter()
            .filter(|(_, only_org)| !only_org)
            .map(|(dir, _)| dir)
            .collect()
    }

    /// Every project folder with a table in the file, and whether the table holds nothing but its organization
    /// and its workflow.
    fn project_tables(&self) -> Vec<(String, bool)> {
        entries::names(&self.doc, PROJECTS)
            .into_iter()
            .map(|dir| {
                let only_org = entries::entry(&self.doc, PROJECTS, &dir).is_some_and(|p| {
                    !p.is_empty()
                        && p.iter().all(|(k, _)| {
                            [
                                PROJECT_ORG,
                                PROJECT_WORKSPACE,
                                PROJECT_WORKFLOW,
                                PROJECT_INTAKE,
                            ]
                            .contains(&k)
                        })
                });
                (dir, only_org)
            })
            .collect()
    }

    /// One of the words of the project's own table, when it has one.
    fn project_word(&self, dir: &str, key: &str) -> Option<String> {
        entries::word(entries::entry(&self.doc, PROJECTS, dir)?, key).map(str::to_string)
    }

    /// The organization of each project that is not in the built-in one, by the project's folder.
    pub(crate) fn project_orgs(&self) -> BTreeMap<String, String> {
        self.project_tables()
            .into_iter()
            .map(|(dir, _)| {
                let org = self.project_org(&dir);
                (dir, org)
            })
            .filter(|(_, org)| org != basics::names::DEFAULT_ORG)
            .collect()
    }

    /// A project's own value of a setting, from the file. Empty, for a setting whose empty value means the default,
    /// is no value of its own.
    pub fn project_value(&self, dir: &str, key: &str) -> Option<String> {
        let (group, name) = key.split_once('.')?;
        entries::entry(&self.doc, PROJECTS, dir)?
            .get(group)?
            .as_table_like()?
            .get(name)
            .and_then(plain)
            .filter(|v| !v.is_empty() || !EMPTY_IS_DEFAULT.contains(&key))
    }

    /// The organization the project in `dir` belongs to: what its table says, else the built-in one.
    pub fn project_org(&self, dir: &str) -> String {
        self.project_word(dir, PROJECT_ORG)
            .unwrap_or_else(|| basics::names::DEFAULT_ORG.to_string())
    }

    /// The workspace each project names, by the project's folder.
    pub fn project_workspaces(&self) -> BTreeMap<String, String> {
        self.project_tables()
            .into_iter()
            .filter_map(|(dir, _)| {
                let workspace = self.project_word(&dir, PROJECT_WORKSPACE)?;
                Some((dir, workspace))
            })
            .collect()
    }

    /// Put the project in `dir` in a workspace of its organization, or (none) in none.
    pub fn put_project_workspace(&mut self, dir: &str, new: Option<&str>) {
        self.put_project_word(dir, PROJECT_WORKSPACE, new)
    }

    /// The workflow the project in `dir` names for its new tasks, when it names one.
    pub fn project_workflow(&self, dir: &str) -> Option<String> {
        self.project_word(dir, PROJECT_WORKFLOW)
    }

    /// The workflow each project names, by the project's folder.
    pub(crate) fn project_workflows(&self) -> BTreeMap<String, String> {
        self.project_tables()
            .into_iter()
            .filter_map(|(dir, _)| {
                let workflow = self.project_workflow(&dir)?;
                Some((dir, workflow))
            })
            .collect()
    }

    /// Name the workflow the project's new tasks get, or (none) leave it to its organization.
    pub fn put_project_workflow(&mut self, dir: &str, new: Option<&str>) {
        self.put_project_word(dir, PROJECT_WORKFLOW, new)
    }

    /// Put the project in `dir` in an organization, or (none) back in the built-in one. The workspace it was in is the
    /// other organization's: the word goes with the move, so that it does not name one of the same id there.
    pub fn put_project_org(&mut self, dir: &str, new: Option<&str>) {
        if self.project_org(dir) != new.unwrap_or(basics::names::DEFAULT_ORG) {
            self.put_project_word(dir, PROJECT_WORKSPACE, None);
        }
        self.put_project_word(dir, PROJECT_ORG, new)
    }

    /// One of the keys of a project's table that are a word of their own and no setting of its agents.
    fn put_project_word(&mut self, dir: &str, key: &str, new: Option<&str>) {
        self.change_project(dir, new.is_some(), |project| {
            entries::set(project, key, new.map_or(Item::None, value));
        });
    }

    /// Change a project's table with `write`; with `make`, a missing one is made first. One left with nothing in it
    /// is taken out of the file. (A project that has no table is left as it is, and an empty `[projects]` with it.)
    fn change_project(
        &mut self,
        dir: &str,
        make: bool,
        write: impl FnOnce(&mut dyn toml_edit::TableLike),
    ) {
        entries::change(&mut self.doc, PROJECTS, dir, make, write);
        if entries::entry(&self.doc, PROJECTS, dir).is_some_and(|p| p.is_empty()) {
            entries::take_out(&mut self.doc, PROJECTS, dir);
        }
    }

    /// The settings a project has of its own, `(key, value)` in the order of `PROJECT_KEYS`.
    pub(crate) fn project_values(&self, dir: &str) -> Vec<(&'static str, String)> {
        PROJECT_KEYS
            .iter()
            .filter_map(|k| self.project_value(dir, k).map(|v| (*k, v)))
            .collect()
    }

    /// Look a setting up by its variable's name for an agent that works on the project in `dir`: the project's own
    /// value, else what `fallback` finds (the environment, then the file, for [`Settings::var`]).
    pub(crate) fn project_var_with(
        &self,
        dir: &str,
        name: &str,
        fallback: &dyn Fn(&str) -> Option<String>,
    ) -> Option<String> {
        let own = key_of_env(name)
            .filter(|k| PROJECT_KEYS.contains(k))
            .and_then(|k| self.project_value(dir, k));
        if own.is_some() {
            return own;
        }
        // The program, its words, its sign-in and its network list are set for one kind of agent. A project that runs
        // another kind gets that kind's own, unless it sets them itself.
        if FOLLOW_THE_KIND.contains(&name) {
            let kind =
                |v: Option<String>| v.map(|k| k.trim().to_string()).filter(|k| !k.is_empty());
            let mine = kind(self.project_value(dir, "agent.kind"));
            let every = kind(fallback("WORKROOM_AGENT_KIND")).unwrap_or_else(|| {
                agent::entry::default_kind(basics::paths::user_home().as_deref(), fallback)
                    .map(|k| k.word().to_string())
                    .unwrap_or_else(|_| "claude".into())
            });
            if mine.is_some_and(|m| m != every) {
                return None;
            }
        }
        fallback(name)
    }

    /// [`Settings::project_var_with`], behind the environment and the file.
    pub(crate) fn project_var(&self, dir: &str, name: &str) -> Option<String> {
        self.project_var_with(dir, name, &|n| self.var(n))
    }

    /// Change a project's own value of a setting, or take it out. A project left with no settings of its own is taken
    /// out of the file.
    pub fn put_project(&mut self, dir: &str, key: &str, new: Option<&str>) {
        let Some((group, name)) = key.split_once('.') else {
            return;
        };
        // Written as `agent.egress = ...` under the project's header, as the same key reads at the top.
        let dotted = || {
            let mut t = Table::new();
            t.set_dotted(true);
            t
        };
        self.change_project(dir, new.is_some(), |project| {
            if let Some(inner) = entries::open(project, group, new.is_some().then(dotted)) {
                entries::set(inner, name, new.map_or(Item::None, value));
            }
            entries::drop_empty(project, group);
        });
    }
}
