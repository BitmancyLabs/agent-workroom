//! The backup code: made beforehand by who knows the password, and kept by them, it lets them choose a new password from any
//! browser that reaches the page. There is one at a time: using it brings another.
//!
//! `page-backup-code`, beside the password and with its reach, keeps of it only a one-way hash, made of the code, the stored
//! password hash and the person's id together. So it holds under that one password and for that one person: a password that
//! was changed or cleared in any way, by an older Workroom too, leaves a line that no code fits. Each line is one code: that
//! hash, the fingerprint of the stored password hash, the person's id, when it was made, and the SHA-256 of these words,
//! which tells a damaged line from a whole one. A line that does not read is no code.
//!
//! While a password is changed the file has two lines for a moment, the one of now and the one for the password to come
//! ([`SignIns::replace`]). The password's own file, written in one step, decides which of them holds. So a stop at any moment
//! leaves the old password with the old code or the new one with the new, never a password whose code was lost.

use super::own::{Asks, Change, Changed, Refused, Step};
use super::*;

/// Digits and capitals without 0 and O, 1, I and L, which are read for one another.
const LETTERS: &[u8; 31] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";
/// 25 of 31 letters are 123 random bits. Nobody guesses that, so a quick hash of it is enough to keep.
const LONG: usize = 25;
const GROUP: usize = 5;

const WRONG: &str = "that is not the backup code of this page's password. A code no longer holds once the password was \
     changed";
const USED_MEANWHILE: &str =
    "that backup code was used, replaced or deleted a moment ago: nothing was changed here";

/// Where it is kept for these settings: beside the settings file.
pub fn file_for(settings_file: Option<&Path>) -> Option<PathBuf> {
    settings_file
        .and_then(Path::parent)
        .map(|d| d.join("page-backup-code"))
}

/// When the backup code that holds now was made. None when there is none. For the terminal; the page asks
/// [`SignIns::backup_code_made`].
pub fn made(settings_file: Option<&Path>) -> Option<i64> {
    let hash = password::stored(settings_file).ok()??; // leak-gate: allow password module call, no secret
    let named = account::named(settings_file).ok()?;
    let under = password::fingerprint(&hash); // leak-gate: allow password module call, no secret
    let of_theirs = |k: &Kept| named.as_ref().is_none_or(|id| k.person == *id);
    let mut all = read(settings_file).into_iter();
    all.find(|k| k.under == under && of_theirs(k))
        .map(|k| k.made)
}

/// Leave nothing of a code behind, once the password it was made under is gone. It would not hold anyway.
pub fn forget(settings_file: Option<&Path>) {
    let _ = save(settings_file, &[]);
}

/// A new code, in groups that are easy to write down.
pub(super) fn new_code() -> Result<String, Refused> {
    let mut letters = Vec::with_capacity(LONG);
    while letters.len() < LONG {
        let bytes = random::<32>().map_err(|_| (500, "no random bytes for a code".to_string()))?;
        // 248 is 8 times 31: a byte past it would make the first letters likelier than the others.
        let fair = bytes.iter().filter(|b| **b < 248);
        letters.extend(fair.map(|b| LETTERS[usize::from(*b) % LETTERS.len()] as char));
    }
    letters.truncate(LONG);
    let groups: Vec<String> = letters.chunks(GROUP).map(|g| g.iter().collect()).collect();
    Ok(groups.join("-"))
}

/// A code as it counts, however it was typed: no spaces, no dashes (a phone makes long ones of them), all capitals.
fn plain(typed: &str) -> String {
    let dash = |c: char| matches!(c, '-' | '\u{2010}'..='\u{2015}' | '\u{2212}');
    typed
        .chars()
        .filter(|c| !c.is_whitespace() && !dash(*c))
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// A code as the file keeps it.
pub(super) struct Kept {
    print: [u8; 32],
    under: [u8; 32],
    person: String,
    made: i64,
}

impl Kept {
    pub(super) fn of(code: &str, account: &Account, made: i64) -> Kept {
        Kept {
            print: print_of(code, account),
            under: password::fingerprint(&account.hash), // leak-gate: allow password module call, no secret
            person: account.person.clone(),
            made,
        }
    }

    fn words(&self) -> String {
        let (print, under) = (hex(&self.print), hex(&self.under));
        format!("{print} {under} {} {}", self.person, self.made)
    }

    fn line(&self) -> String {
        let words = self.words();
        format!("{words} {}\n", hex(&password::fingerprint(&words))) // leak-gate: allow password module call, no secret
    }

    fn from_line(line: &str) -> Option<Kept> {
        let [print, under, person, made, _] = line.split(' ').collect::<Vec<_>>()[..] else {
            return None;
        };
        let kept = Kept {
            print: unhex32(print)?,
            under: unhex32(under)?,
            person: person.to_string(),
            made: made.parse().ok()?,
        };
        (kept.line().trim_end() == line).then_some(kept)
    }
}

fn print_of(code: &str, account: &Account) -> [u8; 32] {
    let (code, hash, person) = (plain(code), &account.hash, &account.person);
    password::fingerprint(&format!("a backup code: {code} {hash} {person}")) // leak-gate: allow password module call, no secret
}

fn read(settings_file: Option<&Path>) -> Vec<Kept> {
    let text = file_for(settings_file).and_then(|f| std::fs::read_to_string(f).ok());
    let text = text.unwrap_or_default();
    text.lines().filter_map(Kept::from_line).collect()
}

/// The code of this account that holds now, if there is one.
pub(super) fn holding(settings_file: Option<&Path>, account: &Account) -> Option<Kept> {
    let under = password::fingerprint(&account.hash); // leak-gate: allow password module call, no secret
    let mut all = read(settings_file).into_iter();
    all.find(|k| k.under == under && k.person == account.person)
}

/// Keep these in place of what is there; with none, the file goes.
pub(super) fn save(settings_file: Option<&Path>, all: &[&Kept]) -> Result<(), String> {
    let file = file_for(settings_file).ok_or("no place for the backup code")?;
    let done = match all {
        [] => match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
        _ => {
            let text: String = all.iter().map(|k| k.line()).collect();
            let private = basics::fsutil::WriteOpts::PRIVATE;
            basics::fsutil::write_atomic(&file, text.as_bytes(), private)
        }
    };
    done.map_err(|e| format!("cannot write {}: {e}", file.display()))
}

impl SignIns {
    /// When this account's backup code was made. None when there is none that holds.
    pub fn backup_code_made(&self, account: &Account) -> Option<i64> {
        holding(self.settings_file.as_deref(), account).map(|k| k.made)
    }

    /// Make a backup code, in place of any there is, and return it to be shown once. `given` is the password of now, checked
    /// as at a change of it, also of who needs no sign-in. `record` writes the step down or refuses it: then nothing changes.
    pub fn make_backup_code(
        &self,
        who: Asks,
        given: &str,
        from: &str,
        at: i64,
        record: impl Fn(Step) -> Result<(), Refused>,
    ) -> Result<String, Refused> {
        let code = new_code()?;
        self.keep_code(who, given, from, at, record, |account| {
            // The file names whose the code is, so whose the password is stands written down as well.
            self.name(&account.person);
            Ok(vec![Kept::of(&code, account, at)])
        })?;
        Ok(code)
    }

    /// Delete the backup code. Asked for and written down as [`SignIns::make_backup_code`].
    pub fn delete_backup_code(
        &self,
        who: Asks,
        given: &str,
        from: &str,
        at: i64,
        record: impl Fn(Step) -> Result<(), Refused>,
    ) -> Result<(), Refused> {
        self.keep_code(who, given, from, at, record, |account| {
            match self.backup_code_made(account) {
                Some(_) => Ok(Vec::new()),
                None => Err((404, "there is no backup code to delete".into())),
            }
        })
    }

    /// Put what `next` gives in the place of the code there is, for who knows the password.
    fn keep_code(
        &self,
        who: Asks,
        given: &str,
        from: &str,
        at: i64,
        record: impl Fn(Step) -> Result<(), Refused>,
        next: impl FnOnce(&Account) -> Result<Vec<Kept>, Refused>,
    ) -> Result<(), Refused> {
        let account = self.account_of(&who, at)?;
        self.check(given, &account, from, at)?;
        self.in_turn(&account, || {
            self.account_of(&who, at)?;
            let next = next(&account)?;
            record(Step::Changed)?;
            let next: Vec<&Kept> = next.iter().collect();
            save(self.settings_file.as_deref(), &next).map_err(|why| {
                let _ = record(Step::NotSaved);
                (500, format!("the backup code is as it was: {why}"))
            })
        })
    }

    /// Choose a new password with the backup code, `asked.now` being the code. A wrong one is a wrong guess like a wrong
    /// password: counted before it is checked, under the same address, with the same limits. What is said of it is the same
    /// whether there is a code or not. Then all is as at [`SignIns::change`], and the browser that brought it is signed in.
    pub fn change_with_code(
        &self,
        account: &Account,
        asked: Change,
        at: i64,
        record: impl Fn(Step) -> Result<(), Refused>,
    ) -> Result<Changed, Refused> {
        let fits = password::acceptable(asked.new); // leak-gate: allow password module call, no secret
        fits.map_err(|why| (400, why))?;
        let from = &counted_as(asked.from);
        if !self.take_try(from, at) {
            let why = "too many wrong tries: wait a minute and try again";
            return Err((429, why.into()));
        }
        // Worked out whether there is a code or not. Reading a file that is there still takes a little longer than finding none.
        let print = print_of(asked.now, account);
        let fits = |kept: Option<&Kept>| kept.is_some_and(|k| k.print == print);
        if !fits(holding(self.settings_file.as_deref(), account).as_ref()) {
            return Err((401, WRONG.into()));
        }
        self.forgive(from, at);
        let still = |kept: Option<&Kept>| match fits(kept) {
            true => Ok(()),
            false => Err((409, USED_MEANWHILE.to_string())),
        };
        self.replace(account, asked.new, Some(asked.device), at, still, record)
    }
}
