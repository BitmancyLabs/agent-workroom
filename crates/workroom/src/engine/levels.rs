//! Where each value of a project comes from: the levels a setting passes through, in one fixed order, and the one
//! that holds.
//!
//! The order is the same for every setting: Workroom's own default (built-in), this computer's settings file (or its
//! environment), the project's organization, the project. The nearest level that sets a value wins, with one
//! exception: an organization never sets a value, it only holds one back (a limit, [`crate::orgs::LIMIT_KEYS`]), so
//! its word counts only when it is stricter than the value that would win without it. A task then runs with what
//! its project has here; its own choices (agent, model, mode) are on its page.

use super::*;
use crate::settings::{self, Settings, PROJECT_KEYS};
use serde_json::{json, Value};

/// The levels, nearest last, as the page shows them from left to right.
pub const ORDER: [&str; 4] = ["builtin", "computer", "org", "project"];

impl Engine {
    /// The levels of each setting a project can have of its own or its organization can limit: each level's value
    /// (none where that level does not set it), the value in use, the level it comes from, and whether the
    /// organization held it back. Also which agent new work on the project runs as, and why.
    pub(super) fn project_levels(&self, project: &Value, s: &Settings) -> Value {
        let dir = project["path"].as_str().unwrap_or("").to_string();
        let org_id = self.org_of_project(project);
        let org = self.org_limits(&org_id);
        let org_name = if org.name.is_empty() {
            org_id.clone()
        } else {
            org.name.clone()
        };
        let every = s.resolve(&self.cfg.flags);
        // What an agent may do first (the keys an organization can limit), then the rest a project can set.
        let mut keys: Vec<&str> = crate::orgs::LIMIT_KEYS.to_vec();
        keys.extend(
            PROJECT_KEYS
                .iter()
                .filter(|k| !crate::orgs::LIMIT_KEYS.contains(k)),
        );
        let rows: Vec<Value> = keys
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
                let limit = org.limit(key).map(str::to_string);
                let (wins, from) = match (&own, &computer) {
                    (Some(v), _) => (Some(v.clone()), "project"),
                    (None, Some(v)) => (Some(v.clone()), "computer"),
                    (None, None) => (builtin.clone(), "builtin"),
                };
                let in_use = wins
                    .as_deref()
                    .map(|w| org.held(key, w).to_string())
                    .or_else(|| limit.clone());
                let held = in_use != wins;
                json!({
                    "key": key,
                    "label": one.label,
                    "section": one.section,
                    "choice_labels": words["choice_labels"],
                    "levels": {"builtin": builtin, "computer": computer, "org": limit, "project": own},
                    // How this computer sets it: in the settings file, from an environment variable, or a flag.
                    "computer_by": by,
                    "variable": one.var,
                    "in_use": in_use,
                    "from": if held { "org" } else { from },
                    "held": held,
                    "project_can": one.project,
                    // A list a project sets takes the place of this computer's list; it does not add to it.
                    "list": matches!(one.shape, settings::Shape::List(_)),
                    "org_can": crate::orgs::LIMIT_KEYS.contains(&key),
                })
            })
            .collect();
        json!({
            "order": ORDER,
            "org": {"id": org_id, "name": org_name},
            "rows": rows,
            "new_work": self.new_work_levels(project, &dir),
        })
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

#[cfg(test)]
mod tests {
    use super::ORDER;

    /// The order is the one the page and the docs say: nearest last.
    #[test]
    fn levels_go_from_workroom_to_the_project() {
        assert_eq!(ORDER, ["builtin", "computer", "org", "project"]);
    }
}
