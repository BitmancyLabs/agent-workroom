//! The keys people give Workroom for an account: kept, taken away, and what is told of one, never the key. Of a tool's
//! key, which `services/key.rs` keeps, what is told, and whose agents it is for. The key file is `keys.rs`, and the
//! accounts themselves are in `accounts.rs`.

use super::accounts::{server_usage, Afresh, Row};
use super::settings_page::SAVING_SETTINGS;
use super::*;
use crate::keys::{self, Owner};
use crate::keys_cli;
use crate::settings::Settings;
use crate::signins;
use crate::web::{Kept, Keyed, Secret, Trouble};
use agent::mcp::McpServer;
use agent::server::ModelServer;

/// What is told of an account's key, or of its server's password: never the key. None for an account with neither.
pub(super) fn key_told(home: &Path, row: &Row) -> Option<Value> {
    let bound = row.server.as_ref().and_then(keys::Bound::of)?;
    Some(told(home, Owner::Login(&row.id), &bound))
}

/// Where the key of a service is, or the person's sign-in there.
struct OfTool {
    home: PathBuf,
    id: String,
    bound: keys::Bound,
    web: fn() -> proxy::Web,
}

impl Kept for OfTool {
    fn given(&self) -> Result<Secret, Trouble> {
        if self.signed_in() {
            return signins::given(&self.home, &self.id, &self.bound, &self.web);
        }
        let key = keys::for_place(&self.home, Owner::Tool(&self.id), &self.bound);
        key.map(|word| Secret {
            word,
            hide: Vec::new(),
        })
        .map_err(|why| {
            Trouble::ours(
                "it wants a key, and there is none Workroom may give it",
                why,
            )
        })
    }

    fn signed_in(&self) -> bool {
        signins::is_there(&self.home, &self.id)
    }

    fn another(&self, refused: &str) -> Option<Result<Secret, Trouble>> {
        let web = &self.web;
        self.signed_in()
            .then(|| signins::another(&self.home, &self.id, &self.bound, refused, web))?
    }

    fn wants_more(&self, rights: &str) {
        signins::wants_more(&self.home, &self.id, rights);
    }
}

/// How the key of a service, or the sign-in there, is read for each request to it. None for one that wants neither.
/// `web` makes the requests that renew a sign-in.
pub(super) fn keyed(home: &Path, tool: &McpServer, web: fn() -> proxy::Web) -> Option<Keyed> {
    Some(Keyed {
        header: tool.key()?.header.clone(),
        kept: Arc::new(OfTool {
            home: home.to_path_buf(),
            id: tool.id.clone(),
            bound: keys::Bound::of_tool(tool)?,
            web,
        }),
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
                    "it was set for {}, and the {} now names {}: set the {} again",
                    held.bound.words(),
                    whose.word(),
                    bound.words(),
                    bound.word()
                ));
            }
            told
        }
        Err(why) => json!({"set": true, "usable": false, "why": why}),
    }
}

impl Engine {
    /// The server the account's key or password is for with its place and header, or why `id` names an account with
    /// neither.
    fn key_place(&self, id: &str) -> R<(ModelServer, keys::Bound)> {
        let s = Settings::load().map_err(unusable)?;
        self.written(&s, id)?;
        let (account, _) = self.account_in(&s, id)?;
        let place = |server: ModelServer| keys::Bound::of(&server).map(|bound| (server, bound));
        account
            .server
            .and_then(place)
            .ok_or_else(|| no(400, keys_cli::takes_none(id)))
    }

    /// Keep a key account's key, or the password of an account's own model server: `{"key": "..."}`. The answer says
    /// what is told of it, never the key. The record gets an entry that a key was set; a key the record could not take is
    /// not kept. With a password the server is asked at once whether it takes it.
    pub fn set_account_key(self: &Arc<Self>, id: &str, body: &Value) -> R<Value> {
        let one = lock(&SAVING_SETTINGS);
        let (server, bound) = self.key_place(id)?;
        let key = body["key"]
            .as_str()
            .map(str::trim)
            .ok_or_else(|| no(400, "give the key as {\"key\": \"...\"}"))?;
        bound.accepts(key).map_err(|why| no(400, why))?;
        let held = keys_cli::set_recorded(
            &self.home,
            Owner::Login(id),
            key,
            &bound,
            "page",
            |detail| self.rec("person", "account.key.set", keys_cli::SUBJECT, detail),
        )
        .map_err(|why| no(500, why))?;
        drop(one);
        let mut told = held.to_json();
        told["usable"] = json!(true);
        if bound.own_server {
            let asked = server_usage(&server, Afresh::Everything);
            return Ok(json!({
                "ok": true, "key": told, "usage": asked,
                "said": format!(
                    "Password kept for the account {id}, outside every sandbox. {}",
                    password_said(&asked, &bound)
                ),
            }));
        }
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
            Ok((_, bound)) => Some(bound),
            Err(why) => match keys::status(&self.home, Owner::Login(id)) {
                Ok(None) => return Err(why),
                Ok(Some(held)) => Some(held.bound),
                Err(_) => None,
            },
        };
        let removed = keys_cli::remove_recorded(
            &self.home,
            Owner::Login(id),
            |last4| match &bound {
                Some(bound) => keys_cli::detail(Owner::Login(id), bound, last4, "page"),
                None => json!({"account": id, "via": "page"}),
            },
            // The key is gone by then: what is left to do is to say so.
            |detail| {
                self.happened("person", "account.key.remove", keys_cli::SUBJECT, detail);
                Ok(())
            },
        )
        .map_err(|why| no(500, why))?;
        let word = bound.as_ref().map_or("key", keys::Bound::word);
        if !removed {
            return Ok(
                json!({"ok": true, "same": true, "key": {"set": false, "usable": false},
                "said": format!("The account {id} had no {word}.")}),
            );
        }
        if word == "password" {
            return Ok(json!({
                "ok": true, "key": {"set": false, "usable": false},
                "said": format!("Password of the account {id} removed from this machine."),
            }));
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

/// What a server said when it was asked with the password just kept (`model_server::server_answers`).
fn password_said(asked: &Value, bound: &keys::Bound) -> String {
    let place = bound.words();
    if asked["password"] == "refused" {
        format!("But the server at {place} did not accept it: check it, and give it again.")
    } else if asked["ok"] == true {
        format!("The server at {place} accepts it.")
    } else if asked["server_answers"] == false {
        format!("The server at {place} doesn't answer now, so it is not known yet whether it accepts it.")
    } else {
        format!("It is sent only to {place}, from the next connection on.")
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
