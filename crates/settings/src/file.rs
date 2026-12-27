//! What the settings file may hold: each of its tables checked as a whole, and the text of its accounts, hooks and
//! MCP servers as written.

use super::*;

/// Settings that earlier versions had and this one no longer has. A file that still holds one is read, and the line
/// does nothing: what it set is gone from the program, so no default is quietly taken in its place. Setting one again
/// is refused like any key this program does not know.
pub(crate) const RETIRED: [&str; 2] = ["rules.finish_unreviewed", "restart.wait_longer_minutes"];

/// A file with a key this program does not know, or a value that is not plain, is refused as a whole: a typo
/// must not quietly leave a setting at its default.
pub(super) fn check_doc(doc: &DocumentMut, path: &Path) -> Result<(), String> {
    let known = |k: &str| setting(k).is_some() || RETIRED.contains(&k);
    for (name, item) in doc.iter() {
        if name == PROJECTS {
            check_projects(item, path)?;
        } else if name == ACCOUNTS {
            check_accounts(item, path)?;
        } else if name == BUDGETS {
            check_budgets(item, path)?;
        } else if name == HOOKS {
            check_hooks(item, path)?;
        } else if name == MCP {
            check_mcp(item, path)?;
        } else if let Some(table) = item.as_table_like() {
            for (inner, item) in table.iter() {
                let key = format!("{name}.{inner}");
                if !known(&key) {
                    return Err(format!("{}: there is no setting {key}", path.display()));
                }
                if plain(item).is_none() {
                    return Err(format!(
                        "{}: {key} must be a string in quotes",
                        path.display()
                    ));
                }
            }
        } else if !known(name) {
            return Err(format!("{}: there is no setting {name}", path.display()));
        } else if plain(item).is_none() {
            return Err(format!(
                "{}: {name} must be a string in quotes{}",
                path.display(),
                if name == "port" { " or a number" } else { "" }
            ));
        }
    }
    Ok(())
}

/// `[projects."DIR"]` tables: each named by an absolute folder, each with only the settings a project can have.
pub(super) fn check_projects(item: &Item, path: &Path) -> Result<(), String> {
    let at = path.display();
    let projects = item.as_table_like().ok_or(format!(
        "{at}: {PROJECTS} is a table of project folders, as [{PROJECTS}.\"/path/to/project\"]"
    ))?;
    for (dir, item) in projects.iter() {
        if !dir.starts_with('/') {
            return Err(format!(
                "{at}: [{PROJECTS}.\"{dir}\"] must name a project by its absolute folder"
            ));
        }
        let table = item.as_table_like().ok_or(format!(
            "{at}: [{PROJECTS}.\"{dir}\"] must be a table of settings"
        ))?;
        for (group, item) in table.iter() {
            if group == PROJECT_ORG {
                match item.as_str() {
                    Some(id) if basics::names::file_id_ok(id) => continue,
                    _ => {
                        return Err(format!(
                            "{at}: {PROJECT_ORG} in [{PROJECTS}.\"{dir}\"] must be an organization's id: lower-case letters, digits and dashes, in quotes"
                        ))
                    }
                }
            }
            if group == PROJECT_WORKSPACE {
                match item.as_str() {
                    Some(id) if basics::names::file_id_ok(id) => continue,
                    _ => {
                        return Err(format!(
                            "{at}: {PROJECT_WORKSPACE} in [{PROJECTS}.\"{dir}\"] must be a workspace's id: lower-case letters, digits and dashes, in quotes"
                        ))
                    }
                }
            }
            if group == PROJECT_WORKFLOW {
                match item.as_str() {
                    Some(id) if basics::names::word_ok(id) => continue,
                    _ => {
                        return Err(format!(
                            "{at}: {PROJECT_WORKFLOW} in [{PROJECTS}.\"{dir}\"] must be a workflow's id: a lower-case letter, then lower-case letters, digits and dashes, in quotes"
                        ))
                    }
                }
            }
            if group == PROJECT_INTAKE {
                match item.as_str() {
                    Some(word) if basics::names::word_ok(word) => continue,
                    _ => {
                        return Err(format!(
                            "{at}: {PROJECT_INTAKE} in [{PROJECTS}.\"{dir}\"] must be the word schedules name this project by: a lower-case letter, then lower-case letters, digits and dashes, in quotes"
                        ))
                    }
                }
            }
            let inner = item.as_table_like().ok_or(format!(
                "{at}: {group} in [{PROJECTS}.\"{dir}\"] is not a setting a project can have ({})",
                PROJECT_KEYS.join(", ")
            ))?;
            for (name, item) in inner.iter() {
                let key = format!("{group}.{name}");
                if RETIRED.contains(&key.as_str()) {
                    continue;
                }
                if !PROJECT_KEYS.contains(&key.as_str()) {
                    return Err(format!(
                        "{at}: {key} in [{PROJECTS}.\"{dir}\"] is not a setting a project can have ({})",
                        PROJECT_KEYS.join(", ")
                    ));
                }
                if item.as_str().is_none() {
                    return Err(format!(
                        "{at}: {key} in [{PROJECTS}.\"{dir}\"] must be a string in quotes"
                    ));
                }
            }
        }
    }
    Ok(())
}

/// `[accounts.ID]` tables: each named by a short id, each with only the keys an account has, as strings. What the
/// values mean (the kind, where the login folder lies) is checked with the rest of the settings ([`accounts_of`]).
pub(super) fn check_accounts(item: &Item, path: &Path) -> Result<(), String> {
    let at = path.display();
    let accounts = item.as_table_like().ok_or(format!(
        "{at}: {ACCOUNTS} is a table of accounts, as [{ACCOUNTS}.work]"
    ))?;
    for (id, item) in accounts.iter() {
        agent::accounts::id_ok(id).map_err(|why| format!("{at}: [{ACCOUNTS}.{id}]: {why}"))?;
        let table = item.as_table_like().ok_or(format!(
            "{at}: [{ACCOUNTS}.{id}] must be a table with {}",
            ACCOUNT_KEYS.join(", ")
        ))?;
        for (key, item) in table.iter() {
            if NOT_IN_THE_FILE.contains(&key.to_ascii_lowercase().as_str()) {
                return Err(format!(
                    "{at}: {key} in [{ACCOUNTS}.{id}]: a key or a password is never written in the settings file. Take \
                     the line out, and give it to `workroom config account {id} key`, which keeps it outside \
                     every sandbox"
                ));
            }
            if !ACCOUNT_KEYS.contains(&key) {
                return Err(format!(
                    "{at}: {key} in [{ACCOUNTS}.{id}] is not something an account has ({})",
                    ACCOUNT_KEYS.join(", ")
                ));
            }
            if key == CONTEXT_TOKENS {
                if item.as_str().is_none() && item.as_integer().is_none() {
                    return Err(format!(
                        "{at}: {key} in [{ACCOUNTS}.{id}] must be a whole number, such as 131072"
                    ));
                }
            } else if key == WANTS_PASSWORD {
                if !matches!(item.as_str(), Some("" | "true" | "false" | UNENCRYPTED))
                    && item.as_bool().is_none()
                {
                    return Err(format!(
                        "{at}: {key} in [{ACCOUNTS}.{id}] is true or false: whether the server asks for a password; or \
                         \"{UNENCRYPTED}\", when it may be sent with nothing encrypted to a server on a private network. The password itself goes to `workroom config account {id} key`"
                    ));
                }
            } else if item.as_str().is_none() {
                return Err(format!(
                    "{at}: {key} in [{ACCOUNTS}.{id}] must be a string in quotes"
                ));
            }
        }
    }
    Ok(())
}

/// A value of a budget's table as text: a string, or a number (`limit = 50`, `limit = 2.5`, `warn_at = 80`).
pub(super) fn budget_value(item: &Item) -> Option<String> {
    match item.as_value()? {
        toml_edit::Value::String(s) => Some(s.value().trim().to_string()),
        toml_edit::Value::Integer(i) => Some(i.value().to_string()),
        toml_edit::Value::Float(f) => Some(f.value().to_string()),
        _ => None,
    }
}

pub(super) fn budget_text_of(table: &dyn toml_edit::TableLike) -> BudgetText {
    let s = |key: &str| table.get(key).and_then(budget_value).unwrap_or_default();
    BudgetText {
        scope: s("scope"),
        measure: s("measure"),
        limit: s("limit"),
        period: s("period"),
        tz: s("tz"),
        warn_at: s("warn_at"),
    }
}

/// `[budgets.ID]` tables: each named by a short id, with only the keys a budget has, and each a budget that can be
/// read (`budgets::Budget::parse`): a limit that is mistyped must not quietly be no limit.
pub(super) fn check_budgets(item: &Item, path: &Path) -> Result<(), String> {
    let at = path.display();
    let budgets = item.as_table_like().ok_or(format!(
        "{at}: {BUDGETS} is a table of budgets, as [{BUDGETS}.month]"
    ))?;
    for (id, item) in budgets.iter() {
        let table = item.as_table_like().ok_or(format!(
            "{at}: [{BUDGETS}.{id}] must be a table with {}",
            BUDGET_KEYS.join(", ")
        ))?;
        for (key, item) in table.iter() {
            if !BUDGET_KEYS.contains(&key) {
                return Err(format!(
                    "{at}: {key} in [{BUDGETS}.{id}] is not something a budget has ({})",
                    BUDGET_KEYS.join(", ")
                ));
            }
            if budget_value(item).is_none() {
                return Err(format!(
                    "{at}: {key} in [{BUDGETS}.{id}] must be a string in quotes or a number"
                ));
            }
        }
        Budget::parse(id, &budget_text_of(table))
            .map_err(|why| format!("{at}: [{BUDGETS}.{id}]: {why}"))?;
    }
    Ok(())
}

/// `[hooks.ID]` tables: each named by a short id, each with only the keys a hook has, as strings, each of the
/// form it must have. Whether the project and the workflow are there is asked when a request comes.
pub(super) fn check_hooks(item: &Item, path: &Path) -> Result<(), String> {
    let at = path.display();
    let hooks = item.as_table_like().ok_or(format!(
        "{at}: {HOOKS} is a table of webhooks, as [{HOOKS}.inbox]"
    ))?;
    for (id, item) in hooks.iter() {
        if !basics::names::word_ok(id) {
            return Err(format!(
                "{at}: [{HOOKS}.{id}]: a hook's id is a lower-case letter, then lower-case letters, digits and dashes"
            ));
        }
        let table = item.as_table_like().ok_or(format!(
            "{at}: [{HOOKS}.{id}] must be a table with {}",
            HOOK_KEYS.join(", ")
        ))?;
        for (key, item) in table.iter() {
            let ok = match (key, item.as_str()) {
                (_, None) => {
                    return Err(format!(
                        "{at}: {key} in [{HOOKS}.{id}] must be a string in quotes"
                    ))
                }
                ("project", Some(v)) => v.starts_with('/'),
                ("workflow", Some(v)) => basics::names::word_ok(v),
                ("org", Some(v)) => basics::names::file_id_ok(v),
                ("title", Some(v)) => basics::names::pointer_ok(v),
                _ => {
                    return Err(format!(
                        "{at}: {key} in [{HOOKS}.{id}] is not something a hook has ({})",
                        HOOK_KEYS.join(", ")
                    ))
                }
            };
            if !ok {
                return Err(format!(
                    "{at}: {key} in [{HOOKS}.{id}] must be {}",
                    match key {
                        "project" => "a project's absolute folder",
                        "workflow" => "a workflow's id",
                        "org" => "an organization's id",
                        _ => "a JSON pointer, such as /issue/title",
                    }
                ));
            }
        }
        if table.get("project").is_none() {
            return Err(format!(
                "{at}: [{HOOKS}.{id}] names no project (project = \"/path/to/project\")"
            ));
        }
    }
    Ok(())
}

/// A hook as its table says it, each value a string. Empty is not set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HookText {
    pub project: String,
    pub workflow: String,
    pub org: String,
    pub title: String,
}

impl HookText {
    pub(super) fn pairs(&self) -> [(&'static str, &str); 4] {
        [
            ("project", &self.project),
            ("workflow", &self.workflow),
            ("org", &self.org),
            ("title", &self.title),
        ]
    }
}

/// `[mcp.ID]` tables: each named by a short id, each with only the keys a tool has: `name`, `command`, `url`,
/// `key_header` and `orgs` strings, `args` a list of strings, `env` a table of strings, `agents` the word `every`. What the values mean is checked with the rest of the
/// settings ([`mcp_of`]).
pub(super) fn check_mcp(item: &Item, path: &Path) -> Result<(), String> {
    let at = path.display();
    let tools = item.as_table_like().ok_or(format!(
        "{at}: {MCP} is a table of tools (MCP servers), as [{MCP}.docs]"
    ))?;
    for (id, item) in tools.iter() {
        agent::mcp::id_ok(id).map_err(|why| format!("{at}: [{MCP}.{id}]: {why}"))?;
        let table = item.as_table_like().ok_or(format!(
            "{at}: [{MCP}.{id}] must be a table with {}",
            MCP_KEYS.join(", ")
        ))?;
        for (key, item) in table.iter() {
            let ok = match key {
                "name" | "command" | "url" | "key_header" | "orgs" => item.as_str().is_some(),
                "agents" => item.as_str() == Some(EVERY_AGENT),
                "args" => item
                    .as_array()
                    .is_some_and(|a| a.iter().all(|v| v.as_str().is_some())),
                "env" => item
                    .as_table_like()
                    .is_some_and(|t| t.iter().all(|(_, v)| v.as_str().is_some())),
                _ => {
                    return Err(format!(
                        "{at}: {key} in [{MCP}.{id}] is not something a tool has ({}); there is no place for a key itself",
                        MCP_KEYS.join(", ")
                    ))
                }
            };
            if !ok {
                return Err(format!(
                    "{at}: {key} in [{MCP}.{id}] must be {}",
                    match key {
                        "args" => "a list of strings in quotes, as [\"--root\", \"/srv/docs\"]",
                        "env" => "a table of strings in quotes, as { NAME = \"value\" }",
                        "agents" => {
                            "\"every\", for a tool every agent gets; without it the tool is for the named agents whose files name it"
                        }
                        _ => "a string in quotes",
                    }
                ));
            }
        }
    }
    Ok(())
}

/// A tool as its table says it. Empty is not set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct McpText {
    /// What the person calls it.
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub url: String,
    /// Every agent gets it (`agents = "every"`), not only the named agents whose files name it.
    pub every: bool,
    /// The header that takes a service's key. The key itself is never in the file (`keys.rs`).
    pub key_header: String,
    /// The organizations whose agents may use a service with a key, split at commas; empty for none.
    pub orgs: String,
}

impl McpText {
    /// The organizations its key is for, each id once.
    pub fn org_ids(&self) -> Vec<String> {
        words_of(&self.orgs)
    }

    /// The tool, checked, or why it is refused.
    pub fn server(&self, id: &str) -> Result<McpServer, String> {
        McpServer::parse(id, &self.command, &self.args, &self.env, &self.url)?
            .with_key(&self.key_header, &self.org_ids())
    }
}

/// The words of a list written with commas, each once, in the order they are in.
fn words_of(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in text.split(',').map(str::trim).filter(|w| !w.is_empty()) {
        if !out.iter().any(|have| have == word) {
            out.push(word.to_string());
        }
    }
    out
}

/// An account as its table says it, each value a string. Empty is not set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AccountText {
    pub kind: String,
    pub label: String,
    pub login_dir: String,
    pub program: String,
    pub base_url: String,
    pub model: String,
    /// The computer its model runs on, as the person calls it.
    pub runs_on: String,
    pub api: String,
    pub key_header: String,
    /// "true" when the model server asks for a password, else empty.
    pub wants_password: String,
    /// The digits of the number, whether the file has it as a number or in quotes.
    pub context_tokens: String,
    /// For an account of an open ACP agent (`acp`): the words after its program, its network list and its sign-in
    /// file.
    pub args: String,
    pub egress: String,
    pub login_file: String,
    /// The organizations whose projects may run as it, split at commas; empty for every one.
    pub orgs: String,
}

impl AccountText {
    /// The organizations that may use it, each id once; none for every organization.
    pub fn org_ids(&self) -> Vec<String> {
        words_of(&self.orgs)
    }

    /// Its address is another one now: a yes to send its key unencrypted was given for the old one.
    pub fn key_elsewhere(&mut self) {
        if self.wants_password == UNENCRYPTED {
            self.wants_password = "true".into();
        }
    }

    pub fn pairs(&self) -> [(&'static str, &str); 15] {
        [
            ("kind", &self.kind),
            ("label", &self.label),
            ("login_dir", &self.login_dir),
            ("program", &self.program),
            ("base_url", &self.base_url),
            ("model", &self.model),
            (RUNS_ON, &self.runs_on),
            ("api", &self.api),
            ("key_header", &self.key_header),
            (WANTS_PASSWORD, &self.wants_password),
            (CONTEXT_TOKENS, &self.context_tokens),
            ("args", &self.args),
            ("egress", &self.egress),
            ("login_file", &self.login_file),
            ("orgs", &self.orgs),
        ]
    }
}
