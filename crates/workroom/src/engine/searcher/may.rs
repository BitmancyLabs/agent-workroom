//! One search through an account of the person's, from the question whether it may be made to its row beside the meter.
//!
//! It is the account the person chose or none: never another in its place. It is never one that is paid for by its use:
//! only an account with a sign-in, never at a limit of its plan or close to one, and never one on extra use, which the
//! program must deny before it is allowed to search ([`Reading`]).
//!
//! Area: Project setup.

use super::claude::{Claude, MODEL};
use super::run::{run, Bounds, Ran};
use super::*;
use crate::budgets::{search_end, search_so_far, search_start, Turn, NOT_STARTED};
use crate::web::{Failed, Service};
use std::time::Instant;

/// The whole of a search, from the moment it is allowed.
const MOST_TIME: Duration = Duration::from_secs(40);
/// How many searches an account makes at once.
const PLACES: usize = 2;
/// How old the numbers of a plan may be, in seconds.
const MOST_AGE: i64 = 300;
/// From how much of a limit on nothing is searched: one search may go past what is left.
const NEARLY_ALL: f64 = 97.0;

const CHOOSE: &str = "The person chooses where searches go in Workroom's settings (web.search)";
const MOVED: &str = "The search was not started: the person changed where searches go meanwhile";
const NOT_WANTED: &str = "The search was not started";

/// What an agent asks for.
pub(in crate::engine) struct Search<'a> {
    pub task_id: i64,
    pub turn_id: i64,
    pub account: &'a str,
    pub words: &'a str,
    pub results: usize,
}

/// How many searches each account makes now.
static SEARCHING: Mutex<BTreeMap<String, usize>> = Mutex::new(BTreeMap::new());

/// One of an account's [`PLACES`], free again when this goes.
struct Place<'a>(&'a str);

impl Drop for Place<'_> {
    fn drop(&mut self) {
        if let Some(n) = lock(&SEARCHING).get_mut(self.0) {
            *n -= 1;
        }
    }
}

/// Why the numbers of an account's plan let no search start. A limit of one other model is no reason; one that does not
/// say what it is for is. What a program or a service wrote, a limit's name too, is for the person alone.
fn refused(usage: &Value, name: &str, now: i64) -> Option<Failed> {
    let told = |why: String, details: &str| {
        let mut failed = Failed::from(why);
        failed.details = details.into();
        Some(failed)
    };
    let given = usage["given"].as_i64();
    let quotas = usage["quotas"].as_array().filter(|all| !all.is_empty());
    let (Some(quotas), true) = (quotas, given.is_some_and(|at| now - at <= MOST_AGE)) else {
        let why = usage["plan_why"].as_str().or(usage["why"].as_str());
        return told(
            format!("How much of {name}'s plan is used could not be found out, so nothing was searched with it. Try again in a few minutes"),
            why.unwrap_or(""),
        );
    };
    let of_another = |q: &Value| {
        let of = q["for"]["model"].as_str();
        of.is_some_and(|of| !kept_for_me::draws(of, MODEL))
    };
    // A limit without a number may be full.
    let used = |q: &Value| q["used_percent"].as_f64();
    let full = |q: &&Value| used(q).is_none_or(|used| used >= NEARLY_ALL);
    let quota = quotas.iter().filter(|q| !of_another(q)).find(full)?;
    // The exception goes here: a plan that says that it has no paid extra use could be searched with up to its limit.
    // No program says so yet before it runs, so this refuses always.
    let all = "full, for all that is known".to_string();
    let used = used(quota).map_or(all, |u| format!("{u}% used"));
    let resets = quota["resets"].as_str().and_then(|t| t.parse().ok());
    let back = resets.map_or(
        "When it starts again is not known".to_string(),
        |t: jiff::Timestamp| format!("It starts again {}", rest::when(t.as_second())),
    );
    told(
        format!("A limit of {name}'s plan is {used}, and nothing is searched with it from {NEARLY_ALL}% on. {back}"),
        quota["name"].as_str().unwrap_or(""),
    )
}

/// The name of an account or agent kind from `agents`, as a person reads it.
pub(crate) fn name_in(agents: &crate::settings::Agents, id: &str) -> String {
    if let Some(a) = agents.account(id) {
        return a.name();
    }
    if agents.every.id == id {
        return agents.name_of(&agents.every);
    }
    AgentKind::ALL
        .iter()
        .find(|k| k.word() == id)
        .map_or_else(|| id.to_string(), |k| k.name().to_string())
}

/// Whether `agent` (`id`) itself may search, with no task, turn or moment in question.
/// Both `may_search` and the places that choose an account call this, so the reasons stay in one place.
fn check_account(
    agents: &crate::settings::Agents,
    agent: &AgentEntry,
    id: &str,
    is_this_page: &dyn Fn(&str, u16) -> bool,
) -> Result<(), String> {
    let name = name_in(agents, id);
    if agent.kind != AgentKind::Claude {
        return Err(format!(
            "{name} can't search: it isn't Claude Code, so it can't be held to searching only"
        ));
    }
    if agent.server.as_ref().is_some_and(|s| s.api().is_some()) {
        return Err(format!(
            "{name} can't search: it uses an API key, so every search would be billed"
        ));
    }
    if agent.server.is_some() {
        return Err(format!(
            "{name} can't search: it uses a model server, not a Claude Code sign-in"
        ));
    }
    let added = agents.account(id);
    // An "always allow" for it would outlive a move of the sign-in it falls back on (`taken_up.rs`).
    if added.is_some_and(|a| a.login_dir.is_none()) {
        return Err(format!(
            "{name} has no login folder of its own, so it has the program's own sign-in. For that one the account to \
             choose is `claude`"
        ));
    }
    if let Some(why) = agent.program_problem() {
        return Err(why);
    }
    if !agent.login_file.as_ref().is_some_and(|f| f.exists()) {
        return Err(format!("{name} is not signed in"));
    }
    // The program says how much is used of the plan it is signed in to by itself, and of no other file's.
    let told_of = match std::env::var_os("CLAUDE_CONFIG_DIR") {
        Some(dir) => Some(Path::new(&dir).join(".credentials.json")),
        None => taken_up::usual_sign_in(agent.user_home.as_deref()),
    };
    if added.is_none() && agent.login_file != told_of {
        return Err(format!(
            "{name} signs in here from another file than the program does by itself (agent.login_file, or \
             CLAUDE_CONFIG_DIR where Workroom runs). How much of that plan is used can't be found out, so \
             nothing is searched with it"
        ));
    }
    let mut places = agent.egress.iter().chain(&agent.commands_egress);
    if places.any(|(host, port)| is_this_page(host, *port)) {
        return Err(format!(
            "The network list of {name} names Workroom's own page"
        ));
    }
    Ok(())
}

const TURNED_OFF: &str = "is turned off in agent.kinds, so it can't be chosen to search";

/// Whether the account `id` in `agents` may be chosen to search, across organizations.
pub(crate) fn check_account_id(
    agents: &crate::settings::Agents,
    id: &str,
    is_this_page: &dyn Fn(&str, u16) -> bool,
) -> Result<(), String> {
    let name = name_in(agents, id);
    let Some(agent) = agents.of_kind(&agents.chats, id) else {
        if agents.account(id).is_some() || id == AgentKind::Claude.word() {
            return Err(format!("{name} {TURNED_OFF}"));
        }
        return Err(format!(
            "No account named {name} exists anymore. Choose another in Workroom's settings (web.search)"
        ));
    };
    check_account(agents, agent, id, is_this_page)
}

/// Check `web.search` / `web.account` in `settings` (after `key` was written) against [`check_account_id`].
pub(crate) fn check_search_setting(
    settings: &crate::settings::Settings,
    key: &str,
    data: &Path,
    is_this_page: &dyn Fn(&str, u16) -> bool,
) -> Result<(), String> {
    if !matches!(
        key,
        crate::settings::WEB_SEARCH | crate::settings::WEB_ACCOUNT
    ) {
        return Ok(());
    }
    let id = if key == crate::settings::WEB_ACCOUNT {
        settings
            .get(crate::settings::WEB_ACCOUNT)
            .map(|(v, _)| v.trim().to_string())
            .filter(|v| !v.is_empty())
    } else {
        None
    }
    .or_else(|| match settings.searches() {
        Some(Service::Account(id)) => Some(id),
        _ => None,
    });
    let Some(id) = id else {
        return Ok(());
    };
    let agents = crate::settings::Agents::of(settings, crate::paths::user_home().as_deref(), data)?;
    check_account_id(&agents, &id, is_this_page)
}

impl Engine {
    /// What passes by itself for an eligible search account (a rest, a recent limit, a kept share, a budget), to show
    /// beside it without greying it out. Reads kept `account_use` rows only; never starts a program.
    pub(in crate::engine) fn search_account_note(&self, id: &str) -> Option<String> {
        let name = self.account_name(id);
        if let Some((until, _)) = self.resting(id) {
            return Some(format!(
                "{name} has reached its usage limit. It rests until {}",
                rest::when(until)
            ));
        }
        let now = crate::clock::clock();
        let rows = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT name, model, used, resets, seen FROM account_use WHERE account = ?1 AND seen >= ?2",
                    params![id, now - MOST_AGE],
                )
            })
            .ok()
            .unwrap_or_default();
        if let Some(seen) = rows.first().and_then(|r| r["seen"].as_i64()) {
            let quotas: Vec<Value> = rows
                .iter()
                .map(|r| {
                    let mut q = json!({"name": r["name"], "used_percent": r["used"]});
                    if let Some(m) = r["model"].as_str().filter(|m| !m.is_empty()) {
                        q["for"] = json!({"model": m});
                    }
                    if let Some(t) = r["resets"]
                        .as_i64()
                        .filter(|&t| t > 0)
                        .and_then(|t| jiff::Timestamp::from_second(t).ok())
                    {
                        q["resets"] = json!(t.to_string());
                    }
                    q
                })
                .collect();
            if let Some(failed) = refused(&json!({"given": seen, "quotas": quotas}), &name, now) {
                return Some(failed.why);
            }
        }
        self.kept_back(id, MODEL)
            .map(|k| k.no_search(&name))
            .or_else(|| self.account_budget_over(id))
    }

    /// The account as it would search now, and what the search counts as; or why it may not, in words.
    pub(in crate::engine) fn may_search(
        &self,
        of: &Search,
    ) -> Result<(AgentEntry, Turn, i64), Failed> {
        let (id, name) = (of.account, self.account_name(of.account));
        let cannot = |why: String| Failed::from(format!("{}. {CHOOSE}", why.trim_end_matches('.')));
        let agents = self.agents();
        if agents.account(id).is_none() && id != AgentKind::Claude.word() {
            return Err(cannot(format!("No account named {name} exists anymore")));
        }
        let task = self.task(of.task_id).map_err(|e| cannot(e.text))?;
        let project = self.project(task.project_id).map_err(|e| cannot(e.text))?;
        if self.agent_of_kind(project.folder(), id).is_none() {
            let org = agents.org_of(project.folder());
            return Err(cannot(if !agents.may_use(id, org) {
                format!("{name} is not allowed for this organization, so it can't search here")
            } else if agents.of_kind(&agents.chats, id).is_some() {
                format!(
                    "{name} is not among the agents of this project, so it can't search here. \
                     Choose another account, or add `{id}` to agent.kinds in a terminal \
                     (workroom config set agent.kinds, keeping what is already listed)"
                )
            } else {
                format!("{name} {TURNED_OFF}")
            }));
        }
        let agent = self
            .agent_of_task_as(of.task_id, Some(id))
            .map_err(|e| cannot(e.text))?;
        check_account(&agents, &agent, id, &|h, p| self.is_this_page(h, p)).map_err(cannot)?;
        if let Some((until, _)) = self.resting(id) {
            let when = rest::when(until);
            let why = format!("{name} has reached its usage limit. It rests until {when}");
            return Err(why.into());
        }
        let now = crate::clock::clock();
        let mut usage = self.ask_plan(id, Afresh::Due).unwrap_or_default();
        if usage["given"].as_i64().is_none_or(|at| now - at > MOST_AGE) {
            usage = self.ask_plan(id, Afresh::Programs).unwrap_or_default();
        }
        refused(&usage, &name, crate::clock::clock()).map_or(Ok(()), Err)?;
        let turn = self.row("turns", of.turn_id).map_err(|e| e.text)?;
        let word = |key: &str| turn[key].as_str().unwrap_or("");
        if !kept_for_me::asked_by_person(word("by"), word("principal")) {
            if let Some(kept) = self.kept_back(id, MODEL) {
                return Err(kept.no_search(&name).into());
            }
        }
        let task = self.row("tasks", of.task_id);
        let counted = task.and_then(|task| self.budget_of_search(&task, &agent));
        let (turn, project) = counted.map_err(|e| e.text)?;
        Ok((agent, turn, project))
    }

    /// Wait for one of the account's places, as long as there would be time left to search.
    fn place_to_search<'a>(
        of: &Search<'a>,
        until: Instant,
        go_on: &dyn Fn() -> bool,
    ) -> Option<Place<'a>> {
        while Instant::now() < until && go_on() {
            let mut all = lock(&SEARCHING);
            let n = all.entry(of.account.to_string()).or_default();
            if *n < PLACES {
                *n += 1;
                return Some(Place(of.account));
            }
            drop(all);
            std::thread::sleep(Duration::from_millis(100));
        }
        None
    }

    /// Search, now that it is allowed: the results in words, or why there are none.
    pub(in crate::engine) fn search_through(
        &self,
        of: &Search,
        go_on: &(dyn Fn() -> bool + Sync),
    ) -> Result<String, Failed> {
        // A debug build can be told another time, so that the flow check sees it run out.
        let told = crate::test_hooks::number(test_hook!("WORKROOM_TEST_SEARCH_MS"));
        let time = told.map_or(MOST_TIME, Duration::from_millis);
        let until = Instant::now() + time;
        // With less left than 15 of the 40 seconds no program is started.
        let latest = until - time * 3 / 8;
        let name = self.account_name(of.account);
        let busy = "was busy with other searches, so this one was not started. Search again";
        let _place = match Self::place_to_search(of, latest, go_on) {
            Some(place) => place,
            None if go_on() => return Err(format!("{name} {busy}").into()),
            None => return Err(NOT_WANTED.to_string().into()),
        };
        // All of it again: the person's answer and the place may have taken long.
        self.require_consent().map_err(|e| e.text)?;
        if self.agents().searches != Some(Service::Account(of.account.into())) {
            return Err(MOVED.to_string().into());
        }
        let (agent, turn, project) = self.may_search(of)?;
        if Instant::now() >= latest {
            return Err(format!(
                "It took so long to find out how much of {name}'s plan is used that too little time was left, so the \
                 search was not started. Search again"
            ).into());
        }
        if !go_on() {
            return Err(NOT_WANTED.to_string().into());
        }
        let id = self.db(|c| search_start(c, &turn, project, now()));
        let id = id.map_err(|e| e.text)?;
        let dir = self.home.join("searches").join(id.to_string());
        let mut room = crate::fsutil::private_dir(&dir)
            .map_err(|e| no(500, e))
            .and_then(|()| self.room_for_search(&agent, &dir));
        let so_far = |used: &Reported| {
            self.save_may_lose("what a search has used so far", |c| {
                search_so_far(c, id, used)
            });
        };
        let bounds = Bounds {
            until,
            go_on,
            so_far: &so_far,
        };
        let void = self.rest_void(of.account);
        let ran = match &mut room {
            Ok(room) => run(&Claude, room, of.words, &bounds),
            Err(why) => Ran::not_started(&why.text),
        };
        self.clear_room(room.ok(), &dir);
        let state = match (&ran.found, ran.started) {
            (_, false) => NOT_STARTED,
            (Ok(_), _) => "done",
            (Err(_), _) if !go_on() => "stopped",
            (Err(_), _) => "failed",
        };
        // First of all, so that no other turn or search starts with it. An answer is the agent's, saved or not.
        let rests = ran
            .limit
            .as_ref()
            .and_then(|l| self.rest_after_search(of, l, void));
        self.save_once("the end of a search", |c| {
            search_end(c, id, state, &ran.used, now())
        });
        let found = ran.found.map(|found| in_words(&found, of));
        found.map_err(|why| match rests {
            Some(until) => format!("{why}. It rests until {}", rest::when(until)).into(),
            None => why.into(),
        })
    }

    /// The account ran into its limit in a search: it rests, as after a turn, unless its sign-in changed since `void`.
    /// Gives until when, if it rests now.
    fn rest_after_search(&self, of: &Search, limit: &Limit, void: u64) -> Option<i64> {
        let said = rest::rest_until(limit, crate::clock::clock());
        let (until, kind) = self.with_rest_void(of.account, void, || {
            let kept = std::cell::RefCell::new((said, limit.kind.clone()));
            self.save_once("until when the account rests after a search", |c| {
                *kept.borrow_mut() = rest::keep_rest(c, of.account, said, &limit.kind, now())?;
                Ok(())
            });
            kept.into_inner()
        })?;
        self.note(
            of.task_id,
            "workroom",
            "account.rest",
            json!({"account": of.account, "kind": kind, "until": until, "said_until": limit.until, "starts_again": false}),
        );
        Some(until)
    }
}

fn in_words(found: &Answer, of: &Search) -> String {
    let mut said = match found.hits.is_empty() {
        true => "Nothing was found.".to_string(),
        false => found.listed(of.results),
    };
    if !found.summary.is_empty() {
        said = said + "\n\nA summary that a model wrote of them:\n" + &found.summary;
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limit_that_may_be_this_models_and_is_nearly_full_or_not_known_stops_a_search() {
        let why = |given: i64, quotas: Value| {
            let usage = json!({"given": given, "quotas": quotas, "plan_why": "no answer came"});
            refused(&usage, "Mine", 1000)
        };
        let one = |used: Value, of: Value| {
            let of = json!({"name": "Week", "used_percent": used, "for": of, "resets": "1970-01-02T00:00:00Z"});
            why(1000, json!([{"name": "Day", "used_percent": 5.0}, of]))
        };
        for (used, of, stops) in [
            (json!(96.9), json!(null), false),
            (json!(97.0), json!(null), true),
            (json!(100.0), json!({"model": "Haiku"}), true),
            (json!(100.0), json!({"model": "Opus"}), false),
            (json!(100.0), json!({"what": "not said"}), true),
            (json!(null), json!(null), true),
        ] {
            let said = one(used.clone(), of.clone());
            assert_eq!(said.is_some(), stops, "{used} {of}: {said:?}");
            // The limit's name may be a service's word: it is for the person alone.
            if let Some(said) = said {
                assert!(said.why.contains("It starts again 1970-01-02"));
                assert!(!said.why.contains("Week") && said.details == "Week");
            }
        }
        // Numbers of five minutes ago count still; older ones, and none, are not known.
        let low = json!([{"name": "Day", "used_percent": 5.0}]);
        assert!(why(700, low.clone()).is_none());
        for unknown in [why(699, low), why(1000, json!([]))] {
            let said = unknown.unwrap();
            assert!(said.why.contains("could not be found out") && !said.why.contains("no answer"));
            assert_eq!(said.details, "no answer came");
        }
    }

    #[test]
    fn a_search_limit_from_before_a_new_sign_in_does_not_rest_the_account() {
        let dir = testdir::TestDir::new("wr", "search-void");
        let e = crate::engine::tests::engine_in(&dir, "");
        let of = Search {
            task_id: 1,
            turn_id: 1,
            account: "claude",
            words: "q",
            results: 1,
        };
        let limit = Limit {
            kind: "five_hour".into(),
            until: Some(crate::clock::clock() + 3600),
        };
        let before = e.rest_void("claude");
        e.plan_void("b");
        assert!(e.rest_after_search(&of, &limit, before).is_some());
        e.plan_void("claude");
        assert!(e.rest_after_search(&of, &limit, before).is_none());
        assert!(e.resting("claude").is_none());
        assert!(e
            .rest_after_search(&of, &limit, e.rest_void("claude"))
            .is_some());
        assert!(e.resting("claude").is_some());
    }
}
