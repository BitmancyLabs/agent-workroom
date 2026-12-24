//! The keys people give Workroom for an account: kept, taken away, and what is told of one, never the key. Of a tool's
//! key, which `services/key.rs` keeps, what is told, and whose agents it is for. The key file is `keys.rs`, and the
//! accounts themselves are in `accounts.rs`.

use super::accounts::Row;
use super::settings_page::SAVING_SETTINGS;
use super::*;
use crate::keys::{self, Owner};
use crate::keys_cli;
use crate::settings::Settings;
use crate::web::Keyed;
use agent::mcp::McpServer;

/// What is told of a key account's key: never the key. None for an account with no key.
pub(super) fn key_told(home: &Path, row: &Row) -> Option<Value> {
    let bound = row.server.as_ref().and_then(keys::Bound::of)?;
    Some(told(home, Owner::Account(&row.id), &bound))
}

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

/// What is told of a key that is wanted for `bound`: whether there is one, and whether it can be used.
pub(super) fn told(home: &Path, whose: Owner, bound: &keys::Bound) -> Value {
    match keys::status(home, whose) {
        Ok(None) => json!({"set": false, "usable": false}),
        Ok(Some(held)) => {
            let mut told = held.to_json();
            told["usable"] = json!(held.bound == *bound);
            if held.bound != *bound {
                told["why"] = json!(format!(
                    "it was set for {}, and the {} now names {}: set the key again",
                    held.bound.words(),
                    whose.word(),
                    bound.words()
                ));
            }
            told
        }
        Err(why) => json!({"set": true, "usable": false, "why": why}),
    }
}

impl Engine {
    /// The place and header the account's key is for, or why `id` names no key account.
    fn key_place(&self, id: &str) -> R<keys::Bound> {
        let s = Settings::load().map_err(unusable)?;
        self.written(&s, id)?;
        let (account, _) = self.account_in(&s, id)?;
        account.server.as_ref().and_then(keys::Bound::of).ok_or_else(|| {
            no(
                400,
                format!(
                    "the account {id} is not a key account: it has no api, and no base_url with key_header, so \
                     there is no place a key would be sent to"
                ),
            )
        })
    }

    /// Keep a key account's key: `{"key": "..."}`. The answer says what is told of it, never the key. The record
    /// gets an entry that a key was set; a key the record could not take is not kept.
    pub fn set_account_key(self: &Arc<Self>, id: &str, body: &Value) -> R<Value> {
        let _one = lock(&SAVING_SETTINGS);
        let bound = self.key_place(id)?;
        let key = body["key"]
            .as_str()
            .map(str::trim)
            .ok_or_else(|| no(400, "give the key as {\"key\": \"...\"}"))?;
        keys::acceptable(key).map_err(|why| no(400, why))?;
        let held = keys_cli::set_recorded(
            &self.home,
            Owner::Account(id),
            key,
            &bound,
            "page",
            |detail| self.rec("person", "account.key.set", keys_cli::SUBJECT, detail),
        )
        .map_err(|why| no(500, why))?;
        let mut told = held.to_json();
        told["usable"] = json!(true);
        Ok(json!({
            "ok": true, "key": told,
            "said": format!(
                "Key kept for the account {id}, outside every sandbox. It is sent only to {}, from the next \
                 connection on.",
                bound.words()
            ),
        }))
    }

    /// Take a key account's key away. Running tasks of the account get no key from their next connection on.
    pub fn remove_account_key(self: &Arc<Self>, id: &str) -> R<Value> {
        let _one = lock(&SAVING_SETTINGS);
        // A key left from when the account was a key account can be taken away too.
        let bound = match self.key_place(id) {
            Ok(bound) => Some(bound),
            Err(why) => match keys::status(&self.home, Owner::Account(id)) {
                Ok(None) => return Err(why),
                Ok(Some(held)) => Some(held.bound),
                Err(_) => None,
            },
        };
        let removed = keys_cli::remove_recorded(
            &self.home,
            Owner::Account(id),
            |last4| match &bound {
                Some(bound) => keys_cli::detail(Owner::Account(id), bound, last4, "page"),
                None => json!({"account": id, "via": "page"}),
            },
            // The key is gone by then: what is left to do is to say so.
            |detail| {
                self.happened("person", "account.key.remove", keys_cli::SUBJECT, detail);
                Ok(())
            },
        )
        .map_err(|why| no(500, why))?;
        if !removed {
            return Ok(
                json!({"ok": true, "same": true, "key": {"set": false, "usable": false},
                "said": format!("The account {id} had no key.")}),
            );
        }
        Ok(json!({
            "ok": true, "key": {"set": false, "usable": false},
            "said": format!(
                "Key of the account {id} removed from this machine. To end the key itself, revoke it where it \
                 was made."
            ),
        }))
    }
}

impl Engine {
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
