//! Where each value of a project comes from: the levels a setting passes through, in one fixed order, and the one
//! that holds.
//!
//! The order is the same for every setting: Workroom's own default (built-in), this computer's settings file (or its
//! environment), the project's organization, the workspace it is in, the project. The nearest level that sets a value wins,
//! with one exception: an organization and a workspace never set a value, they only hold one back (a limit,
//! [`crate::orgs::LIMIT_KEYS`]), so their word counts only when it is stricter than the value that would win without it. The
//! workspace is a level only where the project names one: without it an answer says nothing of workspaces. A task then runs
//! with what its project has here; its own choices (agent, model, mode) are on its page.

use super::*;
use crate::orgs::stricter;
use crate::settings::sandbox_off::{AGENT_SANDBOX, SANDBOX_OFF};
use crate::settings::{self, Settings, PROJECT_KEYS};
use serde_json::{json, Value};

/// The levels, nearest last, as the page shows them from left to right.
pub const ORDER: [&str; 4] = ["builtin", "computer", "org", "project"];
/// The same for a project that names a workspace.
const ORDER_WITHIN: [&str; 5] = ["builtin", "computer", "org", "workspace", "project"];

/// The settings the levels say, in their order: what an agent may do first (the keys an organization can limit), then the
/// rest a project can set. The computer's switch for no sandbox is no row of its own: what it and every organization let
/// through is in the project's.
fn keys_shown() -> Vec<&'static str> {
    let limited = crate::orgs::LIMIT_KEYS;
    let rest = PROJECT_KEYS.iter().filter(|k| !limited.contains(k));
    let first = limited.iter().filter(|k| **k != SANDBOX_OFF);
    first.chain(rest).copied().collect()
}

/// Says which organization holds each value back: one of the others that hold a task (`also`), or the one it is in
/// (`now_in`), which is not always the one it was made in.
fn name_which(rows: &mut [Value], also: &[crate::orgs::Org], now_in: &str) {
    for row in rows.iter_mut().filter(|r| r["from"] == "org") {
        let word = row["in_use"].as_str().unwrap_or("");
        let key = row["key"].as_str().unwrap_or("");
        let other = also.iter().find(|org| org.limit(key) == Some(word));
        row["held_by"] = json!({"name": other.map_or(now_in, |org| &org.name)});
    }
}

impl Engine {
    /// The levels of each setting a project can have of its own or its organization can limit: each level's value
    /// (none where that level does not set it), the value in use, the level it comes from, and whether the
    /// organization or the workspace held it back. Also which agent new work on the project runs as, and why.
    pub(super) fn project_levels(&self, project: &Value, s: &Settings) -> Value {
        self.levels_in(project, s, self.org_of_project(project))
    }

    /// The same for a project as it is in the organization `org_id`.
    fn levels_in(&self, project: &Value, s: &Settings, org_id: String) -> Value {
        let dir = project.folder().to_string();
        let holds = self.holds_in(&self.agents(), &dir, &org_id);
        let (org, within) = (&holds.org, holds.workspace.as_ref());
        let org_name = if org.name.is_empty() {
            org_id.clone()
        } else {
            org.name.clone()
        };
        let every = s.resolve(&self.cfg.flags);
        let rows: Vec<Value> = keys_shown()
            .iter()
            .filter_map(|key| settings::setting(key))
            .map(|one| {
                let key = one.key;
                let words = super::settings_page::page_words(one);
                let builtin = words["default"].as_str().map(str::to_string);
                let resolved = every.iter().find(|r| r.key == key);
                let computer = resolved
                    .filter(|r| r.by != "default")
                    .and_then(|r| r.value.clone());
                let by = resolved.map(|r| r.by).unwrap_or("default");
                let own = if one.project {
                    s.project_value(&dir, key)
                } else {
                    None
                };
                let not_as_set = how_runs::not_as_set(s, key, Some(&dir));
                let limit = match org.limit(SANDBOX_OFF) {
                    Some("never") if key == AGENT_SANDBOX => Some("on".to_string()),
                    _ => org.limit(key).map(str::to_string),
                };
                let (wins, from) = match (&own, &computer) {
                    (Some(v), _) => (Some(v.clone()), "project"),
                    (None, Some(v)) => (Some(v.clone()), "computer"),
                    (None, None) => (builtin.clone(), "builtin"),
                };
                let by_org = wins
                    .as_deref()
                    .map(|w| not_as_set.map_or(org.held(key, w), |_| "on").to_string())
                    .or_else(|| limit.clone());
                // Then the workspace's, which counts where it is stricter still.
                let here = within.and_then(|w| w.limit(key));
                let in_use = match (&by_org, here) {
                    (Some(word), Some(cap)) => Some(stricter(key, word, cap).to_string()),
                    (None, Some(cap)) => Some(cap.to_string()),
                    (word, None) => word.clone(),
                };
                let by_workspace = in_use != by_org;
                let held = in_use != wins;
                let mut row = json!({
                    "key": key,
                    "label": one.label,
                    "section": one.section,
                    "choice_labels": words["choice_labels"],
                    "levels": {"builtin": builtin, "computer": computer, "org": limit, "project": own},
                    // How this computer sets it: in the settings file, from an environment variable, or a flag.
                    "computer_by": by,
                    "variable": one.var,
                    "in_use": in_use,
                    "from": if by_workspace { "workspace" } else if held && (limit.is_some() || not_as_set.is_none()) { "org" } else if held { "computer" } else { from },
                    "held": held,
                    // Why, where it is not this organization's limit alone.
                    "not_as_set": not_as_set,
                    "project_can": one.project,
                    // A list a project sets takes the place of this computer's list; it does not add to it.
                    "list": matches!(one.shape, settings::Shape::List(_)),
                    "org_can": key == AGENT_SANDBOX || crate::orgs::LIMIT_KEYS.contains(&key),
                });
                if within.is_some() && crate::workspaces::LIMIT_KEYS.contains(&key) {
                    row["levels"]["workspace"] = json!(here);
                }
                // The organization's file says it is set for everyone.
                if org.only.iter().any(|only| only == key) {
                    row["for_everyone"] = json!(true);
                }
                row
            })
            .collect();
        let mut levels = json!({
            "order": ORDER,
            "org": {"id": org_id, "name": org_name},
            "rows": rows,
            "new_work": self.new_work_levels(project, &dir),
        });
        if let Some(w) = within {
            levels["order"] = json!(ORDER_WITHIN);
            // `problem`: why it cannot be used, so that everything it could hold back is held back.
            levels["workspace"] = json!({"id": w.id, "name": w.name, "problem": w.problem});
        }
        levels
    }

    /// Which agent new work on the project runs as when nobody chooses, by level: the default login (built-in),
    /// `agent.default` (this computer), the project's own choice for new tasks. An organization has no say in it.
    fn new_work_levels(&self, project: &Value, dir: &str) -> Value {
        let agents = self.agents();
        let offered = agents.offered(dir);
        let name = |word: &str| {
            offered
                .iter()
                .find(|o| o.id == word)
                .map(|o| agents.name_of(o))
        };
        let builtin = offered.first().map(|o| agents.name_of(o));
        let computer = if agents.default.is_empty() {
            None
        } else {
            Some(name(&agents.default).unwrap_or_else(|| agents.default.clone()))
        };
        let chosen = project["task_kind"].as_str().unwrap_or("");
        let own = (!chosen.is_empty()).then(|| name(chosen).unwrap_or_else(|| chosen.to_string()));
        let own_runs = !chosen.is_empty() && name(chosen).is_some();
        let (in_use, from) = if own_runs {
            (own.clone(), "project")
        } else {
            match agents.default_for(dir) {
                Ok(w) if w.is_empty() => (builtin.clone(), "builtin"),
                Ok(w) => (
                    name(&w),
                    if agents.default.is_empty() {
                        "builtin"
                    } else {
                        "computer"
                    },
                ),
                Err(_) => (None, "none"),
            }
        };
        json!({
            "levels": {"builtin": builtin, "computer": computer, "org": null, "project": own},
            "in_use": in_use,
            "from": from,
        })
    }
}

impl Engine {
    /// Why a task works as it does: each of its choices and rules with the value in use and the level it comes from.
    /// The task's own choices (its agent, model, thinking and mode) are the nearest level; its rules and network come
    /// from its project's levels, held to the organization the task was made in too. `GET /api/tasks/N/levels`.
    pub fn task_levels(&self, task_id: i64) -> R<Value> {
        let task = self.task(task_id)?;
        let project = self.row("projects", task.project_id)?;
        let s = Settings::load().map_err(unusable)?;
        let mut lv = self.levels_in(&project, &s, self.org_now(&task)?);
        let agent = self.agent_of_task(task_id).ok();
        let agents = self.agents();
        // Who it runs as: a named agent, or a login chosen when it was made (or moved since), or the default login.
        let runs_as = agent.as_ref().map(|a| agents.name_of(a));
        let (who, who_from) = if !task.named_agent.is_empty() {
            let name = if task.agent_name.is_empty() {
                task.named_agent.clone()
            } else {
                task.agent_name.clone()
            };
            (
                Some(match &runs_as {
                    Some(r) => format!("{name}, runs as {r}"),
                    None => name,
                }),
                "task",
            )
        } else if !task.kind.is_empty() {
            (runs_as.clone(), "task")
        } else {
            (runs_as.clone(), "builtin")
        };
        let own = |v: &str, what: &str| {
            if v.is_empty() {
                json!({"in_use": what, "from": "builtin"})
            } else {
                json!({"in_use": v, "from": "task"})
            }
        };
        // The rules it runs with now, as its own organization holds them, and the workspaces of the projects it changes; the
        // levels say where each came from.
        let holds = self.holds_task(&task)?;
        // The workspace whose limit this word is, where the organization's own is not as strict.
        let by_workspace = |key: &str, word: &str| {
            let mut all = holds.workspace.iter().chain(&holds.others);
            let found = all.find(|w| w.limit(key) == Some(word));
            found.filter(|_| holds.org.limit(key) != Some(word))
        };
        let now_in = lv["org"]["name"].as_str().unwrap_or("").to_string();
        if let (Some(a), Some(rows)) = (&agent, lv["rows"].as_array_mut()) {
            for row in rows.iter_mut() {
                let key = row["key"].as_str().unwrap_or("").to_string();
                let now = row["in_use"].as_str().unwrap_or("").to_string();
                let word = match key.as_str() {
                    "rules.edits" => a.rules.edits.word().to_string(),
                    "rules.commands" => a.rules.commands.word().to_string(),
                    "rules.other_tools" => a.rules.other_tools.word().to_string(),
                    "rules.read_commands" if a.rules.read_commands => "allow".into(),
                    "rules.read_commands" => "ask".into(),
                    "messages.reach" | "sessions.reach" => holds.reach(&key, &now),
                    _ => continue,
                };
                if now == word {
                    continue;
                }
                row["in_use"] = json!(word);
                row["held"] = json!(true);
                row["from"] = json!("org");
                if let Some(w) = by_workspace(&key, &word) {
                    row["from"] = json!("workspace");
                    // The one that holds it, which is not always the one its own project is in.
                    row["held_by"] = json!({"name": w.name, "problem": w.problem});
                }
            }
            name_which(rows, &holds.also, &now_in);
        }
        lv["task"] = json!({
            "id": task_id,
            "org": if task.org.is_empty() { crate::orgs::DEFAULT } else { task.org.as_str() },
            "org_name": task.org_name,
            "agent": {"in_use": who, "from": who_from},
            "model": own(&task.model, "the program's own choice"),
            "effort": own(&task.effort, "the program's own choice"),
            "mode": own(&task.mode, "asks as the rules say"),
            "network": agent.as_ref().map(|a| a.reaches()),
            "no_sandbox": self.has_no_sandbox(task_id),
        });
        // Whose standing notes its agent is told, as the task keeps them and the record has them (`workspace_notes`).
        // Model only is told no such notes, an organization's neither (`acp_argv`).
        let told = agent.as_ref().is_some_and(|a| a.kind != AgentKind::Model);
        if told && !task.workspace_notes.is_empty() {
            lv["task"]["workspace_notes_of"] = json!(task.workspace_name);
        }
        lv["problem"] = json!(self.agents_problem());
        Ok(lv)
    }
}

#[cfg(test)]
mod tests {
    use super::{ORDER, ORDER_WITHIN};

    /// The order is the one the page and the docs say: nearest last.
    #[test]
    fn levels_go_from_workroom_to_the_project() {
        assert_eq!(ORDER, ["builtin", "computer", "org", "project"]);
        let without = ORDER_WITHIN.iter().filter(|l| **l != "workspace");
        assert_eq!(without.copied().collect::<Vec<_>>(), ORDER);
        assert_eq!(ORDER_WITHIN[3], "workspace", "between the two");
    }
}
