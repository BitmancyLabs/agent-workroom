//! What a person does with their own sign-ins: see where they are signed in, end one or all others, change the password.
//!
//! Each is asked with [`Asks`], and looks once more, when its turn has come, at whether who asks is still signed in: of two
//! browsers that end each other at the same moment, the one that is out by then ends nothing.

use super::backup_code::{self, Kept};
use super::*;

pub(super) type Refused = (u16, String);

/// Who asks: the person, and the token their browser came with. None for this user's own browser on this machine, which
/// needs no sign-in and has none.
#[derive(Clone, Copy)]
pub struct Asks<'a> {
    pub person: &'a str,
    pub token: Option<&'a str>,
}

/// A sign-in as its person is shown it.
#[derive(Debug)]
pub struct Shown {
    /// What it is ended by ([`SignIns::end_one`]). It signs nobody in, and is not what the sessions file keeps.
    pub id: String,
    /// What it was made on. None for one from before this was kept.
    pub device: Option<Device>,
    pub made: i64,
    pub used: i64,
    /// Is it the one who asks came with?
    pub this: bool,
}

/// A change of the password, as it was asked for.
pub struct Change<'a> {
    /// The password of now, or the backup code in its place ([`SignIns::change_with_code`]), as it was typed.
    pub now: &'a str,
    pub new: &'a str,
    /// The address it comes from, under which a wrong one is counted.
    pub from: &'a str,
    /// What the new sign-in of this browser is made on.
    pub device: Device,
}

/// What came of a changed password.
#[derive(Debug)]
pub struct Changed {
    /// The token of the new sign-in of the browser that asked. None for one that needs none.
    pub token: Option<String>,
    /// The new backup code, to be shown once. None when there was none before.
    pub code: Option<String>,
}

/// What a change of the password, or of the backup code, has written down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// It is about to be changed. Refused: it is not.
    Changed,
    /// It was written down as changed and then could not be saved, so the old one stays.
    NotSaved,
}

const MEANWHILE: &str =
    "the page password was changed meanwhile, by another browser or on the computer that runs \
     Workroom: nothing of yours was saved";
const STILL_IN_THE_FILE: &str = "signed out, but that could not be saved to the disk: if Workroom starts again before it \
     can be, that sign-in may be back. Look here again once the disk takes files, or change the password";

/// The name a sign-in has in the list, made of its key one way: the key does not follow from it, and the token even less.
fn shown_as(key: &[u8; 32]) -> String {
    let print = password::fingerprint(&format!("a sign-in in the list: {}", hex(key))); // leak-gate: allow password module call, no secret
    hex(&print[..16])
}

impl SignIns {
    /// The account whose sign-ins these are, once it is sure that they are of who asks, and that they are still signed in.
    pub(super) fn account_of(&self, who: &Asks, at: i64) -> Result<Account, Refused> {
        let account = self.account().map_err(|why| (403, why))?;
        let account = account.ok_or((409, "no page password is set".to_string()))?;
        if account.person != who.person {
            return Err((403, "the page password here is somebody else's".into()));
        }
        if who.token.is_some_and(|t| !self.holds(t, &account, at)) {
            return Err((401, "sign in first".into()));
        }
        Ok(account)
    }

    /// Where who asks is signed in now: the one they came with first, then the one used last.
    pub fn shown(&self, who: Asks, at: i64) -> Result<Vec<Shown>, Refused> {
        let account = self.account_of(&who, at)?;
        let mut all: Vec<Shown> = self
            .held(&account, at)
            .into_iter()
            .map(|(key, s)| Shown {
                id: shown_as(&key),
                device: s.device,
                made: s.made,
                used: s.used,
                this: who.token.is_some_and(|t| session_key(t) == key),
            })
            .collect();
        all.sort_by(|a, b| {
            let of = |s: &Shown| (!s.this, -s.used, -s.made);
            of(a).cmp(&of(b)).then_with(|| a.id.cmp(&b.id))
        });
        Ok(all)
    }

    /// The sign-ins of this account that hold at `at`.
    fn held(&self, account: &Account, at: i64) -> Vec<([u8; 32], Session)> {
        let under = password::fingerprint(&account.hash); // leak-gate: allow password module call, no secret
        lock(&self.sessions)
            .iter()
            .filter(|(_, s)| s.holds(&under, account, at))
            .map(|(key, s)| (*key, s.clone()))
            .collect()
    }

    /// End the sign-in with this name, one of who asks. `record` writes it down, with what it was made on, or refuses it:
    /// then it goes on. Not the one they came with, which is signed out ([`SignIns::sign_out`]).
    pub fn end_one(
        &self,
        who: Asks,
        id: &str,
        at: i64,
        record: impl FnOnce(Option<Device>) -> Result<(), Refused>,
    ) -> Result<(), Refused> {
        let _one = lock(&self.changing);
        let account = self.account_of(&who, at)?;
        let held = self.held(&account, at);
        let found = held.iter().find(|(key, _)| shown_as(key) == id);
        let (key, s) = found.ok_or((404, "that sign-in has ended already".to_string()))?;
        if who.token.is_some_and(|t| session_key(t) == *key) {
            return Err((409, "that is this browser: sign out here instead".into()));
        }
        record(s.device)?;
        self.leave(|other, _| other != key)
    }

    /// End every sign-in of who asks but the one they came with. `record` writes it down, with how many they are, or
    /// refuses it: then all go on.
    pub fn end_others(
        &self,
        who: Asks,
        at: i64,
        record: impl FnOnce(usize) -> Result<(), Refused>,
    ) -> Result<(), Refused> {
        let _one = lock(&self.changing);
        let account = self.account_of(&who, at)?;
        let own = who.token.map(session_key);
        let held = self.held(&account, at);
        let others = held.iter().filter(|(key, _)| Some(*key) != own).count();
        if others == 0 {
            return Err((404, "you are signed in nowhere else".into()));
        }
        record(others)?;
        // Also one that began since they were counted.
        self.leave(|key, s| Some(*key) == own || !s.is_of(&account.person))
    }

    /// Only the sign-ins that `stays` says go on. An error when they ended, and the file could not be told.
    fn leave(&self, stays: impl Fn(&[u8; 32], &Session) -> bool) -> Result<(), Refused> {
        let mut sessions = lock(&self.sessions);
        sessions.retain(|key, s| stays(key, s));
        match self.keep(&mut sessions) {
            true => Ok(()),
            false => Err((500, STILL_IN_THE_FILE.into())),
        }
    }

    /// Change the password. The one of now is checked as at a sign-in ([`SignIns::check`]): the same limits and the same
    /// count, one at a time. The rest is as [`SignIns::replace`] says; a browser that came with a sign-in gets a new one in
    /// its place.
    pub fn change(
        &self,
        who: Asks,
        asked: Change,
        at: i64,
        record: impl Fn(Step) -> Result<(), Refused>,
    ) -> Result<Changed, Refused> {
        let fits = password::acceptable(asked.new); // leak-gate: allow password module call, no secret
        fits.map_err(|why| (400, why))?;
        let account = self.account_of(&who, at)?;
        self.check(asked.now, &account, asked.from, at)?;
        let signs_in = who.token.map(|_| asked.device);
        // Signed out while the password was checked: by another browser, say.
        let still = |_: Option<&Kept>| self.account_of(&who, at).map(|_| ());
        self.replace(&account, asked.new, signs_in, at, still, record)
    }

    /// Put a new password in the place of this account's, for who has shown that they may: with the one of now, or with the
    /// backup code. `still` looks once more, its turn come, at whether they may, given the backup code there is then. `record`
    /// writes the step down or refuses it. Then every sign-in ends, a new one begins for the browser that asked when it
    /// `signs_in`, and a new backup code takes the place of one that held.
    ///
    /// All that can fail comes before the new password is in place, so an error means that nothing changed.
    pub(super) fn replace(
        &self,
        account: &Account,
        new: &str,
        signs_in: Option<Device>,
        at: i64,
        still: impl FnOnce(Option<&Kept>) -> Result<(), Refused>,
        record: impl Fn(Step) -> Result<(), Refused>,
    ) -> Result<Changed, Refused> {
        let settings = self.settings_file.as_deref();
        let place = password::file_for(settings); // leak-gate: allow password module call, no secret
        let place = place.ok_or((500, "no place for the password".to_string()))?;
        let hashed = {
            // It takes as much memory as a check does.
            let _one = lock(&self.checking);
            password::hash(new) // leak-gate: allow password module call, no secret
        };
        let next = Account {
            person: account.person.clone(),
            hash: hashed.map_err(|why| (500, why))?,
        };
        let token = signs_in.map(|_| new_token()).transpose()?;
        let code = backup_code::new_code()?;

        self.in_turn(account, || {
            let old = backup_code::holding(settings, account);
            still(old.as_ref())?;
            let new = old.as_ref().map(|_| Kept::of(&code, &next, at));
            let both: Vec<&Kept> = old.iter().chain(&new).collect();
            record(Step::Changed)?;
            let saved = match both[..] {
                [] => Ok(()),
                // The new one holds only once the new password is in place, and the old one until then.
                _ => backup_code::save(settings, &both),
            };
            if let Err(why) = saved.and_then(|()| password::save(&place, &next.hash)) {
                // The old ones stay whatever comes of this.
                if let Some(old) = &old {
                    let _ = backup_code::save(settings, &[old]);
                }
                let _ = record(Step::NotSaved);
                let kept = "the page password is as it was, and nobody was signed out";
                return Err((500, format!("{kept}: {why}")));
            }
            if let Some(new) = &new {
                let _ = backup_code::save(settings, &[new]);
            }
            let mut sessions = lock(&self.sessions);
            // None of them holds any more: each was made under the password before.
            sessions.clear();
            if let (Some(token), Some(device)) = (&token, signs_in) {
                let session = Session::new(Right::to(&next), device, at);
                sessions.insert(session_key(token), session);
            }
            self.keep(&mut sessions);
            Ok(new.is_some())
        })
        .map(|has_code| Changed {
            token,
            code: has_code.then_some(code),
        })
    }

    /// Do what changes the password or the backup code, after a check that was passed for this account: one at a time, also
    /// beside the terminal, and only while the account is still as it was checked.
    pub(super) fn in_turn<T>(
        &self,
        account: &Account,
        then: impl FnOnce() -> Result<T, Refused>,
    ) -> Result<T, Refused> {
        #[cfg(test)]
        self.checked
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);

        let _one = lock(&self.changing);
        let _alone = password::alone(self.settings_file.as_deref()); // leak-gate: allow password module call, no secret
        let now = self.account().map_err(|why| (403, why))?;
        if !now.is_some_and(|a| a.hash == account.hash && a.person == account.person) {
            return Err((409, MEANWHILE.into()));
        }
        then()
    }

    /// Whoever ends a sign-in or changes the password waits for as long as the test keeps this.
    #[cfg(test)]
    pub(crate) fn hold_changes(&self) -> MutexGuard<'_, ()> {
        lock(&self.changing)
    }

    /// Wait until so many changes, since the start, have checked their password and stand before their turn.
    #[cfg(test)]
    pub(crate) fn until_checked(&self, many: usize) {
        while self.checked.load(std::sync::atomic::Ordering::SeqCst) < many {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}
