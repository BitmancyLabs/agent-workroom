//! Area: Accounts and agents.
//!
//! Some agent programs sign in for a fixed time and say until when (`agents_page.rs` reads it). The bell tells of that
//! end twice, 3 days and a day before it, for each account that tasks can run as (docs/notices.md). What was told is kept
//! in the notices alone: a key holds the account, which of the two it is and the end as the program gave it. A program
//! that does not answer, or whose sign-in is not known, writes nothing and settles nothing.

use std::{collections::BTreeSet, thread::JoinHandle};

use super::placing::{account_told_of, OF_ACCOUNT};
use super::{accounts::Row, agents_page::SignIn, notices::Notice, *};
use crate::paths::user_home;

const HOUR: i64 = 3600;
const DAY: i64 = 24 * HOUR;
/// From how long before the end the program is asked every hour, and not once a day.
const NEAR: i64 = 4 * DAY;

/// What of it is kept in memory only.
#[derive(Default)]
pub(super) struct Looks {
    /// When each account's program was asked last, and the end that is known from it.
    asked: BTreeMap<String, (i64, Option<i64>)>,
    /// The look that began last.
    thread: Option<JoinHandle<()>>,
}

impl Looks {
    /// The accounts to ask now, which then count as asked; None when there is nothing to look at. One that left
    /// `can_run` is a reason to look too, with no program to ask.
    fn due(&mut self, can_run: &BTreeSet<String>, now: i64) -> Option<Vec<String>> {
        let left = self.asked.keys().any(|id| !can_run.contains(id));
        self.asked.retain(|id, _| can_run.contains(id));
        let mut due = Vec::new();
        for id in can_run {
            let last = self.asked.get(id);
            let end = last.and_then(|(_, end)| *end);
            let near = end.is_some_and(|end| end - now <= NEAR);
            let every = if near { HOUR } else { DAY };
            if last.is_none_or(|(at, _)| !(0..every).contains(&(now - at))) {
                self.asked.insert(id.clone(), (now, end));
                due.push(id.clone());
            }
        }
        (left || !due.is_empty()).then_some(due)
    }
}

/// The accounts the settings let tasks run as.
fn offered(agents: &crate::settings::Agents) -> BTreeSet<String> {
    let chosen = agents.choices.keys().map(|(_, id)| id);
    let of_projects = agents.projects.values().map(|a| &a.id);
    let all = chosen.chain(of_projects).chain([&agents.every.id]);
    all.cloned().collect()
}

fn seconds(end: &str) -> Option<i64> {
    Some(end.parse::<jiff::Timestamp>().ok()?.as_second())
}

/// The notice for a sign-in that ends at `end`, as the program gave it, where it is time for one.
fn notice_of(id: &str, label: &str, end: &str, now: i64) -> Option<Notice<'static>> {
    let at = seconds(end)?;
    let (which, lead) = match at - now {
        ..=0 => return None,
        left if left <= DAY => ("day", "Last reminder: the"),
        left if left <= 3 * DAY => ("days", "The"),
        _ => return None,
    };
    Some(Notice {
        key: format!("{OF_ACCOUNT}{id}/{which}/{end}"),
        kind: "sign_in",
        task_id: 0,
        room_id: 0,
        title: format!("{lead} sign-in of {label} ends on {}", rest::when(at)),
        body: "Its tasks stop then until you sign in again: on Accounts, “Sign in again” in the account's menu."
            .into(),
    })
}

/// What an account's program says of its sign-in, or said less than half a minute ago.
fn ask(row: &Row) -> Value {
    let (program, file) = (row.program.as_deref(), row.login_file.as_deref());
    agents_page::probe(row.kind, program, &row.env, file, row.sign_in, false).1
}

impl Engine {
    /// Look at the sign-ins whose time it is, on a thread of its own: a program can take many seconds to answer.
    pub(super) fn sign_ins_tick(self: &Arc<Self>, now: i64) {
        self.look_at_sign_ins(now, ask);
    }

    /// Whether a look began. None does beside one that still goes.
    fn look_at_sign_ins(
        self: &Arc<Self>,
        now: i64,
        ask: impl Fn(&Row) -> Value + Send + 'static,
    ) -> bool {
        let can_run = offered(&self.agents());
        let mut looks = lock(&self.sign_in_looks);
        if looks.thread.as_ref().is_some_and(|t| !t.is_finished()) {
            return false;
        }
        let Some(due) = looks.due(&can_run, now) else {
            return false;
        };
        let me = self.clone();
        looks.thread = std::thread::Builder::new()
            .name("sign-ins-look".into())
            .spawn(move || me.ask_sign_ins(&due, ask))
            .ok();
        looks.thread.is_some()
    }

    fn ask_sign_ins(&self, due: &[String], ask: impl Fn(&Row) -> Value) {
        let rows = self.sign_in_rows().into_iter();
        for row in rows.filter(|r| due.contains(&r.id)) {
            let status = ask(&row);
            // It may have been switched off while its program was asked.
            if offered(&self.agents()).contains(&row.id) {
                self.sign_in_end_told(&row.id, &row.label, &status, crate::clock::clock());
            }
        }
        let rows = self.sign_in_rows();
        self.settle_sign_ins(|account, _| !rows.iter().any(|r| r.id == account));
    }

    /// The accounts that tasks can run as, but for a login the settings give agents no sign-in of. One whose program goes
    /// missing stays, unless the settings are read meanwhile and leave it out: then its notices are settled for good.
    fn sign_in_rows(&self) -> Vec<Row> {
        let agents = self.agents();
        let can_run = offered(&agents);
        let home = agents.every.user_home.clone().or_else(user_home);
        let mut rows = self.account_rows(&agents, home.as_deref());
        rows.retain(|r| can_run.contains(&r.id) && r.sign_in != SignIn::NoneGiven);
        rows
    }

    /// An account's program said this of its sign-in just now.
    fn sign_in_end_told(&self, id: &str, label: &str, status: &Value, now: i64) {
        let signed_in = status["known"] == true && status["signed_in"] == true;
        let given = status["until"].as_str().filter(|_| signed_in);
        let end = given.and_then(seconds);
        if let Some(n) = given.and_then(|end| notice_of(id, label, end, now)) {
            self.tell_of_notice(self.put_notice(&n, &n.body), n.kind);
        }
        self.settle_sign_ins(|account, old| account == id && end.is_some_and(|end| end > old));
        // With no good answer, what is known stays, or is what a notice from before a restart says.
        let unread = self.unread_sign_ins();
        let named = unread.iter().filter(|n| n.1 == id).map(|n| n.2).max();
        if let Some(asked) = lock(&self.sign_in_looks).asked.get_mut(id) {
            asked.1 = if signed_in { end } else { asked.1.or(named) };
        }
    }

    /// The unread notices of sign-ins: the key, the account and the end each names.
    fn unread_sign_ins(&self) -> Vec<(String, String, i64)> {
        let sql = "SELECT key FROM notices WHERE read_ts = 0 AND key LIKE ?1 || '%'";
        let rows = self.db(|c| db::rows(c, sql, params![OF_ACCOUNT]));
        let parts = |row: &Value| {
            let (key, account) = (row["key"].as_str()?, account_told_of(row)?);
            let end = key.rsplit('/').next().and_then(seconds)?;
            Some((key.to_string(), account.to_string(), end))
        };
        rows.unwrap_or_default().iter().filter_map(parts).collect()
    }

    /// Mark the unread notices as read whose account and end are `over`.
    fn settle_sign_ins(&self, over: impl Fn(&str, i64) -> bool) {
        let mut keys = self.unread_sign_ins();
        keys.retain(|(_, account, end)| over(account, *end));
        if keys.is_empty() {
            return;
        }
        let sql = "UPDATE notices SET read_ts = ?1 WHERE key = ?2";
        self.save("which notices of sign-ins are read", |c| {
            let mut keys = keys.iter();
            keys.try_for_each(|(key, ..)| db::exec(c, sql, params![now(), key]).map(drop))
        });
        self.emit(0, 0, "notice", json!({"marked": "settled"}));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{clock::clock, engine::tests::engine_in};
    use std::sync::mpsc::channel;
    use testdir::TestDir;

    const T: i64 = 1_800_000_000;
    /// A second account, `b`: on a model server, which needs no home folder. What its program says, a test says.
    const B: &str = "kinds = \"claude,b\"\n[accounts.b]\nkind = \"claude\"\nbase_url = \"http://127.0.0.1:8010\"\nmodel = \"qwen\"\n";
    const NOT_GIVEN: &str = "login_file = \"none\"";

    fn open(name: &str, more: &str) -> (TestDir, Arc<Engine>) {
        let dir = TestDir::new("wr", name);
        let e = engine_in(&dir, more);
        (dir, e)
    }

    fn until(end: i64) -> Value {
        let end = jiff::Timestamp::from_second(end).unwrap().to_string();
        json!({"known": true, "signed_in": true, "until": end})
    }

    /// Each notice of a sign-in, oldest first: its account, which of the two it is, and `new` or `read`.
    fn bell(e: &Engine) -> Vec<String> {
        let sql = "SELECT key, read_ts FROM notices WHERE kind = 'sign_in' ORDER BY id";
        let rows = e.db(|c| db::rows(c, sql, [])).unwrap();
        let row = |n: &Value| {
            let key: Vec<&str> = n["key"].as_str().unwrap().split('/').collect();
            let read = if n["read_ts"] == 0 { "new" } else { "read" };
            format!("{} {} {read}", key[1], key[2])
        };
        rows.iter().map(row).collect()
    }

    /// A look at `now` with this answer for every account, to its end: the accounts that were asked.
    fn look(e: &Arc<Engine>, now: i64, answer: Value) -> Vec<String> {
        let (tell, asked) = channel();
        e.look_at_sign_ins(now, move |row| {
            tell.send(row.id.clone()).unwrap();
            answer.clone()
        });
        ended(e);
        asked.iter().collect()
    }

    fn ended(e: &Engine) {
        let thread = lock(&e.sign_in_looks).thread.take();
        thread.into_iter().for_each(|t| t.join().unwrap());
    }

    #[test]
    fn three_days_before_the_end_an_entry_names_the_account_the_time_and_what_to_do() {
        let (_dir, e) = open("sign-in-days", B);
        e.sign_in_end_told("b", "Second plan", &until(T + 3 * DAY + 1), T);
        assert_eq!(bell(&e), [""; 0]);
        e.sign_in_end_told("b", "Second plan", &until(T + 3 * DAY), T);
        let n = &e.notices_view(Some("default")).unwrap()["notices"][0];
        let title = "The sign-in of Second plan ends on ".to_string();
        assert_eq!(n["title"], title + &rest::when(T + 3 * DAY));
        assert_eq!(n["body"], "Its tasks stop then until you sign in again: on Accounts, “Sign in again” in the account's menu.");
        assert_eq!(n["open"], "accounts");
    }

    #[test]
    fn a_day_before_the_end_comes_the_last_entry_and_alone_where_the_first_look_is_that_late() {
        let (_dir, e) = open("sign-in-day", B);
        for left in [3 * DAY, 2 * DAY, DAY + 1, DAY, HOUR, 1] {
            e.sign_in_end_told("claude", "Claude Code", &until(T), T - left);
        }
        e.sign_in_end_told("b", "Second plan", &until(T), T - HOUR);
        assert_eq!(bell(&e), ["claude days new", "claude day new", "b day new"]);
        let n = &e.notices_view(None).unwrap()["notices"][0];
        let title = "Last reminder: the sign-in of Second plan ends on ".to_string();
        assert_eq!(n["title"], title + &rest::when(T));
    }

    #[test]
    fn a_later_end_settles_the_entries_of_the_old_one_and_gets_its_own() {
        let (_dir, e) = open("sign-in-renewed", B);
        for id in ["claude", "b"] {
            e.sign_in_end_told(id, id, &until(T + 2 * DAY), T);
        }
        let renewed = until(T + 30 * DAY);
        e.sign_in_end_told("b", "b", &renewed, T + HOUR);
        assert_eq!(bell(&e), ["claude days new", "b days read"]);
        e.sign_in_end_told("b", "b", &renewed, T + 28 * DAY);
        assert_eq!(bell(&e), ["claude days new", "b days read", "b days new"]);
    }

    #[test]
    fn an_account_that_no_task_can_run_as_any_more_has_its_entries_settled() {
        let now = clock();
        let (dir, e) = open("sign-in-gone", B);
        look(&e, now, until(now + 2 * DAY));
        assert_eq!(bell(&e), ["claude days new", "b days new"]);
        // Switched off while Workroom runs: the next tick settles it, with no program asked.
        lock(&e.agents).1 = open("sign-in-off", "").1.agents();
        assert_eq!(look(&e, now + 5, Value::Null), [""; 0]);
        assert_eq!(bell(&e), ["claude days new", "b days read"]);
        // Given no sign-in any more while Workroom was stopped.
        drop(e);
        let e = engine_in(&dir, NOT_GIVEN);
        look(&e, now, until(now + 2 * DAY));
        assert_eq!(bell(&e), ["claude days read", "b days read"]);
    }

    #[test]
    fn nothing_is_written_when_the_answer_of_this_look_ends_further_away() {
        let now = clock();
        let (_dir, e) = open("sign-in-far", "");
        // The answer of an earlier look said two hours from now; this one says a month.
        let earlier = (now - DAY, Some(now + 2 * HOUR));
        lock(&e.sign_in_looks)
            .asked
            .insert("claude".into(), earlier);
        assert_eq!(look(&e, now, until(now + 30 * DAY)), ["claude"]);
        assert_eq!(bell(&e), [""; 0]);
        e.sign_in_end_told("claude", "Claude Code", &until(T + 2 * DAY), T);
        assert_eq!(bell(&e), ["claude days new"], "nor a day's from two days");
    }

    #[test]
    fn an_account_with_no_known_end_gets_no_entry() {
        let (_dir, e) = open("sign-in-none", B);
        let rows = e.sign_in_rows();
        let near = until(T + HOUR)["until"].clone();
        for status in [
            json!({"known": false, "why": "it could not be asked", "until": near}),
            json!({"known": true, "signed_in": false, "until": near}),
            json!({"known": true, "signed_in": true, "method": "api_key", "until": null}),
            json!({"known": true, "signed_in": true, "until": "soon"}),
            ask(rows.iter().find(|r| r.id == "b").unwrap()),
        ] {
            e.sign_in_end_told("claude", "Claude Code", &status, T);
            assert_eq!(bell(&e), [""; 0], "{status}");
        }
    }

    #[test]
    fn an_account_that_no_task_can_run_as_gets_no_entry() {
        let now = clock();
        let near = until(now + HOUR);
        // Not switched on.
        let (_dir, e) = open("sign-in-not-on", &B.replace("claude,b", "claude"));
        assert_eq!(look(&e, now, near.clone()), ["claude"]);
        // Its program is not there.
        let mut row = e.sign_in_rows().remove(0);
        row.program = None;
        e.sign_in_end_told("gone", "gone", &ask(&row), now);
        assert_eq!(bell(&e), ["claude day new"]);
        // Switched off while its program was asked.
        let (_dir, on) = open("sign-in-meanwhile", B);
        let (me, off, said) = (on.clone(), e.agents(), near.clone());
        on.look_at_sign_ins(now, move |_| {
            lock(&me.agents).1 = off.clone();
            said.clone()
        });
        ended(&on);
        assert_eq!(bell(&on), ["claude day new"]);
        // The settings give agents no sign-in of it.
        let (_dir, e) = open("sign-in-not-given", NOT_GIVEN);
        assert_eq!(look(&e, now, near), [""; 0]);
    }

    #[test]
    fn an_entry_is_written_once_over_looks_and_a_restart() {
        let now = clock();
        let end = until(now + 2 * DAY);
        let (dir, e) = open("sign-in-once", "");
        assert_eq!(look(&e, now, end.clone()), ["claude"]);
        assert_eq!(look(&e, now + HOUR, end.clone()), ["claude"]);
        drop(e);
        let e = engine_in(&dir, "");
        assert_eq!(look(&e, now, end), ["claude"], "asked again after a start");
        assert_eq!(bell(&e), ["claude days new"]);
    }

    #[test]
    fn a_sign_in_that_has_ended_gets_no_entry() {
        let (_dir, e) = open("sign-in-ended", "");
        e.sign_in_end_told("claude", "Claude Code", &until(T - 1), T);
        e.sign_in_end_told("claude", "Claude Code", &until(T), T);
        assert_eq!(bell(&e), [""; 0]);
        e.sign_in_end_told("claude", "Claude Code", &until(T + 1), T);
        assert_eq!(bell(&e), ["claude day new"]);
    }

    #[test]
    fn a_program_is_asked_once_a_day_and_once_an_hour_near_the_end() {
        // How often it is asked in a day of ticks, from `T`, when it says this end.
        let in_a_day = |end: Option<i64>| {
            let (can_run, mut looks) = (BTreeSet::from(["b".to_string()]), Looks::default());
            let asked = |at: &i64| {
                let due = looks.due(&can_run, *at).is_some();
                looks.asked.get_mut("b").unwrap().1 = end;
                due
            };
            (T..T + DAY).step_by(5).filter(asked).count()
        };
        let (far, near) = (T + 5 * DAY, T + 4 * DAY);
        let ends = [None, Some(far), Some(near), Some(T - HOUR)];
        assert_eq!(ends.map(in_a_day), [1, 1, 24, 24]);
    }

    #[test]
    fn the_clock_does_not_wait_for_a_program_and_no_second_look_starts_beside_one() {
        let now = clock();
        let (_dir, e) = open("sign-in-slow", "");
        let (at_it, asked) = channel();
        let (answer, answered) = channel();
        let slow = move |_: &Row| {
            at_it.send(()).unwrap();
            answered.recv().unwrap()
        };
        // It comes back before the program has answered.
        assert!(e.look_at_sign_ins(now, slow));
        asked.recv().unwrap();
        assert!(!e.look_at_sign_ins(now + 2 * DAY, |_| Value::Null));
        answer.send(until(now + HOUR)).unwrap();
        ended(&e);
        assert_eq!(bell(&e), ["claude day new"]);
        assert_eq!(look(&e, now + 2 * DAY, Value::Null), ["claude"]);
    }

    #[test]
    fn an_answer_that_could_not_be_had_settles_nothing() {
        let now = clock();
        let (dir, e) = open("sign-in-silent", "");
        look(&e, now, until(now + 2 * DAY));
        drop(e);
        // After a restart the notice still says how near the end is, so it is asked again an hour later.
        let e = engine_in(&dir, "");
        for later in [0, HOUR, 2 * HOUR] {
            let silent = json!({"known": false, "why": "it could not be asked"});
            assert_eq!(look(&e, now + later, silent), ["claude"]);
            assert_eq!(bell(&e), ["claude days new"]);
        }
    }
}
