//! The keys people give Workroom for an account: kept, taken away, and what is told of one, never the key. The key
//! file is `keys.rs`, and the accounts themselves are in `accounts.rs`.

use super::accounts::Row;
use super::settings_page::SAVING_SETTINGS;
use super::*;
use crate::keys::{self, Owner};
use crate::keys_cli;
use crate::settings::Settings;

/// What is told of a key account's key: never the key. None for an account with no key.
pub(super) fn key_told(home: &Path, row: &Row) -> Option<Value> {
    let bound = row.server.as_ref().and_then(keys::Bound::of)?;
    Some(told(home, Owner::Account(&row.id), &bound))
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
