//! The tables of the file named by an id: accounts, budgets, hooks and tools (MCP servers).

use super::*;

impl Settings {
    /// The ids of the accounts in the file, in the file's order.
    pub fn account_ids(&self) -> Vec<String> {
        entries::names(&self.doc, ACCOUNTS)
    }

    /// An account's table, as written.
    pub fn account_text(&self, id: &str) -> Option<AccountText> {
        let table = entries::entry(&self.doc, ACCOUNTS, id)?;
        let s = |key: &str| entries::trimmed(table, key);
        Some(AccountText {
            kind: s("kind"),
            label: s("label"),
            login_dir: s("login_dir"),
            program: s("program"),
            base_url: s("base_url"),
            model: s("model"),
            runs_on: s(RUNS_ON),
            api: s("api"),
            key_header: s("key_header"),
            wants_password: match table.get(WANTS_PASSWORD).and_then(Item::as_bool) {
                Some(wants) => wants.to_string(),
                None => s(WANTS_PASSWORD),
            }
            .replace("false", ""),
            context_tokens: match table.get(CONTEXT_TOKENS).and_then(Item::as_integer) {
                Some(n) => n.to_string(),
                None => s(CONTEXT_TOKENS),
            },
            args: s("args"),
            egress: s("egress"),
            login_file: s("login_file"),
            orgs: s("orgs"),
        })
    }

    /// Write an account's table, or take it out. Values that are empty are left out; the last account takes the
    /// table of accounts with it.
    pub fn put_account(&mut self, id: &str, new: Option<&AccountText>) {
        // The context size is written as a number when it is one, and "true" of a password as the word it is; what is
        // neither is refused when the accounts are checked, before the file is saved.
        let item = |key: &str, v: &str| match (key, v.parse::<i64>()) {
            (CONTEXT_TOKENS, Ok(n)) => value(n),
            (WANTS_PASSWORD, _) if v == "true" => value(true),
            _ => entries::text(v),
        };
        let keys = new.map(|a| a.pairs().map(|(key, v)| (key, item(key, v))));
        entries::put(&mut self.doc, ACCOUNTS, id, keys);
    }

    /// The ids of the budgets in the file, in the file's order.
    pub(crate) fn budget_ids(&self) -> Vec<String> {
        entries::names(&self.doc, BUDGETS)
    }

    /// A budget's table, as written.
    pub fn budget_text(&self, id: &str) -> Option<BudgetText> {
        entries::entry(&self.doc, BUDGETS, id).map(budget_text_of)
    }

    /// Every budget of the file, read and checked.
    pub fn budgets(&self) -> Result<Vec<Budget>, String> {
        self.budget_ids()
            .iter()
            .map(|id| {
                Budget::parse(id, &self.budget_text(id).unwrap_or_default())
                    .map_err(|why| format!("[{BUDGETS}.{id}]: {why}"))
            })
            .collect()
    }

    /// Write a budget's table, or take it out. Values that are empty are left out, numbers are written as
    /// numbers, and the last budget takes the table of budgets with it.
    pub fn put_budget(&mut self, id: &str, new: Option<&BudgetText>) {
        let number = |v: &str| {
            let whole = v.parse::<i64>().map(value);
            whole.or_else(|_| v.parse::<f64>().map(value))
        };
        let item = |key: &str, v: &str| match key {
            "limit" | "warn_at" => number(v).unwrap_or_else(|_| entries::text(v)),
            _ => entries::text(v),
        };
        let keys = new.map(|b| b.pairs().map(|(key, v)| (key, item(key, v))));
        entries::put(&mut self.doc, BUDGETS, id, keys);
    }

    /// The ids of the hooks in the file, in the file's order.
    pub(crate) fn hook_ids(&self) -> Vec<String> {
        entries::names(&self.doc, HOOKS)
    }

    /// A hook's table, as written.
    pub fn hook_text(&self, id: &str) -> Option<HookText> {
        let table = entries::entry(&self.doc, HOOKS, id)?;
        let s = |key: &str| entries::trimmed(table, key);
        Some(HookText {
            project: s("project"),
            workflow: s("workflow"),
            org: s("org"),
            title: s("title"),
        })
    }

    /// Every hook of the file, by its id.
    pub fn hooks(&self) -> BTreeMap<String, HookText> {
        self.hook_ids()
            .into_iter()
            .filter_map(|id| Some((id.clone(), self.hook_text(&id)?)))
            .collect()
    }

    /// Write a hook's table, or take it out. Values that are empty are left out; the last hook takes the table of
    /// hooks with it.
    pub fn put_hook(&mut self, id: &str, new: Option<&HookText>) {
        let keys = new.map(|h| h.pairs().map(|(key, v)| (key, entries::text(v))));
        entries::put(&mut self.doc, HOOKS, id, keys);
    }

    /// The ids of the tools (MCP servers) in the file, in the file's order.
    pub fn mcp_ids(&self) -> Vec<String> {
        entries::names(&self.doc, MCP)
    }

    /// A tool's table, as written.
    pub fn mcp_text(&self, id: &str) -> Option<McpText> {
        let table = entries::entry(&self.doc, MCP, id)?;
        Some(McpText {
            name: entries::trimmed(table, "name"),
            every: entries::trimmed(table, "agents") == EVERY_AGENT,
            command: entries::trimmed(table, "command"),
            url: entries::trimmed(table, "url"),
            key_header: entries::trimmed(table, "key_header"),
            orgs: entries::trimmed(table, "orgs"),
            args: table
                .get("args")
                .and_then(Item::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            env: table
                .get("env")
                .and_then(Item::as_table_like)
                .map(|t| {
                    t.iter()
                        .filter_map(|(k, v)| Some((k.to_string(), v.as_str()?.to_string())))
                        .collect()
                })
                .unwrap_or_default(),
        })
    }

    /// The ids of the tools every agent gets.
    pub fn mcp_every(&self) -> Vec<String> {
        let every = |id: &String| self.mcp_text(id).is_some_and(|t| t.every);
        self.mcp_ids().into_iter().filter(every).collect()
    }

    /// What the person calls each tool that has a name of its own, by its id.
    pub fn mcp_names(&self) -> BTreeMap<String, String> {
        self.mcp_ids()
            .into_iter()
            .filter_map(|id| {
                let name = self.mcp_text(&id)?.name;
                (!name.is_empty()).then_some((id, name))
            })
            .collect()
    }

    /// Write a tool's table, or take it out. What is empty is left out; the last tool takes the table of tools
    /// with it.
    pub fn put_mcp(&mut self, id: &str, new: Option<&McpText>) {
        let list = |args: &[String]| match args {
            [] => Item::None,
            _ => value(args.iter().map(String::as_str).collect::<Array>()),
        };
        let variables = |env: &[(String, String)]| {
            let mut table = InlineTable::new();
            for (name, v) in env {
                table.insert(name, v.as_str().into());
            }
            if table.is_empty() {
                Item::None
            } else {
                value(table)
            }
        };
        let keys = new.map(|tool| {
            [
                ("name", entries::text(&tool.name)),
                ("command", entries::text(&tool.command)),
                ("url", entries::text(&tool.url)),
                ("args", list(&tool.args)),
                ("env", variables(&tool.env)),
                (
                    "agents",
                    entries::text(if tool.every { EVERY_AGENT } else { "" }),
                ),
                ("key_header", entries::text(&tool.key_header)),
                ("orgs", entries::text(&tool.orgs)),
            ]
        });
        entries::put(&mut self.doc, MCP, id, keys);
    }
}
