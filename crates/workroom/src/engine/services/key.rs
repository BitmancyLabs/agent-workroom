//! The key a service on the internet wants: given, replaced and taken away by the person, and for which organizations
//! it works. The key's file is `keys.rs`; how it is sent, and kept out of what the service answers, `web/service.rs`.
//!
//! - A key acts as one person's sign-in at the service, so it reaches the agents of the organizations the person names
//!   and no others ([`McpServer::works_in`]): of the open one, when they name none. With no organization left it is
//!   nobody's. The rule holds where a task gets its tools ([`Engine::may_have_tools`]), which is asked again before
//!   each call, so taking an organization away counts for a turn that runs.
//! - The first key, another header and another organization change what the tool is: what was allowed for it asks again
//!   ([`Engine::drop_tool_grants`]), and so does "Before you start". Another key in place of the old one changes nothing
//!   of that.
//! - Taking the key away leaves the header and the organizations as they were: the tool stays theirs, and nothing is
//!   sent to the service until there is a key again.

use super::super::settings_page::SAVING_SETTINGS;
use super::*;
use crate::keys::{self, Owner};
use crate::keys_cli;
use crate::settings::{McpText, Settings};
use crate::web::Keyed;

/// How the key of a service is read for each request to it. None for one that wants no key.
pub(super) fn keyed(home: &Path, tool: &McpServer) -> Option<Keyed> {
    let bound = keys::Bound::of_tool(tool)?;
    let header = tool.key()?.header.clone();
    let (home, id) = (home.to_path_buf(), tool.id.clone());
    Some(Keyed {
        header,
        key: Arc::new(move || keys::for_place(&home, Owner::Tool(&id), &bound)),
    })
}

/// The organizations a request names, checked: each is there. None when it names none.
fn orgs_named(body: &Value) -> R<Option<Vec<String>>> {
    const SHAPE: &str = "orgs is a list of organizations' ids, with one at least";
    let list = match body.get("orgs") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Array(list)) if !list.is_empty() => list,
        Some(_) => return Err(no(400, SHAPE)),
    };
    let mut orgs = Vec::new();
    for org in list {
        let org = org.as_str().ok_or_else(|| no(400, SHAPE))?;
        super::super::orgs::usable(org)?;
        orgs.push(org.to_string());
    }
    Ok(Some(orgs))
}

impl Engine {
    /// What is told of a service's key: never the key. None for a tool that wants none.
    pub(in crate::engine) fn tool_key_told(&self, tool: &McpServer) -> Option<Value> {
        let bound = keys::Bound::of_tool(tool)?;
        Some(super::super::account_keys::told(
            &self.home,
            Owner::Tool(&tool.id),
            &bound,
        ))
    }

    /// The tools of `ids` whose key is not for the organization the task is in now. No file and no table is read
    /// where no tool has a key.
    pub(in crate::engine) fn tools_of_others(
        &self,
        task_id: i64,
        ids: &[String],
    ) -> R<Vec<String>> {
        let here = self.agents();
        let with_key: Vec<&McpServer> = here
            .mcp
            .iter()
            .filter(|m| m.key().is_some() && ids.contains(&m.id))
            .collect();
        if with_key.is_empty() {
            return Ok(Vec::new());
        }
        // Where it is now, wherever it was made: the project may have moved.
        let is_in = |org: &String| self.is_open_in(&Thing::Task(task_id), org);
        let may = |m: &McpServer| m.key().is_some_and(|k| k.orgs.iter().any(is_in));
        Ok(with_key
            .into_iter()
            .filter(|m| !may(m))
            .map(|m| m.id.clone())
            .collect())
    }

    /// Refused when one of these tools has a key that is not for the organization the task is in.
    pub(in crate::engine) fn may_have_tools(&self, task_id: i64, ids: &[String]) -> R<()> {
        match self.tools_of_others(task_id, ids)?.first() {
            Some(id) => Err(not_for_here(id)),
            None => Ok(()),
        }
    }

    /// The same for the agents of an organization, before there is a task.
    pub(in crate::engine) fn may_have_tools_in(&self, org: &str, ids: &[String]) -> R<()> {
        let here = self.agents();
        match here
            .mcp
            .iter()
            .find(|m| ids.contains(&m.id) && !m.works_in(org))
        {
            Some(m) => Err(not_for_here(&m.id)),
            None => Ok(()),
        }
    }

    /// Give a service's tools a key: `{"key", "header", "orgs"}`. Without `header` it goes where it went, else in
    /// `authorization` as most services take it; without `orgs` it works where it did, else in the `open` organization.
    /// Without `key` the one that is kept stays, for a change of the organizations. The answer never holds the key.
    pub fn set_tool_key(self: &Arc<Self>, id: &str, body: &Value, open: Option<&str>) -> R<Value> {
        let named = orgs_named(body)?;
        let word = |name: &str| match body.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.trim().to_string()).filter(|s| !s.is_empty())),
            Some(_) => Err(no(400, format!("{name} is a string"))),
        };
        let (key, header) = (word("key")?, word("header")?);
        if let Some(key) = &key {
            keys::acceptable(key).map_err(|why| no(400, why))?;
        }
        let _one = lock(&SAVING_SETTINGS);
        let before = Settings::load().map_err(unusable)?;
        let was = before.mcp_text(id).ok_or_else(|| not_found("tool", id))?;
        let checked = |text: &McpText| {
            text.server(id)
                .map_err(|why| no(400, format!("not saved: [mcp.{id}]: {why}")))
        };
        let had = checked(&was)?;
        let mut text = was.clone();
        if let Some(header) = header {
            text.key_header = header;
        } else if text.key_header.is_empty() {
            text.key_header = agent::mcp::KEY_HEADER.into();
        }
        if let Some(orgs) = named {
            text.orgs = orgs.join(", ");
        } else if had.key().is_none_or(|k| k.orgs.is_empty()) {
            let open = open.ok_or_else(|| {
                no(
                    400,
                    "say for which organizations the key is, as {\"orgs\": [\"default\"]}",
                )
            })?;
            super::super::orgs::usable(open)?;
            text.orgs = open.to_string();
        }
        let now = checked(&text)?;
        let bound =
            keys::Bound::of_tool(&now).ok_or_else(|| no(400, keys_cli::tool_takes_none(id)))?;
        let whose = Owner::Tool(id);
        if key.is_none() {
            let kept = keys::status(&self.home, whose).map_err(|why| no(409, why))?;
            if kept.is_none_or(|held| held.bound != bound) {
                return Err(no(400, "give the key as {\"key\": \"...\"}"));
            }
        }
        // The settings first: with them the tool wants a key, and until it is there nothing is sent.
        let changed = had != now;
        let after = {
            let mut after = before.clone();
            after.put_mcp(id, Some(&text));
            after
        };
        if changed {
            let shown = self.mcp_in(&after, id)?;
            self.save_mcp(&before, &after, "settings.mcp.change", shown, Some(id))?;
        }
        if let Some(key) = &key {
            keys_cli::set_recorded(&self.home, whose, key, &bound, "page", |mut detail| {
                detail["orgs"] = json!(now.key().map(|k| &k.orgs));
                self.rec("person", "mcp.key.set", keys_cli::SUBJECT, detail)
            })
            .map_err(|why| {
                // The tool as it was: with the old key, or with none.
                let back = !changed || {
                    let shown = self.mcp_in(&before, id).unwrap_or_else(|_| json!({"id": id}));
                    self.save_mcp(&after, &before, "settings.mcp.change", shown, Some(id))
                        .is_ok()
                };
                let and = if back {
                    ""
                } else {
                    ". The tool wants a key in the settings now, and gets none sent until you give it one"
                };
                no(500, format!("{why}{and}"))
            })?;
        }
        let consent_needed = self.require_consent().is_err();
        let mut said = format!(
            "{} It is sent only to {}, by Workroom itself, for the agents of {}.",
            if key.is_some() {
                "Key kept outside every sandbox."
            } else {
                "Saved."
            },
            bound.words(),
            now.key().map_or(String::new(), |k| k.orgs.join(", ")),
        );
        if consent_needed {
            said.push_str(" \"Before you start\" asks you again before the next agent starts.");
        }
        Ok(json!({
            "ok": true, "key": self.tool_key_told(&now), "tool": self.mcp_in(&after, id)?,
            "said": said, "consent_needed": consent_needed,
        }))
    }

    /// Take a service's key away. It is not sent from the next request on, also for a turn that runs.
    pub fn remove_tool_key(self: &Arc<Self>, id: &str) -> R<Value> {
        let _one = lock(&SAVING_SETTINGS);
        let settings = Settings::load().map_err(unusable)?;
        let tool = settings.mcp_text(id).ok_or_else(|| not_found("tool", id))?;
        let removed = self.drop_tool_key(id, &tool).map_err(|why| no(500, why))?;
        Ok(json!({
            "ok": true, "same": !removed, "key": {"set": false, "usable": false},
            "said": if removed {
                "Key removed from this computer. Nothing is sent to the service until you give it one again. To end the \
                 key itself, revoke it where it was made."
            } else {
                "There was no key."
            },
        }))
    }

    /// Delete the key's file of a tool, if there is one, and write that down. Whether there was one.
    pub(in crate::engine) fn drop_tool_key(
        &self,
        id: &str,
        tool: &McpText,
    ) -> Result<bool, String> {
        let whose = Owner::Tool(id);
        let bound = keys::status(&self.home, whose)
            .ok()
            .flatten()
            .map(|h| h.bound);
        keys_cli::remove_recorded(
            &self.home,
            whose,
            |last4| {
                let mut detail = match &bound {
                    Some(bound) => keys_cli::detail(whose, bound, last4, "page"),
                    None => json!({"tool": id, "via": "page"}),
                };
                detail["orgs"] = json!(tool.org_ids());
                detail
            },
            // The key is gone by then: what is left to do is to say so.
            |detail| {
                self.happened("person", "mcp.key.remove", keys_cli::SUBJECT, detail);
                Ok(())
            },
        )
    }
}

impl Engine {
    /// An organization that was taken away has no tool's key any more: another one made later under its name is not
    /// the one the person gave it for. Why not, when it could not be done.
    pub(in crate::engine) fn no_keys_for(self: &Arc<Self>, org: &str) -> R<()> {
        let _one = lock(&SAVING_SETTINGS);
        for id in Settings::load().map_err(unusable)?.mcp_ids() {
            let before = Settings::load().map_err(unusable)?;
            let Some(mut text) = before.mcp_text(&id) else {
                continue;
            };
            let mut orgs = text.org_ids();
            if !orgs.iter().any(|o| o == org) {
                continue;
            }
            orgs.retain(|o| o != org);
            text.orgs = orgs.join(", ");
            let mut after = before.clone();
            after.put_mcp(&id, Some(&text));
            let shown = self.mcp_in(&after, &id)?;
            self.save_mcp(&before, &after, "settings.mcp.change", shown, Some(&id))?;
        }
        Ok(())
    }
}

fn not_for_here(id: &str) -> Refusal {
    no(
        409,
        format!(
            "the tool {id} has a key that is not for this organization, so its agents do not get it: take the tool \
             back from the agent, or give the key for this organization too, under Tools"
        ),
    )
}
