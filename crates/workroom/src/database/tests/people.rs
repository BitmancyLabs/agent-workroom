// Persons, agents, and what was turned off and stays off.

use std::path::Path;

use rusqlite::Connection;
use serde_json::json;
use testdir::TestDir;

use super::*;

/// A copy from when the agent ann was in her first life, and a second since, made again by the person. A suggestion for
/// the first waits in both. The copy says too that the record's history of agents is still to be read.
fn ann_made_again(home: &Path) -> copies::Copy {
    use crate::track;
    let ann = |instructions: &str| crate::agent_files::NamedAgent {
        id: "ann".into(),
        instructions: instructions.into(),
        ..Default::default()
    };
    let c = raw(home);
    track::note_version(&c, "default", &ann("One."), true, 10).unwrap();
    c.execute_batch(
        "INSERT INTO suggestions (id, kind, org, agent, life, by_agent, action, note, was, text, why, happened, based_on, same, from_task, from_turn, ts) \
         VALUES (1, 'note', 'default', 'ann', 1, 'ann', 'add', '', '', 'For the first.', 'w', 'h', '[]', 's', 1, 1, 11);",
    )
    .unwrap();
    let copy = went_on(home);
    track::older::begin(&c, 500, 20).unwrap();
    let begun = track::older::begin(&c, 900, 20).unwrap().unwrap();
    track::older::set_done(&c, &begun, 20).unwrap();
    track::note_removed(&c, "default", "ann", 30).unwrap();
    track::note_version(&c, "default", &ann("Two."), true, 40).unwrap();
    copy
}

fn life_of_ann(home: &Path) -> Option<i64> {
    let all = crate::track::versions(&raw(home), "default", "ann").unwrap();
    crate::track::life_now(&all, false)
}

#[test]
fn an_agent_made_again_since_the_copy_stays_another_one() {
    let t = TestDir::new("wr-database", "agent-again");
    let home = data(&t);
    let copy = ann_made_again(&home);
    let versions = all(&home, "SELECT * FROM agent_versions ORDER BY id");
    put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    assert_eq!(
        all(&home, "SELECT * FROM agent_versions ORDER BY id"),
        versions
    );
    // What waits is for the one before, and shows as that: it cannot be approved into the new one.
    assert_eq!(life_of_ann(&home), Some(2));
    assert_eq!(
        all(&home, "SELECT life, state FROM suggestions"),
        [json!({"life": 1, "state": "open"})]
    );
    // Her history is not read out of the record a second time, on top of what was taken over.
    let begun = crate::track::older::begin(&raw(&home), 5000, 50).unwrap();
    assert_eq!(begun.and_then(|b| b.record), None);
    assert_eq!(
        all(
            &home,
            "SELECT lines FROM upkeep WHERE name = 'track_record_then'"
        ),
        [json!({"lines": 500})]
    );
}

#[test]
fn where_nobody_can_say_who_an_agent_is_now_no_suggestion_waits() {
    let t = TestDir::new("wr-database", "agent-unknown");
    let home = data(&t);
    let copy = ann_made_again(&home);
    let whole = bytes(&home);
    std::fs::write(crate::paths::db_file(&home), vec![7u8; whole.len()]).unwrap();
    let done = put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    assert!(done.unread.is_some());
    assert_eq!(life_of_ann(&home), Some(1), "as far as the copy knows");
    assert!(all(&home, "SELECT * FROM suggestions").is_empty());
}

#[test]
fn what_the_person_turned_off_stays_off_in_a_copy_from_before_the_folder_was_a_row() {
    let t = TestDir::new("wr-database", "folders-off");
    let home = first_version(&t);
    raw(&home)
        .execute_batch(
            "UPDATE projects SET after_finish = './deploy ' || id, ready_build = 'make', ready_said = 'old', lead_on = 1, lead_wakes = 100",
        )
        .unwrap();
    drop(open(&home).unwrap());
    // Folders are not numbered as projects are for good, so the change must not go by that.
    raw(&home)
        .execute_batch(
            "UPDATE folders SET after_finish = '', ready_build = '' WHERE id = 1; \
             UPDATE folders SET after_finish = 'changed', ready_said = 'new' WHERE id = 2; \
             UPDATE projects SET lead_on = 0, lead_wakes = 5 WHERE id = 1; \
             DROP TRIGGER projects_main_folder_other; DROP TRIGGER project_folders_main_kept; DELETE FROM project_folders; \
             UPDATE projects SET main_folder = 9 WHERE id = 1; UPDATE projects SET main_folder = 1 WHERE id = 2; \
             UPDATE folders SET id = 9 WHERE id = 1; UPDATE folders SET id = 1 WHERE id = 2;",
        )
        .unwrap();
    let said = "after_finish, ready_build, ready_said, lead_on, lead_wakes";
    let off = [
        json!({"after_finish": "", "ready_build": "", "ready_said": "old", "lead_on": 0, "lead_wakes": 5}),
        json!({"after_finish": "changed", "ready_build": "make", "ready_said": "new", "lead_on": 1, "lead_wakes": 100}),
    ];
    let copy = copies::list(&home).remove(0);
    put_back::put_back(&home, &copy, 9).unwrap();
    assert_eq!(
        all(&home, &format!("SELECT {said} FROM projects ORDER BY id")),
        off
    );
    // The other way: a copy with the folder apart, put back over a database of the first version.
    let t = TestDir::new("wr-database", "folders-off-newer");
    let newer = data(&t);
    raw(&newer)
        .execute_batch("UPDATE folders SET after_finish = './deploy', ready_build = 'make'")
        .unwrap();
    let copy = copies::make(&raw(&newer), &newer, db::VERSION, 1).unwrap();
    std::fs::copy(crate::paths::db_file(&home), crate::paths::db_file(&newer)).unwrap();
    put_back::put_back(&newer, &copy, 9).unwrap();
    assert_eq!(
        all(
            &newer,
            "SELECT after_finish, ready_build FROM project_rows ORDER BY id"
        ),
        [
            json!({"after_finish": "", "ready_build": ""}),
            json!({"after_finish": "changed", "ready_build": "make"}),
        ]
    );
}

#[test]
fn what_was_turned_off_stays_off_where_an_older_workroom_added_its_columns_to_projects() {
    let t = TestDir::new("wr-database", "folders-off-stray");
    let home = data(&t);
    raw(&home)
        .execute_batch(
            "UPDATE folders SET after_finish = './deploy', ready_build = 'make'; \
             ALTER TABLE projects ADD COLUMN after_finish TEXT NOT NULL DEFAULT ''; \
             ALTER TABLE projects ADD COLUMN ready_build TEXT NOT NULL DEFAULT '';",
        )
        .unwrap();
    let copy = copies::make(&raw(&home), &home, db::VERSION, 1).unwrap();
    raw(&home)
        .execute_batch("UPDATE folders SET after_finish = '', ready_build = ''")
        .unwrap();
    put_back::put_back(&home, &copy, 9).unwrap();
    assert_eq!(
        all(
            &home,
            "SELECT after_finish, ready_build FROM folders WHERE id = 1"
        ),
        [json!({"after_finish": "", "ready_build": ""})]
    );
}

#[test]
fn who_is_a_person_now_stays_one_when_an_older_copy_is_put_back() {
    let t = TestDir::new("wr-database", "people");
    let home = data(&t);
    let ids = |home: &Path| all(home, "SELECT id, name, computer FROM people ORDER BY id");
    let first = crate::people::own(&raw(&home)).unwrap();
    // One copy from before there were people, one that names another as the one who runs this computer.
    let before = {
        let conn = raw(&home);
        conn.execute_batch("ALTER TABLE people RENAME TO kept_aside")
            .unwrap();
        let version = db::version(&conn).unwrap();
        let copy = copies::make(&conn, &home, version, 1_800_000_000).unwrap();
        conn.execute_batch("ALTER TABLE kept_aside RENAME TO people")
            .unwrap();
        copy
    };
    let other = copies::make(
        &raw(&home),
        &home,
        db::version(&raw(&home)).unwrap(),
        1_800_000_001,
    )
    .unwrap();
    raw(&home)
        .execute_batch(
            "UPDATE people SET computer = 0, name = 'Ada', removed_ts = 5; \
             INSERT INTO people (id, name, computer, created_ts) VALUES ('new', 'Ben', 1, 9);",
        )
        .unwrap();
    let now = ids(&home);
    assert_eq!(now.len(), 2);
    for (copy, at) in [(&before, 1_800_000_100), (&other, 1_800_000_200)] {
        put_back::put_back(&home, copy, at).unwrap();
        assert_eq!(ids(&home), now);
        assert_eq!(crate::people::own(&raw(&home)).unwrap(), "new");
        assert_eq!(
            all(&home, "SELECT id FROM people WHERE removed_ts > 0"),
            [json!({"id": first})]
        );
    }
}

#[test]
fn people_stay_who_they_are_when_another_part_of_the_database_is_damaged() {
    // The page of this table is overwritten: whether the people can still be read then.
    for (table, kept) in [("rules", true), ("people", false)] {
        let t = TestDir::new("wr-database", &format!("damaged-{table}"));
        let home = data(&t);
        let id = crate::people::own(&raw(&home)).unwrap();
        let work = all(&home, UIDS);
        // The copy a first start with people makes: from before them.
        let conn = raw(&home);
        let version = db::version(&conn).unwrap();
        let old = home.join("old.db");
        std::fs::copy(crate::paths::db_file(&home), &old).unwrap();
        let before = Connection::open(&old).unwrap();
        without_uids(&before);
        before.execute_batch("DROP TABLE people").unwrap();
        let copy = copies::make(&before, &home, version, 1_800_000_000).unwrap();
        drop(before);
        std::fs::remove_file(&old).unwrap();
        let page: i64 = conn
            .query_row(
                "SELECT rootpage FROM sqlite_master WHERE name = ?1",
                [table],
                |r| r.get(0),
            )
            .unwrap();
        drop(conn);
        let mut whole = bytes(&home);
        let at = (page as usize - 1) * 4096;
        whole[at..at + 4096].fill(0xff);
        std::fs::write(crate::paths::db_file(&home), &whole).unwrap();
        let done = put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
        assert!(done.unread.is_some() && done.anchors, "{table}");
        drop(open(&home).unwrap());
        let now = crate::people::own(&raw(&home)).unwrap();
        assert_eq!(now == id, kept, "{table}");
        assert_eq!(all(&home, UIDS), work, "{table}");
    }
}

/// There are never two of one person: the page's account is not in the database and outlives it. Whoever it names runs the
/// computer again from the next start, whether an older copy was put back or the database was made anew.
#[test]
fn the_accounts_person_comes_back_when_the_database_no_longer_knows_them() {
    for way in ["damaged", "made anew"] {
        let t = TestDir::new("wr-database", &format!("account-{}", way.replace(' ', "-")));
        let home = data(&t);
        let settings = t.join("page").join("config.toml");
        let made_up = crate::password::random_hex::<16>().unwrap(); // leak-gate: allow password module call, no secret
        crate::password::choose(Some(&settings), &made_up).unwrap(); // leak-gate: allow password module call, no secret
                                                                     // As a start does it (`api/mod.rs`).
        let start = || {
            drop(open(&home).unwrap());
            let named = signin::account::named(Some(&settings)).unwrap();
            let file = crate::paths::db_file(&home);
            let own = crate::people::at_start(&file, named.as_deref()).unwrap();
            let sign_ins = signin::SignIns::new(Some(settings.clone()));
            sign_ins.belongs_to(&own);
            (own, sign_ins.account().unwrap().unwrap().person)
        };
        let (id, account) = start();
        assert_eq!(id, account);

        if way == "damaged" {
            let conn = raw(&home);
            conn.execute_batch("ALTER TABLE people RENAME TO kept_aside")
                .unwrap();
            let version = db::version(&conn).unwrap();
            let copy = copies::make(&conn, &home, version, 1_800_000_000).unwrap();
            conn.execute_batch("ALTER TABLE kept_aside RENAME TO people")
                .unwrap();
            let page: i64 = conn
                .query_row(
                    "SELECT rootpage FROM sqlite_master WHERE name = 'people'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            drop(conn);
            let mut whole = bytes(&home);
            let at = (page as usize - 1) * 4096;
            whole[at..at + 4096].fill(0xff);
            std::fs::write(crate::paths::db_file(&home), &whole).unwrap();
            put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
        } else {
            for end in ["", "-wal", "-shm"] {
                let mut file = crate::paths::db_file(&home).into_os_string();
                file.push(end);
                let _ = std::fs::remove_file(file);
            }
        }
        drop(open(&home).unwrap());
        let just_made = crate::people::own(&raw(&home)).unwrap();
        assert_ne!(just_made, id, "{way}: another is made meanwhile");
        for _ in 0..2 {
            assert_eq!(start(), (id.clone(), id.clone()), "{way}");
            let mut people = all(&home, "SELECT id, name, computer FROM people");
            people.sort_by_key(|p| p["computer"].as_i64());
            assert_eq!(
                people,
                [
                    json!({"id": just_made, "name": "", "computer": 0}),
                    json!({"id": id, "name": "", "computer": 1})
                ],
                "{way}"
            );
        }
    }
}

#[test]
fn work_from_before_people_were_kept_names_nobody_and_the_record_still_holds() {
    let t = TestDir::new("wr-database", "before-people");
    let home = first_version(&t);
    append_as_person(&home, "task.create", "task/1", json!({})).unwrap();
    drop(db::open(&crate::paths::db_file(&home)).unwrap());
    for table in [
        "tasks",
        "turns",
        "queued",
        "rules",
        "project_rules",
        "permissions",
        "resume_after_limit",
    ] {
        let rows = all(&home, &format!("SELECT person_id FROM {table}"));
        assert!(!rows.is_empty(), "{table}");
        assert!(
            rows.iter().all(|r| r["person_id"] == ""),
            "{table}: {rows:?}"
        );
    }
    assert_eq!(
        all(&home, "SELECT name, computer FROM people"),
        [json!({"name": "", "computer": 1})]
    );
    assert!(verified(&home));
}

#[test]
fn coordinator_off_stays_off() {
    let t = TestDir::new("wr-database", "sr-lead");
    let home = data(&t);
    raw(&home)
        .execute_batch(
            "UPDATE projects SET lead_on = 1, lead_wakes = 100, lead_task = 1 WHERE id = 1; \
             UPDATE folders SET after_finish = './deploy', ready_build = 'make', ready_said = 'old' WHERE id = 1",
        )
        .unwrap();
    let copy = went_on(&home);
    raw(&home)
        .execute_batch(
            "UPDATE projects SET lead_on = 0, lead_wakes = 5 WHERE id = 1; \
             UPDATE folders SET after_finish = '', ready_build = '', ready_said = '' WHERE id = 1",
        )
        .unwrap();
    put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    assert_eq!(
        all(
            &home,
            "SELECT lead_on, lead_wakes, after_finish, ready_build, ready_said FROM project_rows WHERE id = 1"
        ),
        [json!({"lead_on": 0, "lead_wakes": 5, "after_finish": "", "ready_build": "", "ready_said": ""})]
    );
}
