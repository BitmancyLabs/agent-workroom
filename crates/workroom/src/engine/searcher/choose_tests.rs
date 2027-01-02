//! Choosing which account searches: `check_account_id` and `may_search` share one set of reasons.

use super::may::{check_account_id, check_search_setting};
use super::Search;
use crate::engine::tests::engine_with;
use crate::engine::{db, params, project_folder, Engine};
use crate::settings::{Agents, Settings, WEB_ACCOUNT, WEB_SEARCH};
use std::sync::Arc;

fn seed(
    name: &str,
    logins: &[&str],
    text: &str,
    kind: &str,
) -> (testdir::TestDir, Settings, Arc<Engine>) {
    let dir = testdir::TestDir::new("wr", name);
    let (home, repo) = (dir.join("me"), dir.join("repo"));
    for rel in logins {
        std::fs::create_dir_all(home.join(rel)).unwrap();
        std::fs::write(home.join(rel).join(".credentials.json"), "made up").unwrap();
    }
    std::fs::create_dir(&repo).unwrap();
    let file = dir.join("settings.toml");
    let repo_s = format!("{:?}", repo.to_string_lossy());
    std::fs::write(&file, text.replace("{repo}", &repo_s)).unwrap();
    let settings = Settings::load_from(Some(file)).unwrap();
    let e = engine_with(&dir, &settings, Some(&home));
    e.db(|c| {
        let p = project_folder::for_a_test(c, "one", &repo.to_string_lossy())?;
        db::exec(c, "INSERT INTO tasks (id, project_id, title, prompt, state, created_ts, kind) VALUES (1, ?1, 't', 'p', 'working', 1, ?2)", params![p, kind])
    })
    .unwrap();
    (dir, settings, e)
}

fn ask(e: &Engine, account: &str) -> String {
    let s = Search {
        task_id: 1,
        turn_id: 1,
        account,
        words: "q",
        results: 1,
    };
    e.may_search(&s).unwrap_err().why
}

#[test]
fn eligibility_matches_may_search_and_names_each_refusal() {
    let text = "[agent]\nprogram = \"/bin/true\"\nkinds = \"claude,bare,work,out,srv\"\n\
        [accounts.bare]\nkind = \"claude\"\nlabel = \"Bare\"\n\
        [accounts.work]\nkind = \"claude\"\nlabel = \"Work\"\nlogin_dir = \"~/work\"\n\
        [accounts.out]\nkind = \"claude\"\nlabel = \"Out\"\nlogin_dir = \"~/out\"\n\
        [accounts.srv]\nkind = \"claude\"\nlabel = \"Local\"\nbase_url = \"http://127.0.0.1:9\"\nmodel = \"m\"\n\
        [accounts.unoffered]\nkind = \"claude\"\nlabel = \"Hidden\"\nlogin_dir = \"~/hidden\"\n";
    let (dir, mut settings, e) = seed(
        "search-choose",
        &[".claude", "work", "hidden"],
        text,
        "claude",
    );
    let agents = Agents::of(&settings, Some(&dir.join("me")), &dir.join("data")).unwrap();
    let no_page = |_: &str, _: u16| false;
    assert!(check_account_id(&agents, "claude", &no_page).is_ok());
    assert!(check_account_id(&agents, "work", &no_page).is_ok());
    for (i, (id, want)) in [
        ("bare", "the account to choose is `claude`"),
        ("out", "is not signed in"),
        ("srv", "model server"),
        ("unoffered", "turned off in agent.kinds"),
        ("missing", "No account named"),
    ]
    .into_iter()
    .enumerate()
    {
        let why = check_account_id(&agents, id, &no_page).unwrap_err();
        assert!(why.contains(want), "unexpected refusal for case {i}");
    }
    settings.put(WEB_SEARCH, Some("account"));
    settings.put(WEB_ACCOUNT, Some("bare"));
    let via =
        check_search_setting(&settings, WEB_ACCOUNT, &dir.join("data"), &no_page).unwrap_err();
    assert_eq!(
        via,
        check_account_id(&agents, "bare", &no_page).unwrap_err()
    );
    let mut own = Agents::of(&settings, Some(&dir.join("me")), &dir.join("data")).unwrap();
    own.choices
        .get_mut(&("".into(), "work".into()))
        .unwrap()
        .egress = vec![("127.0.0.1".into(), 9000)];
    let page = |h: &str, p: u16| h == "127.0.0.1" && p == 9000;
    assert!(check_account_id(&own, "work", &page)
        .unwrap_err()
        .contains("Workroom's own page"));
    let (missing, off) = (ask(&e, "missing"), ask(&e, "unoffered"));
    assert!(
        missing.contains("No account named") && missing.contains("web.search"),
        "missing account refusal mismatch"
    );
    assert!(
        off.starts_with(&check_account_id(&agents, "unoffered", &no_page).unwrap_err())
            && off.contains("web.search"),
        "turned-off account refusal mismatch"
    );
}

#[test]
fn note_reads_kept_rows_only_and_reports_rest_and_budget() {
    let text = "[agent]\nprogram = \"/bin/false\"\nkinds = \"claude\"\n\
        [budgets.cap]\nscope = \"account:claude\"\nmeasure = \"usd\"\nlimit = 1.0\nperiod = \"month\"\n";
    let (_dir, _settings, e) = seed("search-note", &[".claude"], text, "claude");
    let now = crate::clock::clock();
    assert_eq!(e.search_account_note("claude"), None);
    e.db(|c| db::exec(c, "INSERT INTO account_use (account, name, model, used, resets, seen) VALUES ('claude', 'Week', '', 98.0, 0, ?1)", params![now - 301])).unwrap();
    assert_eq!(e.search_account_note("claude"), None);
    e.db(|c| db::exec(c, "UPDATE account_use SET seen = ?1", params![now]))
        .unwrap();
    assert!(e
        .search_account_note("claude")
        .unwrap()
        .contains("98% used"));
    e.db(|c| db::exec(c, "DELETE FROM account_use", []))
        .unwrap();
    let pid = e.row("tasks", 1).unwrap()["project_id"].as_i64().unwrap();
    e.db(|c| db::exec(c, "INSERT INTO meter (task_id, project_id, org, workflow, step, account, by, started_ts, ended_ts, cost_usd, state) VALUES (1, ?1, 'default', '', '', 'claude', 'person', ?2, ?2, 2.0, 'done')", params![pid, now])).unwrap();
    assert!(e
        .search_account_note("claude")
        .unwrap()
        .contains("is used up"));
    e.db(|c| crate::engine::rest::keep_rest(c, "claude", now + 600, "week", now))
        .unwrap();
    assert!(e
        .search_account_note("claude")
        .unwrap()
        .contains("rests until"));
}

#[test]
fn may_search_says_when_an_account_is_for_another_organization() {
    let text = "[agent]\nprogram = \"/bin/true\"\nkinds = \"claude,work\"\n\
        [accounts.work]\nkind = \"claude\"\nlabel = \"Work\"\nlogin_dir = \"~/work\"\norgs = \"other\"\n";
    let (_dir, _settings, e) = seed("search-org", &["work"], text, "claude");
    let why = ask(&e, "work");
    assert!(
        why.contains("not allowed for this organization") && why.contains("web.search"),
        "other-org refusal mismatch"
    );
}

#[test]
fn may_search_says_when_a_project_has_its_own_agent_kind() {
    let text = "[agent]\nkind = \"claude\"\nprogram = \"/bin/true\"\n\
        [projects.{repo}]\nagent.kind = \"acp\"\nagent.program = \"/bin/true\"\n";
    let (dir, mut settings, e) = seed("search-proj-kind", &[".claude"], text, "acp");
    let home = dir.join("me");
    let data = dir.join("data");
    let offered = |s: &Settings| Agents::of(s, Some(&home), &data).unwrap();
    assert!(check_account_id(&offered(&settings), "claude", &|_, _| false).is_ok());
    let why = ask(&e, "claude");
    assert!(
        why.contains("not among the agents of this project")
            && why.contains("workroom config set agent.kinds")
            && why.contains("keeping what is already listed")
            && !why.contains("More agents")
    );
    settings.put("agent.kinds", Some("claude"));
    assert!(offered(&settings)
        .of_kind(&dir.join("repo").to_string_lossy(), "claude")
        .is_some());
}
