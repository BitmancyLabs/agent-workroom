use super::*;

/// What is known to be missing of a program that says its cost and its tokens: nothing.
const SAYS_ALL: [&str; 2] = ["", ""];

fn at(text: &str) -> i64 {
    text.parse::<ZonedDateTime>()
        .unwrap_or_else(|e| panic!("{text}: {e}"))
        .timestamp()
        .as_second()
}

fn tz(name: &str) -> TimeZone {
    zone(Some(name)).unwrap()
}

fn text(scope: &str, measure: &str, limit: &str, period: &str) -> BudgetText {
    BudgetText {
        scope: scope.into(),
        measure: measure.into(),
        limit: limit.into(),
        period: period.into(),
        ..BudgetText::default()
    }
}

#[test]
fn a_day_a_week_and_a_month_start_where_the_calendar_of_the_time_zone_says() {
    let berlin = tz("Europe/Berlin");
    let now = at("2026-12-15T10:30:00+01:00[Europe/Berlin]");
    assert_eq!(
        bounds(Period::Day, &berlin, now).unwrap(),
        (
            at("2026-12-15T00:00:00+01:00[Europe/Berlin]"),
            Some(at("2026-12-16T00:00:00+01:00[Europe/Berlin]"))
        )
    );
    // 15 December 2026 is a Tuesday: its week began on Monday the 14th.
    assert_eq!(
        bounds(Period::Week, &berlin, now).unwrap(),
        (
            at("2026-12-14T00:00:00+01:00[Europe/Berlin]"),
            Some(at("2026-12-21T00:00:00+01:00[Europe/Berlin]"))
        )
    );
    // December ends in the next year.
    assert_eq!(
        bounds(Period::Month, &berlin, now).unwrap(),
        (
            at("2026-12-01T00:00:00+01:00[Europe/Berlin]"),
            Some(at("2027-01-01T00:00:00+01:00[Europe/Berlin]"))
        )
    );
    assert_eq!(bounds(Period::Total, &berlin, now).unwrap(), (0, None));
    // A Monday is the first day of its own week, and a Sunday the last of the week before.
    let monday = at("2026-12-14T00:00:00+01:00[Europe/Berlin]");
    assert_eq!(bounds(Period::Week, &berlin, monday).unwrap().0, monday);
    assert_eq!(
        bounds(Period::Week, &berlin, monday - 1).unwrap(),
        (at("2026-12-07T00:00:00+01:00[Europe/Berlin]"), Some(monday))
    );
}

#[test]
fn the_first_and_last_second_of_a_month_are_in_that_month_whatever_its_length() {
    let utc = tz("UTC");
    for (first, next) in [
        ("2027-01-01", "2027-02-01"),
        ("2027-02-01", "2027-03-01"),
        // a leap year's February
        ("2028-02-01", "2028-03-01"),
        ("2026-12-01", "2027-01-01"),
    ] {
        let (start, end) = (
            at(&format!("{first}T00:00:00+00:00[UTC]")),
            at(&format!("{next}T00:00:00+00:00[UTC]")),
        );
        for now in [start, start + 86_400 * 14, end - 1] {
            assert_eq!(
                bounds(Period::Month, &utc, now).unwrap(),
                (start, Some(end)),
                "{first} at {now}"
            );
        }
        assert_eq!(bounds(Period::Month, &utc, end).unwrap().0, end);
    }
    assert_eq!(
        (at("2028-03-01T00:00:00+00:00[UTC]") - at("2028-02-01T00:00:00+00:00[UTC]")) / 86_400,
        29
    );
}

#[test]
fn the_same_moment_is_in_another_day_and_month_in_another_time_zone() {
    // 23:30 on 30 November in New York is 05:30 on 1 December in Berlin and 13:30 that day in Tokyo.
    let now = at("2026-11-30T23:30:00-05:00[America/New_York]");
    let (ny, tokyo) = (tz("America/New_York"), tz("Asia/Tokyo"));
    assert_eq!(
        bounds(Period::Month, &ny, now).unwrap().0,
        at("2026-11-01T00:00:00-04:00[America/New_York]")
    );
    assert_eq!(
        bounds(Period::Month, &tokyo, now).unwrap().0,
        at("2026-12-01T00:00:00+09:00[Asia/Tokyo]")
    );
    assert_eq!(
        bounds(Period::Day, &tokyo, now).unwrap().0,
        at("2026-12-01T00:00:00+09:00[Asia/Tokyo]")
    );
    assert_eq!(
        bounds(Period::Day, &ny, now).unwrap().1,
        Some(now + 30 * 60)
    );
}

#[test]
fn a_day_in_which_the_clocks_change_is_23_or_25_hours_and_its_week_and_month_follow() {
    let berlin = tz("Europe/Berlin");
    // Clocks go forward on 28 March 2027 (02:00 -> 03:00) and back on 31 October 2027 (03:00 -> 02:00).
    let spring = bounds(
        Period::Day,
        &berlin,
        at("2027-03-28T12:00:00+02:00[Europe/Berlin]"),
    )
    .unwrap();
    assert_eq!(spring.0, at("2027-03-28T00:00:00+01:00[Europe/Berlin]"));
    assert_eq!(spring.1.unwrap() - spring.0, 23 * 3600);
    let autumn = bounds(
        Period::Day,
        &berlin,
        at("2027-10-31T12:00:00+01:00[Europe/Berlin]"),
    )
    .unwrap();
    assert_eq!(autumn.1.unwrap() - autumn.0, 25 * 3600);
    // The hour that comes twice is in the one day both times.
    for twice in [
        "2027-10-31T02:30:00+02:00[Europe/Berlin]",
        "2027-10-31T02:30:00+01:00[Europe/Berlin]",
    ] {
        assert_eq!(bounds(Period::Day, &berlin, at(twice)).unwrap(), autumn);
    }
    // The week of the change is an hour short, and still Monday to Monday at midnight.
    let week = bounds(
        Period::Week,
        &berlin,
        at("2027-03-28T12:00:00+02:00[Europe/Berlin]"),
    )
    .unwrap();
    assert_eq!(
        week,
        (
            at("2027-03-22T00:00:00+01:00[Europe/Berlin]"),
            Some(at("2027-03-29T00:00:00+02:00[Europe/Berlin]"))
        )
    );
    assert_eq!(week.1.unwrap() - week.0, 7 * 86_400 - 3600);
    // March starts in winter time and ends in summer time.
    let month = bounds(
        Period::Month,
        &berlin,
        at("2027-03-30T12:00:00+02:00[Europe/Berlin]"),
    )
    .unwrap();
    assert_eq!(
        month,
        (
            at("2027-03-01T00:00:00+01:00[Europe/Berlin]"),
            Some(at("2027-04-01T00:00:00+02:00[Europe/Berlin]"))
        )
    );
}

#[test]
fn where_the_clocks_skip_midnight_the_day_starts_at_the_first_time_there_is() {
    // In Santiago the clocks went from 24:00 on 5 September 2026 straight to 01:00 on the 6th.
    let santiago = tz("America/Santiago");
    let noon = at("2026-09-06T12:00:00-03:00[America/Santiago]");
    let (start, end) = bounds(Period::Day, &santiago, noon).unwrap();
    assert_eq!(start, at("2026-09-06T01:00:00-03:00[America/Santiago]"));
    assert_eq!(end.unwrap() - start, 23 * 3600);
    // The second before it is the day before.
    assert_eq!(
        bounds(Period::Day, &santiago, start - 1).unwrap().1,
        Some(start)
    );
}

#[test]
fn a_budget_is_read_from_its_table_and_a_wrong_one_is_refused_with_why() {
    let b = Budget::parse(
        "claude-month",
        &text("account:claude", "usd", "12.5", "month"),
    )
    .unwrap();
    assert_eq!(
        (
            b.scope.clone(),
            b.measure,
            b.limit,
            b.period,
            b.warn_at,
            b.tz.clone()
        ),
        (
            Scope::Account("claude".into()),
            Measure::Usd,
            12.5,
            Period::Month,
            80,
            None
        )
    );
    assert_eq!(b.in_words(), "$12.50 this month for account:claude");
    let mut full = text("workflow:acme/build-and-review", "turns", "40", "week");
    full.tz = "Europe/Berlin".into();
    full.warn_at = "50".into();
    let b = Budget::parse("wf", &full).unwrap();
    assert_eq!(
        b.scope,
        Scope::Workflow {
            org: "acme".into(),
            id: "build-and-review".into()
        }
    );
    assert_eq!((b.warn_at, b.tz.as_deref()), (50, Some("Europe/Berlin")));
    assert_eq!(b.scope.text(), "workflow:acme/build-and-review");
    for (scope, words) in [
        (
            "workspace:acme/marketing",
            "the workspace marketing of acme",
        ),
        // A folder is taken whole, whatever its name holds.
        ("project:/srv/a: b/c", "the project in /srv/a: b/c"),
    ] {
        let b = Budget::parse("a", &text(scope, "usd", "5", "week")).unwrap();
        assert_eq!(b.scope.text(), scope);
        assert_eq!(b.in_words(), format!("$5.00 this week for {words}"));
    }
    for (id, t, why) in [
        ("Month", text("item", "usd", "1", "day"), "lower-case"),
        ("a", text("", "usd", "1", "day"), "needs its scope"),
        ("a", text("item", "usd", "", "day"), "needs its limit"),
        ("a", text("project:x", "usd", "1", "day"), "scope is"),
        ("a", text("project:", "usd", "1", "day"), "scope is"),
        ("a", text("workspace:acme", "usd", "1", "day"), "scope is"),
        ("a", text("workspace:acme/", "usd", "1", "day"), "scope is"),
        (
            "a",
            text("workspace:acme/a/b", "usd", "1", "day"),
            "scope is",
        ),
        ("a", text("account:", "usd", "1", "day"), "scope is"),
        ("a", text("workflow:acme", "usd", "1", "day"), "scope is"),
        ("a", text("items", "usd", "1", "day"), "scope is"),
        ("a", text("item", "eur", "1", "day"), "measure is"),
        ("a", text("item", "usd", "1", "year"), "period is"),
        ("a", text("item", "usd", "0", "day"), "above 0"),
        ("a", text("item", "usd", "-3", "day"), "above 0"),
        ("a", text("item", "usd", "lots", "day"), "above 0"),
        ("a", text("item", "usd", "inf", "day"), "above 0"),
        ("a", text("item", "turns", "2.5", "day"), "whole number"),
        ("a", text("item", "tokens", "0.5", "day"), "whole number"),
    ] {
        let got = Budget::parse(id, &t).unwrap_err();
        assert!(got.contains(why), "{t:?}: {got}");
    }
    for (warn, why) in [("0", "1 to 100"), ("101", "1 to 100"), ("most", "1 to 100")] {
        let mut t = text("item", "usd", "1", "day");
        t.warn_at = warn.into();
        assert!(Budget::parse("a", &t).unwrap_err().contains(why));
    }
    let mut t = text("item", "usd", "1", "day");
    t.tz = "Europe/Atlantis".into();
    assert!(Budget::parse("a", &t)
        .unwrap_err()
        .contains("not a time zone"));
}

#[test]
fn a_scope_counts_the_turns_it_names_and_no_others() {
    let turn = Turn {
        task_id: 7,
        org: "acme".into(),
        account: "work".into(),
        workflow: "build".into(),
        ..Turn::default()
    };
    let m = |scope: &str| counts(&Scope::parse(scope).unwrap(), &turn);
    assert!(m("account:work") && !m("account:claude") && !m("account:acme"));
    assert!(m("org:acme") && !m("org:default") && !m("org:work"));
    assert!(m("item"));
    assert!(m("workflow:acme/build") && !m("workflow:default/build") && !m("workflow:acme/review"));
    // Nobody said where its project is: no budget of a workspace or a project is asked.
    assert!(!m("workspace:acme/marketing") && !m("project:/srv/letters"));
    let placed = |project_org: &str| Turn {
        folder: "/srv/letters".into(),
        project_org: project_org.into(),
        workspace: "marketing".into(),
        ..turn.clone()
    };
    let m = |scope: &str, turn: &Turn| counts(&Scope::parse(scope).unwrap(), turn);
    let here = placed("acme");
    assert!(m("workspace:acme/marketing", &here) && m("project:/srv/letters", &here));
    assert!(!m("workspace:acme/lab", &here) && !m("workspace:default/marketing", &here));
    assert!(!m("project:/srv", &here) && !m("project:/srv/letters/a", &here));
    // Its project went to another organization, which has a workspace of that name too: the task stays with the one it was
    // made in, as with an organization's budget, and its project's budget goes on counting it.
    let gone = placed("other");
    assert!(!m("workspace:acme/marketing", &gone) && !m("workspace:other/marketing", &gone));
    assert!(m("project:/srv/letters", &gone));
}

/// No project is anywhere: for the budgets that do not ask.
fn nowhere() -> Places<'static> {
    static NONE: BTreeMap<String, String> = BTreeMap::new();
    Places {
        orgs: &NONE,
        workspaces: &NONE,
    }
}

#[test]
fn a_workspaces_budget_counts_its_projects_as_they_are_now_and_a_projects_its_own() {
    use crate::project_folder::for_a_test;
    let conn = meter();
    db::migrate(&conn).unwrap();
    let now = at("2026-12-15T10:00:00+00:00[UTC]");
    // Letters is in Marketing. So is a project of another organization, in a workspace of the same name.
    for (id, folder) in [(1, "/srv/letters"), (2, "/srv/lab"), (3, "/srv/other")] {
        assert_eq!(for_a_test(&conn, "p", folder).unwrap(), id);
    }
    // Task 4 is the coordinator of Letters, whose row stands with another project; 5 was it before, and is a quick chat now.
    for (task, project, lead_of) in [(1, 1, 0), (2, 2, 0), (3, 3, 0), (4, 3, 1), (5, 3, 0)] {
        db::exec(
            &conn,
            "INSERT INTO tasks (id, project_id, title, prompt, state, created_ts, lead_of) \
             VALUES (?1, ?2, 't', 'p', 'idle', 1, ?3)",
            params![task, project, lead_of],
        )
        .unwrap();
    }
    // Each turn's row has the project it was for; that of task 4 is from before a coordinator's had.
    for (turn, task, project, org, cost) in [
        (1, 1, 1, "acme", 1.0),
        (2, 2, 2, "acme", 2.0),
        (3, 3, 3, "other", 4.0),
        (4, 4, 3, "acme", 8.0),
        (5, 5, 1, "acme", 16.0),
        (6, 5, 3, "acme", 32.0),
    ] {
        ran(
            &conn,
            turn,
            task,
            org,
            "claude",
            "simple",
            now,
            Some(cost),
            None,
        );
        let set = "UPDATE meter SET project_id = ?1 WHERE turn_id = ?2";
        db::exec(&conn, set, params![project, turn]).unwrap();
    }
    let map = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
        let owned = |(a, b): &(&str, &str)| (a.to_string(), b.to_string());
        pairs.iter().map(owned).collect()
    };
    let orgs = map(&[
        ("/srv/letters", "acme"),
        ("/srv/lab", "acme"),
        ("/srv/other", "other"),
    ]);
    let spent = |scope: &str, workspaces: &[(&str, &str)]| {
        let b = Budget::parse("b", &text(scope, "usd", "50", "month")).unwrap();
        let workspaces = map(workspaces);
        let places = Places {
            orgs: &orgs,
            workspaces: &workspaces,
        };
        status(&conn, &b, None, now, &places).unwrap().spent
    };
    let first = [("/srv/letters", "marketing"), ("/srv/other", "marketing")];
    assert_eq!(spent("workspace:acme/marketing", &first), 25.0);
    assert_eq!(spent("workspace:other/marketing", &first), 4.0);
    assert_eq!(spent("workspace:acme/lab", &first), 0.0);
    // The lab's project is put in it: what it used this month goes with it, as the Usage page shows it.
    let both = [("/srv/letters", "marketing"), ("/srv/lab", "marketing")];
    assert_eq!(spent("workspace:acme/marketing", &both), 27.0);
    assert_eq!(spent("project:/srv/letters", &first), 25.0);
    assert_eq!(spent("project:/srv/lab", &[]), 2.0);
    // A slash at the end is no other folder.
    assert_eq!(spent("project:/srv/lab/", &[]), 2.0);
    assert_eq!(spent("project:/srv", &first), 0.0);
}

#[test]
fn an_id_is_made_from_what_is_counted_and_the_period_and_never_a_taken_one() {
    use crate::project_folder::for_a_test;
    let conn = meter();
    db::migrate(&conn).unwrap();
    let long = "The newsletter that goes out to everyone every single week";
    for (name, folder) in [
        ("Our Letters!", "/srv/a"),
        ("日本語", "/srv/b"),
        (long, "/srv/c"),
        ("Müller", "/srv/d"),
        ("Ö", "/srv/e"),
    ] {
        for_a_test(&conn, name, folder).unwrap();
    }
    let names = nowhere().names(&conn).unwrap();
    let made = |scope: &str, period: &str, taken: &[&str]| {
        let scope = Scope::parse(scope).unwrap();
        let id = names.made_id(&scope, Period::parse(period).unwrap(), |id| {
            taken.contains(&id)
        });
        assert_eq!(id_ok(&id), Ok(()), "{id}");
        id
    };
    let claude = "account:claude";
    assert_eq!(made(claude, "month", &[]), "claude-month");
    assert_eq!(made(claude, "month", &["claude-week"]), "claude-month");
    let two = ["claude-month", "claude-month-2"];
    assert_eq!(made(claude, "month", &two[..1]), "claude-month-2");
    assert_eq!(made(claude, "month", &two), "claude-month-3");
    assert_eq!(made("account:work_plan", "day", &[]), "work-plan-day");
    assert_eq!(
        made("workflow:default/simple", "total", &[]),
        "simple-total"
    );
    assert_eq!(made("item", "day", &[]), "each-item-day");
    assert_eq!(made("project:/srv/a", "week", &[]), "our-letters-week");
    // An accented letter gives its plain one, also where it is the whole name.
    assert_eq!(made("project:/srv/d", "month", &[]), "muller-month");
    assert_eq!(made("project:/srv/e", "month", &[]), "o-month");
    // No letter or digit an id can have: the kind's word, and never the folder.
    assert_eq!(made("project:/srv/b", "week", &[]), "project-week");
    // A very long name leaves room for the period and the number.
    let first = made("project:/srv/c", "month", &[]);
    assert_eq!(first, "the-newsletter-that-goes-out-to-ev-month");
    let second = made("project:/srv/c", "month", &[&first]);
    assert_eq!(second, "the-newsletter-that-goes-out-to-month-2");
}

/// The parts by project add up to the whole. A coordinator's turn is its project's, also one from before its row said so,
/// and also once another took its place; two projects of one name are told apart by their folders.
#[test]
fn usage_by_project_adds_up_with_coordinators_and_quick_chats_in_it() {
    use crate::project_folder::for_a_test;
    let conn = meter();
    db::migrate(&conn).unwrap();
    for (id, name, folder) in [
        (1, "letters", "/srv/a"),
        (2, "letters", "/srv/b"),
        (3, "", "/srv/c"),
    ] {
        assert_eq!(for_a_test(&conn, name, folder).unwrap(), id);
    }
    db::exec(&conn, "UPDATE projects SET kind = 'chats' WHERE id = 3", []).unwrap();
    for (task, project, lead_of) in [(1, 1, 0), (2, 2, 0), (3, 3, 0), (4, 3, 1), (5, 3, 0)] {
        let new = "INSERT INTO tasks (id, project_id, title, prompt, state, created_ts, lead_of) \
                   VALUES (?1, ?2, 't', 'p', 'idle', 1, ?3)";
        db::exec(&conn, new, params![task, project, lead_of]).unwrap();
    }
    // Task 4 coordinates the first project and its row is an old one; task 5 did before it. Project 9 is not there.
    for (turn, task, project) in [
        (1, 1, 1),
        (2, 2, 2),
        (3, 3, 3),
        (4, 4, 3),
        (5, 5, 1),
        (6, 1, 9),
    ] {
        ran(
            &conn,
            turn,
            task,
            "default",
            "claude",
            "",
            100,
            Some(1.0),
            None,
        );
        let set = "UPDATE meter SET project_id = ?1 WHERE turn_id = ?2";
        db::exec(&conn, set, params![project, turn]).unwrap();
    }
    let by = |by: &str| usage(&conn, by, 0, &tz("UTC"), None, None, &nowhere()).unwrap();
    let rows = by("project");
    let said: Vec<_> = rows
        .iter()
        .map(|r| {
            let text = |key: &str| r[key].as_str().unwrap();
            (
                r["project"].as_i64(),
                text("name"),
                text("beside"),
                r["turns"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        said,
        [
            (Some(1), "letters", "/srv/a", 3),
            (Some(2), "letters", "/srv/b", 1),
            (None, "Quick chats", "", 1),
            (None, "Projects that are no longer here", "", 1),
        ]
    );
    assert!(usage_table("project", &rows).contains("letters (/srv/a)"));
    let none = by("workspace");
    assert_eq!(
        (none.len(), &none[0]["name"], &none[0]["turns"]),
        (1, &json!("No workspace"), &json!(6))
    );
}

fn meter() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(db::SCHEMA).unwrap();
    conn
}

/// One ended turn: `cost` and `tokens` none is "the program did not say".
#[allow(clippy::too_many_arguments)]
fn ran(
    conn: &Connection,
    turn: i64,
    task: i64,
    org: &str,
    account: &str,
    workflow: &str,
    ts: i64,
    cost: Option<f64>,
    tokens: Option<i64>,
) {
    let t = Turn {
        task_id: task,
        org: org.into(),
        account: account.into(),
        workflow: workflow.into(),
        ..Turn::default()
    };
    meter_start(conn, turn, &t, 1, "claude", "doing", "person", ["", ""], ts).unwrap();
    let r = Reported {
        model: "m".into(),
        tokens: tokens.map(|n| Tokens {
            input: n,
            ..Tokens::default()
        }),
        cost_usd: cost,
        no_cost: if cost.is_none() {
            "it reports no cost".into()
        } else {
            String::new()
        },
        no_tokens: if tokens.is_none() {
            "it reports no tokens".into()
        } else {
            String::new()
        },
    };
    meter_end(conn, turn, "done", &r, ts + 5).unwrap();
}

#[test]
fn a_budget_adds_up_what_its_turns_reported_in_its_period_and_nothing_else() {
    let conn = meter();
    let now = at("2026-12-15T10:00:00+00:00[UTC]");
    let last_month = at("2026-11-30T23:59:59+00:00[UTC]");
    ran(
        &conn,
        1,
        1,
        "acme",
        "claude",
        "build",
        last_month,
        Some(9.0),
        Some(900),
    );
    ran(
        &conn,
        2,
        1,
        "acme",
        "claude",
        "build",
        now - 86_400 * 3,
        Some(1.5),
        Some(100),
    );
    ran(
        &conn,
        3,
        2,
        "acme",
        "work",
        "review",
        now - 3600,
        Some(2.0),
        Some(200),
    );
    ran(
        &conn,
        4,
        3,
        "default",
        "claude",
        "simple",
        now - 60,
        Some(0.25),
        Some(50),
    );
    let b = |scope: &str, measure: &str, limit: &str, period: &str| {
        let mut t = text(scope, measure, limit, period);
        t.tz = "UTC".into();
        Budget::parse("b", &t).unwrap()
    };
    let spent = |b: &Budget, item| status(&conn, b, item, now, &nowhere()).unwrap();
    // By account, org, workflow: this month's turns only; `total` takes last month's too.
    assert_eq!(
        spent(&b("account:claude", "usd", "10", "month"), None).spent,
        1.75
    );
    assert_eq!(
        spent(&b("account:claude", "usd", "10", "total"), None).spent,
        10.75
    );
    assert_eq!(spent(&b("org:acme", "usd", "10", "month"), None).spent, 3.5);
    assert_eq!(
        spent(&b("workflow:acme/build", "usd", "10", "month"), None).spent,
        1.5
    );
    assert_eq!(spent(&b("org:acme", "usd", "10", "day"), None).spent, 2.0);
    assert_eq!(
        spent(&b("org:acme", "tokens", "1000", "month"), None).spent,
        300.0
    );
    assert_eq!(
        spent(&b("org:acme", "turns", "10", "month"), None).spent,
        2.0
    );
    // An item budget counts each item alone.
    let item = b("item", "usd", "2", "total");
    assert_eq!(spent(&item, Some(1)).spent, 10.5);
    assert_eq!(spent(&item, Some(2)).spent, 2.0);
    assert_eq!(spent(&item, Some(9)).spent, 0.0);
    // Percent, the warning and the stop.
    let org = b("org:acme", "usd", "4", "month");
    let s = spent(&org, None);
    assert!((s.percent(&org) - 87.5).abs() < 1e-9 && s.warns(&org) && !s.over(&org));
    let tight = b("org:acme", "usd", "3.5", "month");
    assert!(spent(&tight, None).over(&tight) && !spent(&tight, None).warns(&tight));
    let wide = b("org:acme", "usd", "100", "month");
    assert!(!spent(&wide, None).warns(&wide) && !spent(&wide, None).over(&wide));
    // A turn that is still running is a turn, and has reported nothing yet: it is in no sum and in no
    // list of turns that reported nothing.
    let t = Turn {
        task_id: 2,
        org: "acme".into(),
        account: "work".into(),
        workflow: "review".into(),
        ..Turn::default()
    };
    meter_start(&conn, 5, &t, 1, "claude", "s", "person", SAYS_ALL, now).unwrap();
    assert_eq!(
        spent(&b("org:acme", "turns", "10", "month"), None).spent,
        3.0
    );
    let s = spent(&b("org:acme", "usd", "10", "month"), None);
    assert_eq!((s.spent, s.turns, s.unknown.len()), (3.5, 3, 0));
    // A turn whose program never started (the sandbox ended before it) used nothing and counts nowhere: not
    // as a turn, and not as one that reported nothing.
    meter_start(&conn, 6, &t, 1, "claude", "s", "person", SAYS_ALL, now).unwrap();
    let nothing = Reported {
        no_cost: "the program did not start".into(),
        no_tokens: "the program did not start".into(),
        ..Reported::default()
    };
    meter_end(&conn, 6, NOT_STARTED, &nothing, now).unwrap();
    assert_eq!(
        spent(&b("org:acme", "turns", "10", "month"), None).spent,
        3.0
    );
    let s = spent(&b("org:acme", "usd", "10", "month"), None);
    assert_eq!((s.spent, s.turns, s.unknown.len()), (3.5, 3, 0));
}

#[test]
fn at_the_turn_of_a_year_each_period_counts_the_turns_that_started_in_it() {
    let conn = meter();
    let turns = |zone: &str, period: &str, now: i64| {
        let mut t = text("org:acme", "turns", "10", period);
        t.tz = zone.into();
        let b = Budget::parse("b", &t).unwrap();
        status(&conn, &b, None, now, &nowhere()).unwrap().turns
    };
    let (old, new) = (
        at("2026-12-31T23:59:50+00:00[UTC]"),
        at("2027-01-01T00:00:05+00:00[UTC]"),
    );
    let midnight = at("2027-01-01T00:00:00+00:00[UTC]");
    let all = |zone: &str, now: i64| ["day", "week", "month"].map(|p| turns(zone, p, now));
    ran(
        &conn,
        1,
        1,
        "acme",
        "claude",
        "build",
        old,
        Some(1.0),
        Some(10),
    );
    assert_eq!(all("UTC", midnight - 1), [1, 1, 1]);
    assert_eq!(all("UTC", midnight), [0, 1, 0]);
    // New York is five hours behind: there it is still December 31.
    assert_eq!(all("America/New_York", midnight), [1, 1, 1]);
    // Usage takes `since` as the server does where the question names none: this month's first second.
    let utc = tz("UTC");
    let ask = |since: i64, zone: &TimeZone| {
        usage(&conn, "item", since, zone, None, None, &nowhere()).unwrap()
    };
    assert_eq!(
        ask(bounds(Period::Month, &utc, midnight).unwrap().0, &utc).len(),
        0
    );
    assert_eq!(ask(0, &utc)[0]["turns"], 1);
    ran(
        &conn,
        2,
        1,
        "acme",
        "claude",
        "build",
        new,
        Some(2.0),
        Some(20),
    );
    assert_eq!(all("UTC", midnight + 60), [1, 2, 1]);
    assert_eq!(all("America/New_York", midnight + 60), [2, 2, 2]);
    // The days both turns began on: two in UTC, and one in New York, where both are on the 31st.
    let days = |zone: &str| {
        usage(&conn, "day", 0, &tz(zone), None, None, &nowhere())
            .unwrap()
            .iter()
            .map(|d| d["day"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(days("UTC"), ["2026-12-31", "2027-01-01"]);
    assert_eq!(days("America/New_York"), ["2026-12-31"]);
}

#[test]
fn a_turn_that_runs_over_midnight_stays_whole_in_the_period_it_started_in() {
    let conn = meter();
    let midnight = at("2027-01-01T00:00:00+00:00[UTC]");
    let t = Turn {
        task_id: 1,
        org: "acme".into(),
        account: "claude".into(),
        workflow: "build".into(),
        ..Turn::default()
    };
    meter_start(
        &conn,
        1,
        &t,
        1,
        "claude",
        "doing",
        "person",
        SAYS_ALL,
        midnight - 10,
    )
    .unwrap();
    let r = Reported {
        model: "m".into(),
        cost_usd: Some(1.0),
        ..Reported::default()
    };
    meter_end(&conn, 1, "done", &r, midnight + 20).unwrap();
    let spent = |period: &str| {
        let mut b = text("org:acme", "usd", "10", period);
        b.tz = "UTC".into();
        status(
            &conn,
            &Budget::parse("b", &b).unwrap(),
            None,
            midnight + 60,
            &nowhere(),
        )
        .unwrap()
        .spent
    };
    assert_eq!(
        (spent("day"), spent("month"), spent("week")),
        (0.0, 0.0, 1.0)
    );
}

#[test]
fn turns_a_person_allowed_hold_for_the_period_and_the_item_they_were_given_for() {
    let conn = meter();
    let now = at("2026-12-15T10:00:00+00:00[UTC]");
    ran(
        &conn,
        1,
        1,
        "acme",
        "claude",
        "build",
        now - 50,
        Some(6.0),
        Some(10),
    );
    ran(
        &conn,
        2,
        2,
        "acme",
        "claude",
        "build",
        now - 40,
        Some(1.0),
        Some(10),
    );
    let mut t = text("org:acme", "usd", "5", "day");
    t.tz = "UTC".into();
    let org = Budget::parse("org", &t).unwrap();
    let s = status(&conn, &org, None, now, &nowhere()).unwrap();
    assert!(s.over(&org) && s.allowed_left == 0);
    assert_eq!(
        view(&conn, &org, now, &nowhere()).unwrap()["state"],
        "stopped"
    );
    let allow = |budget: &str, start: i64, item: i64, turns: i64, used: i64| {
        conn.execute(
            "INSERT INTO budget_allowed (budget, period_start, item, turns, used, ts) VALUES (?1, ?2, ?3, ?4, ?5, 0)",
            params![budget, start, item, turns, used],
        )
        .unwrap();
    };
    // Two allowed today, one of them used; three allowed yesterday are yesterday's.
    allow("org", s.start, 0, 2, 1);
    allow("org", s.start - 86_400, 0, 3, 0);
    allow("other", s.start, 0, 9, 0);
    assert_eq!(
        status(&conn, &org, None, now, &nowhere())
            .unwrap()
            .allowed_left,
        1
    );
    assert_eq!(
        view(&conn, &org, now, &nowhere()).unwrap()["state"],
        "allowed"
    );
    assert_eq!(
        status(&conn, &org, None, now + 86_400, &nowhere())
            .unwrap()
            .allowed_left,
        0
    );
    // For a budget of each item, an allowance is the one item's.
    t.scope = "item".into();
    let item = Budget::parse("each", &t).unwrap();
    allow("each", s.start, 1, 4, 0);
    assert_eq!(
        status(&conn, &item, Some(1), now, &nowhere())
            .unwrap()
            .allowed_left,
        4
    );
    assert_eq!(
        status(&conn, &item, Some(2), now, &nowhere())
            .unwrap()
            .allowed_left,
        0
    );
    let v = view(&conn, &item, now, &nowhere()).unwrap();
    let states: Vec<_> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| (i["item"].as_i64().unwrap(), i["state"].as_str().unwrap()))
        .collect();
    assert_eq!(states, [(1, "allowed"), (2, "ok")]);
}

/// The same budget, made to count something else and back: on the page or in the settings file by hand is one to it.
#[test]
fn turns_allowed_past_a_budget_hold_for_what_it_counted_then() {
    let conn = meter();
    let as_it_is = |scope: &str, measure: &str, limit: &str, period: &str| {
        Budget::parse("b", &text(scope, measure, limit, period)).unwrap()
    };
    let left = |b: &Budget| allowed_left(&conn, b, 0, 0).unwrap();
    let first = as_it_is("account:claude", "turns", "1", "total");
    allow(&conn, &first, 0, 0, 5, 1).unwrap();
    assert_eq!(left(&first), 5);
    assert_eq!(
        left(&as_it_is("account:claude", "turns", "9", "total")),
        5,
        "another limit of the same"
    );
    for other in [
        as_it_is("org:default", "turns", "1", "total"),
        as_it_is("account:claude", "tokens", "1", "total"),
        as_it_is("account:claude", "turns", "1", "month"),
    ] {
        assert_eq!(left(&other), 0, "{other:?}");
        assert_eq!(allowed_next(&conn, &other, 0, 0).unwrap(), None);
        // What is allowed past this one is its own, and the first has its five when it is back.
        allow(&conn, &other, 0, 0, 2, 1).unwrap();
        assert_eq!((left(&other), left(&first)), (2, 5));
    }
    assert_eq!(allowed_next(&conn, &first, 0, 0).unwrap(), Some(1));
}

#[test]
fn what_an_earlier_version_allowed_and_told_is_of_the_budget_as_it_is_at_its_next_turn() {
    let conn = meter();
    conn.execute_batch(
        "INSERT INTO budget_allowed (budget, period_start, item, turns, used, ts) VALUES ('b', 0, 0, 3, 1, 1);
         INSERT INTO budget_marks VALUES ('b', 0, 'warn', '', 1), ('b', 0, 'warn', '7', 1), ('b', 0, 'unmeasured', '/x', 1);",
    )
    .unwrap();
    let was = Budget::parse("b", &text("account:claude", "turns", "2", "total")).unwrap();
    let now = Budget::parse("b", &text("org:default", "turns", "2", "total")).unwrap();
    assert_eq!(allowed_left(&conn, &was, 0, 0).unwrap(), 2);
    for b in [&was, &was, &now] {
        keep_for(&conn, b).unwrap();
    }
    assert_eq!(allowed_left(&conn, &was, 0, 0).unwrap(), 2);
    assert_eq!(allowed_left(&conn, &now, 0, 0).unwrap(), 0);
    let told = db::rows(
        &conn,
        "SELECT key FROM budget_marks WHERE kind = 'warn' ORDER BY key",
        [],
    )
    .unwrap();
    let told: Vec<_> = told.iter().filter_map(|r| r["key"].as_str()).collect();
    assert_eq!(told, [warned_key(&was, ""), warned_key(&was, "7")]);
    // A copy of the database put back has no allowance and keeps the marks: the next one has the number of the first.
    conn.execute_batch("DELETE FROM budget_allowed").unwrap();
    allow(&conn, &now, 0, 0, 4, 1).unwrap();
    assert_eq!(allowed_left(&conn, &now, 0, 0).unwrap(), 4);
    assert_eq!(allowed_left(&conn, &was, 0, 0).unwrap(), 0);
}

#[test]
fn a_turn_that_reported_no_cost_is_unknown_and_never_zero() {
    let conn = meter();
    let now = at("2026-12-15T10:00:00+00:00[UTC]");
    ran(
        &conn,
        1,
        1,
        "acme",
        "copilot",
        "build",
        now - 50,
        None,
        None,
    );
    ran(
        &conn,
        2,
        1,
        "acme",
        "copilot",
        "build",
        now - 40,
        None,
        None,
    );
    ran(
        &conn,
        3,
        1,
        "acme",
        "claude",
        "build",
        now - 30,
        Some(1.0),
        Some(10),
    );
    let mut t = text("account:copilot", "usd", "5", "month");
    t.tz = "UTC".into();
    let b = Budget::parse("b", &t).unwrap();
    let s = status(&conn, &b, None, now, &nowhere()).unwrap();
    assert_eq!(
        s.unknown,
        [Unknown {
            account: "copilot".into(),
            turns: 2,
            searches: 0,
            why: "it reports no cost".into()
        }]
    );
    assert!(!s.over(&b) && !s.warns(&b));
    let v = view(&conn, &b, now, &nowhere()).unwrap();
    assert!(v["spent"].is_null() && v["percent"].is_null(), "{v}");
    assert_eq!(v["unmeasured"][0]["turns"], 2);
    assert!(budget_line(&v).contains("cannot be measured"));
    // In an organization's budget the reported part is a number, and the rest is said beside it.
    t.scope = "org:acme".into();
    let org = Budget::parse("b", &t).unwrap();
    let v = view(&conn, &org, now, &nowhere()).unwrap();
    assert_eq!(
        (v["spent"].as_f64(), v["percent"].as_f64()),
        (Some(1.0), Some(20.0))
    );
    assert_eq!(v["unmeasured"][0]["account"], "copilot");
    // Turns can always be counted.
    t.measure = "turns".into();
    let turns = Budget::parse("b", &t).unwrap();
    let s = status(&conn, &turns, None, now, &nowhere()).unwrap();
    assert_eq!((s.spent, s.unknown.len()), (3.0, 0));
    // What an account's last turn reported.
    assert_eq!(
        account_reported(&conn, "copilot", Measure::Usd).unwrap(),
        Err("it reports no cost".into())
    );
    assert_eq!(
        account_reported(&conn, "claude", Measure::Usd).unwrap(),
        Ok(true)
    );
    assert_eq!(
        account_reported(&conn, "new", Measure::Usd).unwrap(),
        Ok(false)
    );
    assert_eq!(
        account_reported(&conn, "copilot", Measure::Turns).unwrap(),
        Ok(true)
    );
}

#[test]
fn usage_is_added_up_by_account_org_item_model_and_day_with_what_was_not_reported_beside_it() {
    let conn = meter();
    let utc = tz("UTC");
    let day = at("2026-12-14T23:00:00+00:00[UTC]");
    ran(
        &conn,
        1,
        1,
        "acme",
        "claude",
        "build",
        day,
        Some(1.0),
        Some(10),
    );
    ran(
        &conn,
        2,
        1,
        "acme",
        "copilot",
        "build",
        day + 7200,
        None,
        None,
    );
    ran(
        &conn,
        3,
        2,
        "default",
        "claude",
        "simple",
        day + 7300,
        Some(0.5),
        Some(5),
    );
    let by = |by: &str, since: i64| usage(&conn, by, since, &utc, None, None, &nowhere()).unwrap();
    let accounts = by("account", 0);
    assert_eq!(accounts.len(), 2);
    assert_eq!(
        (
            accounts[0]["account"].as_str(),
            accounts[0]["turns"].as_i64(),
            accounts[0]["cost_usd"].as_f64(),
            accounts[0]["input_tokens"].as_i64()
        ),
        (Some("claude"), Some(2), Some(1.5), Some(15))
    );
    assert!(accounts[1]["cost_usd"].is_null() && accounts[1]["input_tokens"].is_null());
    assert_eq!(
        (
            accounts[1]["turns_without_cost"].as_i64(),
            accounts[1]["turns_without_tokens"].as_i64()
        ),
        (Some(1), Some(1))
    );
    let days = by("day", 0);
    assert_eq!(
        days.iter()
            .map(|d| (d["day"].as_str().unwrap(), d["turns"].as_i64().unwrap()))
            .collect::<Vec<_>>(),
        [("2026-12-14", 1), ("2026-12-15", 2)]
    );
    // In Tokyo all three are on the 15th.
    assert_eq!(
        usage(&conn, "day", 0, &tz("Asia/Tokyo"), None, None, &nowhere())
            .unwrap()
            .len(),
        1
    );
    assert_eq!(by("org", 0).len(), 2);
    assert_eq!(by("item", 0)[0]["item"], 1);
    assert_eq!(by("account", day + 7000)[0]["turns"], 1);
    // The model each turn's program said it used.
    let models = by("model", 0);
    assert_eq!(
        (
            models.len(),
            models[0]["model"].as_str(),
            models[0]["turns"].as_i64()
        ),
        (1, Some("m"), Some(3))
    );
    // Some tasks' turns alone, and all but theirs: together they are the whole.
    let part = |only: Only| {
        let rows = usage(&conn, "item", 0, &utc, None, Some(&only), &nowhere()).unwrap();
        let why = not_known(&conn, 0, None, Some(&only)).unwrap();
        let of = |r: &Value| (r["item"].as_i64().unwrap(), r["turns"].as_i64().unwrap());
        (rows.iter().map(of).collect::<Vec<_>>(), why.len())
    };
    let some = |tasks: &[i64], projects: &[i64], but| {
        part(Only {
            tasks: tasks.to_vec(),
            projects: projects.to_vec(),
            but,
        })
    };
    assert_eq!(some(&[1], &[], false), (vec![(1, 2)], 2));
    assert_eq!(some(&[1], &[], true), (vec![(2, 1)], 0));
    assert_eq!(some(&[], &[], false), (vec![], 0));
    assert_eq!(some(&[], &[], true).0.len(), 2);
    // And the turns that were for some projects, whatever their tasks are now.
    let set = "UPDATE meter SET project_id = 7 WHERE task_id = 2";
    db::exec(&conn, set, []).unwrap();
    assert_eq!(some(&[], &[7], false), (vec![(2, 1)], 0));
    assert_eq!(some(&[], &[7], true), (vec![(1, 2)], 2));
    assert!(usage(&conn, "folder", 0, &utc, None, None, &nowhere())
        .unwrap_err()
        .contains("by is"));
    assert_eq!(
        since_of("2026-12-15", &utc).unwrap(),
        at("2026-12-15T00:00:00+00:00[UTC]")
    );
    assert_eq!(since_of("1700000000", &utc).unwrap(), 1_700_000_000);
    assert!(since_of("yesterday", &utc).is_err());
    assert!(usage_table("model", &models).starts_with("last model"));
    // Why something is not known, by account; a turn whose program never started used nothing, and is not listed.
    let never = Turn {
        task_id: 1,
        org: "default".into(),
        account: "claude".into(),
        workflow: "".into(),
        ..Turn::default()
    };
    meter_start(&conn, 99, &never, 1, "claude", "s", "person", SAYS_ALL, day).unwrap();
    meter_end(&conn, 99, NOT_STARTED, &Reported::default(), day).unwrap();
    let why = not_known(&conn, 0, None, None).unwrap();
    let what: Vec<_> = why
        .iter()
        .map(|r| {
            (
                r["what"].as_str().unwrap(),
                r["account"].as_str().unwrap(),
                r["turns"].as_i64().unwrap(),
            )
        })
        .collect();
    let account = accounts[1]["account"].as_str().unwrap();
    assert_eq!(what, [("tokens", account, 1), ("cost", account, 1)]);
    let none = |since: i64, org: Option<&str>| not_known(&conn, since, org, None).unwrap();
    assert!(none(day + 100_000, None).is_empty());
    // One organization's part holds nothing of the others.
    assert_eq!(none(0, Some("acme")), why);
    assert!(none(0, Some("default")).is_empty());
    let lines = not_known_lines(&why);
    assert!(
        lines.contains(&format!("tokens of 1 turn of {account}: ")),
        "{lines}"
    );
    assert_eq!(not_known_lines(&[]), "");
    let table = usage_table("account", &accounts);
    assert!(
        table.contains("not known")
            && table.contains("1.5000")
            && table.contains("cost: 1, tokens: 1"),
        "{table}"
    );
}

/// A turn of account "copilot" for task 1 (1 USD, 10 tokens), and the numbers of four searches it asked for through
/// "claude": one that said all (0.5 USD, 30 tokens), one that said nothing, one whose program never started, and one that
/// still runs, with 0.25 USD and no tokens said so far.
fn searched(conn: &Connection, now: i64) -> [i64; 4] {
    ran(
        conn,
        1,
        1,
        "acme",
        "copilot",
        "build",
        now,
        Some(1.0),
        Some(10),
    );
    let of = Turn {
        task_id: 1,
        org: "acme".into(),
        account: "claude".into(),
        workflow: "build".into(),
        ..Turn::default()
    };
    let ids = [0; 4].map(|_| search_start(conn, &of, 1, now).unwrap());
    let said = Reported {
        model: "small".into(),
        tokens: Some(Tokens {
            input: 20,
            output: 10,
            ..Tokens::default()
        }),
        cost_usd: Some(0.5),
        ..Reported::default()
    };
    let nothing = Reported::default();
    search_end(conn, ids[0], "done", &said, now + 5).unwrap();
    search_end(conn, ids[1], "failed", &nothing, now + 5).unwrap();
    search_end(conn, ids[2], NOT_STARTED, &nothing, now + 5).unwrap();
    let so_far = Reported {
        cost_usd: Some(0.25),
        ..Reported::default()
    };
    search_so_far(conn, ids[3], &so_far).unwrap();
    ids
}

#[test]
fn a_search_counts_on_its_task_and_the_account_that_searched_and_is_no_turn() {
    let conn = meter();
    db::migrate(&conn).unwrap();
    let now = at("2026-12-15T12:00:00+00:00[UTC]");
    searched(&conn, now);
    let of = |scope: &str, measure: &str, item: Option<i64>| {
        let b = Budget::parse("b", &text(scope, measure, "100", "total")).unwrap();
        status(&conn, &b, item, now, &nowhere()).unwrap()
    };
    let used = |scope: &str, measure: &str, item| {
        let s = of(scope, measure, item);
        (s.spent, s.turns)
    };
    assert_eq!(used("account:claude", "usd", None), (0.75, 0));
    assert_eq!(used("account:copilot", "usd", None), (1.0, 1));
    assert_eq!(used("item", "usd", Some(1)), (1.75, 1));
    assert_eq!(used("workflow:acme/build", "tokens", None), (40.0, 1));
    assert_eq!(used("org:acme", "turns", None), (1.0, 1));
    assert_eq!(used("account:claude", "turns", None), (0.0, 0));
    // The one that ended and said nothing is not known, which is not 0. One that runs or never started is not missing.
    let unknown = of("org:acme", "usd", None).unknown;
    assert_eq!(unknown.len(), 1);
    assert_eq!((unknown[0].turns, unknown[0].searches), (0, 1));
    assert!(!unknown[0].why.is_empty());
    let b = Budget::parse("b", &text("org:acme", "usd", "100", "total")).unwrap();
    let line = budget_line(&view(&conn, &b, now, &nowhere()).unwrap());
    assert!(line.contains("what 1 search used is not known"), "{line}");

    let by = |by: &str| usage(&conn, by, 0, &tz("UTC"), None, None, &nowhere()).unwrap();
    let accounts = by("account");
    let claude = &accounts[0];
    assert_eq!(claude["account"], "claude");
    assert_eq!(
        ["turns", "running", "turns_without_cost", "searches"].map(|k| claude[k].as_i64()),
        [Some(0), Some(0), Some(0), Some(4)]
    );
    assert_eq!(
        ["searches_without_cost", "searches_without_tokens"].map(|k| claude[k].as_i64()),
        [Some(1), Some(1)]
    );
    assert_eq!(
        (&claude["cost_usd"], &claude["input_tokens"]),
        (&json!(0.75), &json!(20))
    );
    let item = &by("item")[0];
    assert_eq!(
        (&item["cost_usd"], &item["turns"]),
        (&json!(1.75), &json!(1))
    );
    assert!(by("model").iter().any(|r| r["model"] == "small"));
    let table = usage_table("account", &accounts);
    assert!(table.contains("With what 4 searches used"), "{table}");
    let lines = not_known_lines(&not_known(&conn, 0, None, None).unwrap());
    assert!(lines.contains("cost of 1 search of claude: "), "{lines}");
}

#[test]
fn a_search_cut_by_a_stop_keeps_what_it_had_used_and_says_why_for_the_rest() {
    let conn = meter();
    db::migrate(&conn).unwrap();
    let now = at("2026-12-15T12:00:00+00:00[UTC]");
    let ids = searched(&conn, now);
    meter_recover(&conn, now + 9).unwrap();
    let row = |id: i64| {
        db::one(&conn, "SELECT * FROM searches WHERE id = ?1", [id])
            .unwrap()
            .unwrap()
    };
    let cut = row(ids[3]);
    assert_eq!(
        (&cut["state"], &cut["ended_ts"], &cut["cost_usd"]),
        (&json!("interrupted"), &json!(now + 9), &json!(0.25))
    );
    assert_eq!(
        (&cut["no_cost"], &cut["no_tokens"]),
        (&json!(""), &json!(SEARCH_CUT))
    );
    // Those that had ended stay as they were, and a word that comes too late changes nothing.
    assert_eq!(row(ids[0])["ended_ts"], json!(now + 5));
    search_end(&conn, ids[3], "done", &Reported::default(), now + 20).unwrap();
    assert_eq!(row(ids[3]), cut);
}

#[test]
fn a_turn_cut_midway_counts_with_what_it_used_and_one_that_said_nothing_is_not_known() {
    let conn = meter();
    crate::db::migrate(&conn).unwrap();
    conn.execute_batch(
        "INSERT INTO sessions (id, task_id, role, agent, state, cost_usd, created_ts) VALUES (1, 1, 'author', 'claude', 'running', 2.0, 1);
         INSERT INTO turns (id, session_id, prompt, state, started_ts) VALUES (1, 1, 'p', 'running', 1);
         INSERT INTO turns (id, session_id, prompt, state, started_ts) VALUES (2, 1, 'p', 'running', 1);",
    )
    .unwrap();
    let now = at("2026-12-15T12:00:00+00:00[UTC]");
    let turn = |id: i64, missing: [&str; 2]| {
        let t = Turn {
            task_id: 1,
            org: "acme".into(),
            account: "claude".into(),
            workflow: String::new(),
            ..Turn::default()
        };
        meter_start(&conn, id, &t, 1, "claude", "", "person", missing, now).unwrap();
    };
    turn(1, ["", ""]);
    turn(2, ["", "it never says tokens"]);
    let said = |cost: f64| Reported {
        model: "m".into(),
        tokens: Some(Tokens {
            input: 100,
            ..Tokens::default()
        }),
        cost_usd: Some(cost),
        ..Reported::default()
    };
    let b = Budget::parse("b", &text("org:acme", "usd", "5", "month")).unwrap();
    let cost_of = |table: &str| {
        db::one(&conn, &format!("SELECT * FROM {table} WHERE id = 1"), [])
            .unwrap()
            .unwrap()["cost_usd"]
            .as_f64()
            .unwrap()
    };
    // As its calls go by: the budget, the turn and its conversation have it at once, and it is not added twice.
    for cost in [1.0, 4.0, 4.0] {
        meter_so_far(&conn, 1, 1, &said(cost)).unwrap();
    }
    assert_eq!(status(&conn, &b, None, now, &nowhere()).unwrap().spent, 4.0);
    assert_eq!((cost_of("turns"), cost_of("sessions")), (4.0, 6.0));
    let rows = usage(&conn, "org", 0, &tz("UTC"), None, None, &nowhere()).unwrap();
    assert_eq!(
        (
            &rows[0]["cost_usd"],
            &rows[0]["running"],
            &rows[0]["turns_without_cost"]
        ),
        (&json!(4.0), &json!(2), &json!(0))
    );
    // Workroom stopped, and started again.
    meter_recover(&conn, now + 9).unwrap();
    let s = status(&conn, &b, None, now, &nowhere()).unwrap();
    assert_eq!((s.spent, s.turns), (4.0, 2));
    assert_eq!(
        (
            s.unknown.len(),
            s.unknown[0].turns,
            s.unknown[0].why.as_str()
        ),
        (1, 1, NEVER_ENDED)
    );
    let (one, two) = (meter_of(&conn, 1).unwrap(), meter_of(&conn, 2).unwrap());
    assert_eq!(
        (one.cost_usd, one.no_cost.as_str(), one.no_tokens.as_str()),
        (Some(4.0), "", "")
    );
    assert_eq!((two.cost_usd, two.no_cost.as_str()), (None, NEVER_ENDED));
    assert_eq!(
        two.no_tokens, "it never says tokens",
        "the reason known before holds"
    );
    assert_eq!((cost_of("turns"), cost_of("sessions")), (4.0, 6.0));
    // A late word on a turn that is over changes nothing.
    meter_so_far(&conn, 1, 1, &said(9.0)).unwrap();
    assert_eq!((cost_of("turns"), cost_of("sessions")), (4.0, 6.0));
}

#[test]
fn an_acp_agents_usage_is_read_whether_the_cached_tokens_are_part_of_the_input_or_beside_it() {
    let of = |input: i64, output: i64, read: i64, write: i64, thought: i64, total: i64| {
        Tokens::of_acp(
            &json!({"inputTokens": input, "outputTokens": output, "cachedReadTokens": read,
            "cachedWriteTokens": write, "thoughtTokens": thought, "totalTokens": total}),
        )
        .map(|t| [t.input, t.output, t.cache_read, t.cache_write])
    };
    // Copilot CLI and Hermes Agent: the cached ones are part of the input, the thinking part of the output.
    assert_eq!(of(1000, 100, 400, 50, 20, 1100), Some([550, 100, 400, 50]));
    // Antigravity CLI, a real turn: beside it, and the thinking is part of the output here too.
    let real = of(408_394, 1903, 804_538, 0, 1217, 1_214_835);
    assert_eq!(real, Some([408_394, 1903, 804_538, 0]));
    // The thinking beside the output, with the cached ones either way.
    assert_eq!(of(1000, 100, 400, 0, 20, 1120), Some([600, 120, 400, 0]));
    assert_eq!(of(1000, 100, 400, 0, 20, 1520), Some([1000, 120, 400, 0]));
    // No total: more cached than input can only be beside it.
    assert_eq!(of(10, 5, 400, 0, 0, 0), Some([10, 5, 400, 0]));
    assert_eq!(of(0, 0, 0, 0, 0, 0), None);
    assert_eq!(Tokens::of_acp(&Value::Null), None);
}
