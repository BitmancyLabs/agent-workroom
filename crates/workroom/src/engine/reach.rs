//! Which items an agent reaches from its own: the one rule behind the messages it may send (`messages/`,
//! `messages.reach`) and the conversations it may read (`session_reading.rs`, `sessions.reach`). What only one of the
//! two leaves out or adds stands there.

use super::*;

/// How item `other` (made by `its_parent`, 0 for none) is of the family of item `me` (made by `my_parent`): itself,
/// the item that made `me`, the ones `me` made, or the ones made beside it. Nothing further: not the item that made
/// the one that made it, not an item made by one made beside it. None when it is not of the family.
pub(super) fn kin(me: i64, my_parent: i64, other: i64, its_parent: i64) -> Option<&'static str> {
    if other == me {
        Some("your own item")
    } else if its_parent == me {
        Some("made by your item")
    } else if my_parent != 0 && my_parent == other {
        Some("made your item")
    } else if my_parent != 0 && my_parent == its_parent {
        Some("made beside your item")
    } else {
        None
    }
}

impl Engine {
    /// The items within `reach` (`family`, `project` or `goal`) of `task`, oldest first, each with how it is reached; the
    /// task itself is one of them. With `closed`, merged and discarded ones too. Never a quick chat.
    ///
    /// `key` is the setting `reach` is the word of. What holds an item of another project counts too, not only what holds
    /// `task`: an organization or a workspace that keeps its agents from reaching other projects is not reached from them
    /// either.
    pub(super) fn within_reach(
        &self,
        task: &Value,
        key: &str,
        reach: &str,
        closed: bool,
    ) -> R<Vec<(Value, &'static str)>> {
        let number = |t: &Value, key: &str| t[key].as_i64().unwrap_or(0);
        let (me, project) = (number(task, "id"), number(task, "project_id"));
        // `goal` reaches past the project: the items of the same goal of the same organization, in any project.
        let goal = match task["goal"].as_str() {
            Some(g) if reach == "goal" => g,
            _ => "",
        };
        let org = self.org_of_task(me);
        let rows = self.db(|c| {
            db::rows(
                c,
                "SELECT * FROM seen_tasks WHERE (project_id = ?1 OR (?2 != '' AND goal = ?2)) \
                 AND (?3 OR state NOT IN ('merged', 'done', 'discarded')) ORDER BY id",
                params![project, goal, closed],
            )
        })?;
        // Where each project is now: one that went to another organization took its items along, whichever they were
        // made in. Only the goal reaches past the project.
        let at = match goal {
            "" => None,
            _ => Some(self.placed()?),
        };
        let apart_yet = self.apart_from(me)?;
        let mut out = Vec::new();
        for t in rows {
            let id = number(&t, "id");
            if id != me && apart_yet.contains(&id) {
                continue;
            }
            let elsewhere = number(&t, "project_id") != project;
            // An item of another project is reached only through the goal (the look above), and only in the same
            // organization: two organizations' goals of one name are two goals.
            let apart = || {
                let moved = |at: &placing::Placing| at.of_task(id) != at.of_task(me);
                self.org_of_task(id) != org || at.as_ref().is_none_or(moved)
            };
            let kept_apart = || self.reach_of_task(id, key, "goal") != "goal";
            if self.is_chat(id) || (elsewhere && (apart() || kept_apart())) {
                continue;
            }
            let how = match kin(me, number(task, "parent_id"), id, number(&t, "parent_id")) {
                Some(k) => k,
                None if reach == "family" => continue,
                None if elsewhere => "in your goal, in another project",
                None => "in your project",
            };
            out.push((t, how));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An engine in `dir` whose settings let agents message as far as `messages` and read as far as `sessions`.
    fn engine(dir: &Path, messages: &str, sessions: &str) -> Arc<Engine> {
        let reaches =
            format!("[messages]\nreach = \"{messages}\"\n[sessions]\nreach = \"{sessions}\"\n");
        crate::engine::tests::engine_in(dir, &reaches)
    }

    /// Projects one, two and the quick chats' own, and tasks named by what they are to `me` (task 10 of project one,
    /// with the goal `ship`, made by `mum`).
    fn setup(eng: &Engine) {
        eng.db(|c| {
            c.execute_batch(
                "INSERT INTO folders (id, name, path, base_branch) VALUES (1, 'one', '/tmp/no-such-one', 'main'),
                   (2, 'two', '/tmp/no-such-two', 'main'), (3, 'chats', '/tmp/no-such-chats', 'main');
                 INSERT INTO projects (id, name, main_folder, created_ts, kind, lead_on, lead_task) VALUES
                   (1, 'one', 1, 1, '', 1, 40), (2, 'two', 2, 1, '', 0, 0), (3, 'Quick chats', 3, 1, 'chats', 0, 0);
                 INSERT INTO workflow_versions (sha, workflow, text, parsed, created_ts) VALUES ('w1', 'mine', '',
                   '{\"steps\": [{\"id\": \"doing\"}, {\"id\": \"done\", \"final\": true}]}', 1);",
            )
            .map_err(|e| e.to_string())?;
            // id, project, title, state, maker, goal, organization, step, word for messages, coordinator of
            for t in [
                (1, 1, "gran", "idle", 0, "", "", "", "", 0),
                (2, 1, "mum", "idle", 1, "", "", "", "", 0),
                (3, 1, "aunt", "idle", 1, "", "", "", "", 0),
                (10, 1, "me", "idle", 2, "ship", "", "doing", "", 0),
                (11, 1, "sister", "new", 2, "", "", "doing", "", 0),
                (12, 1, "child", "idle", 10, "", "", "", "", 0),
                (13, 1, "grandchild", "idle", 12, "", "", "", "", 0),
                (14, 1, "merged child", "merged", 10, "", "", "", "", 0),
                (15, 1, "discarded child", "discarded", 10, "", "", "", "", 0),
                (16, 1, "child in its last step", "idle", 10, "", "", "done", "", 0),
                (17, 1, "child that takes no messages", "idle", 10, "", "", "", "send", 0),
                (18, 1, "child that sends none", "idle", 10, "", "", "", "receive", 0),
                (20, 1, "made before the project moved", "idle", 0, "ship", "other", "", "", 0),
                (30, 2, "far", "idle", 0, "ship", "", "", "", 0),
                (31, 2, "far child", "idle", 10, "ship", "", "", "", 0),
                (32, 2, "far child without the goal", "idle", 10, "", "", "", "", 0),
                (33, 2, "far, merged", "merged", 0, "ship", "", "", "", 0),
                (34, 2, "far, of another organization", "idle", 0, "ship", "other", "", "", 0),
                (35, 2, "far, with another goal", "idle", 0, "sell", "", "", "", 0),
                (36, 2, "far, alone", "idle", 0, "", "", "", "", 0),
                (40, 3, "coordinator", "idle", 0, "", "", "", "", 1),
                (41, 3, "chat", "idle", 0, "ship", "", "", "", 0),
                (42, 3, "chat child", "idle", 10, "ship", "", "", "", 0),
            ] {
                let sha = if t.7.is_empty() { "" } else { "w1" };
                db::insert(
                    c,
                    "INSERT INTO tasks (id, project_id, title, prompt, state, created_ts, parent_id, goal, org, step, \
                     agent_messages, lead_of, workflow_sha) VALUES (?1, ?2, ?3, '', ?4, 1, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                    params![t.0, t.1, t.2, t.3, t.4, t.5, t.6, t.7, t.8, t.9, sha],
                )?;
            }
            Ok(())
        })
        .unwrap();
    }

    /// Whose agent the agent of `id` may message and whose conversation it may read, in the order it is told them, each
    /// with how it is reached.
    fn reached(eng: &Engine, id: i64) -> [Vec<(i64, String)>; 2] {
        let peers = eng.peers(id).unwrap();
        let read = eng.readable(id).unwrap();
        [
            peers
                .iter()
                .map(|p| {
                    (
                        p["item"].as_i64().unwrap(),
                        p["relation"].as_str().unwrap().into(),
                    )
                })
                .collect(),
            read.iter()
                .map(|(t, how)| (t["id"].as_i64().unwrap(), how.to_string()))
                .collect(),
        ]
    }

    /// Every reach, asked for tasks of every sort. Messages leave out what has ended, quick chats and an agent that
    /// takes none, and add the project's coordinator; reading shows ended tasks and the task itself, newest first.
    #[test]
    fn who_reaches_whom() {
        const COORDINATED: &[i64] = &[1, 2, 3, 10, 11, 12, 13, 18, 20];
        // The reach, the task that asks, whom it may message, what it may read.
        type Case = (&'static str, i64, &'static [i64], &'static [i64]);
        let cases: &[Case] = &[
            ("off", 10, &[], &[]),
            ("off", 40, &[], &[]),
            ("off", 41, &[], &[]),
            (
                "family",
                10,
                &[2, 11, 12, 18, 40],
                &[18, 17, 16, 15, 14, 12, 11, 10, 2],
            ),
            ("family", 36, &[], &[36]),
            ("family", 40, COORDINATED, &[]),
            ("family", 41, &[], &[]),
            (
                "project",
                10,
                &[1, 2, 3, 11, 12, 13, 18, 20, 40],
                &[20, 18, 17, 16, 15, 14, 13, 12, 11, 10, 3, 2, 1],
            ),
            (
                "project",
                34,
                &[30, 31, 32, 35, 36],
                &[36, 35, 34, 33, 32, 31, 30],
            ),
            ("project", 40, COORDINATED, &[]),
            ("project", 41, &[], &[]),
            (
                "goal",
                10,
                &[1, 2, 3, 11, 12, 13, 18, 20, 30, 31, 40],
                &[33, 31, 30, 20, 18, 17, 16, 15, 14, 13, 12, 11, 10, 3, 2, 1],
            ),
            // No goal of its own: only its project, though others there have one.
            (
                "goal",
                36,
                &[30, 31, 32, 34, 35],
                &[36, 35, 34, 33, 32, 31, 30],
            ),
            // The goal of the same name in the other organization is its own organization's.
            (
                "goal",
                34,
                &[20, 30, 31, 32, 35, 36],
                &[36, 35, 34, 33, 32, 31, 30, 20],
            ),
            ("goal", 40, COORDINATED, &[]),
            // A quick chat reads nothing. It has no message tools either; this is what they would say.
            ("goal", 41, &[10, 30, 31], &[]),
        ];
        // How each task is reached from another: the same words for messages and for reading.
        let how = |me: i64, other: i64| match (me, other) {
            (40, _) => "in the project you coordinate",
            (_, 40) => "your project's coordinator",
            (10, 2) => "made your item",
            (10, 11) => "made beside your item",
            (10, 12 | 14..=18 | 31) => "made by your item",
            (me, other) if me == other => "your own item",
            (34, 20) | (10, 30 | 33) | (41, _) => "in your goal, in another project",
            _ => "in your project",
        };
        for reach in ["off", "family", "project", "goal"] {
            let dir = testdir::TestDir::new("wr", &format!("reach-{reach}"));
            let eng = engine(&dir, reach, reach);
            setup(&eng);
            for (_, me, message, read) in cases.iter().filter(|c| c.0 == reach) {
                let said = |ids: &[i64]| -> Vec<(i64, String)> {
                    ids.iter().map(|o| (*o, how(*me, *o).into())).collect()
                };
                assert_eq!(
                    reached(&eng, *me),
                    [said(message), said(read)],
                    "reach {reach}, task {me}"
                );
            }
        }
    }

    /// Messages go by the reach for messages and reading by the one for reading, also where the two differ.
    #[test]
    fn each_reach_is_read_from_its_own_setting() {
        let ids = |to: &[(i64, String)]| to.iter().map(|(id, _)| *id).collect::<Vec<_>>();
        for (messages, sessions, message, read) in [
            (
                "off",
                "family",
                vec![],
                vec![18, 17, 16, 15, 14, 12, 11, 10, 2],
            ),
            ("family", "off", vec![2, 11, 12, 18, 40], vec![]),
        ] {
            let dir = testdir::TestDir::new("wr", &format!("reach-{messages}-{sessions}"));
            let eng = engine(&dir, messages, sessions);
            setup(&eng);
            let [to, of] = reached(&eng, 10);
            assert_eq!(
                (ids(&to), ids(&of)),
                (message, read),
                "{messages}, {sessions}"
            );
        }
    }

    /// `family` is the item that made this one, the ones it made, and the ones made beside it: what "Before you start"
    /// and docs/messages.md say, at any depth, and nothing further up or across.
    #[test]
    fn a_family_is_parent_children_and_siblings_only() {
        // 1 made 2 and 3; 2 made 4; 3 made 5; 1 has no parent.
        assert_eq!(kin(5, 0, 5, 0), Some("your own item"));
        assert_eq!(kin(2, 1, 1, 0), Some("made your item"));
        assert_eq!(kin(1, 0, 2, 1), Some("made by your item"));
        assert_eq!(kin(2, 1, 3, 1), Some("made beside your item"));
        assert_eq!(kin(4, 2, 2, 1), Some("made your item"));
        // A grandparent, a grandchild, an aunt, a niece and a cousin are not of the family.
        assert_eq!(kin(4, 2, 1, 0), None);
        assert_eq!(kin(1, 0, 4, 2), None);
        assert_eq!(kin(4, 2, 3, 1), None);
        assert_eq!(kin(2, 1, 5, 3), None);
        assert_eq!(kin(4, 2, 5, 3), None);
        // Two items that nothing made are not siblings.
        assert_eq!(kin(6, 0, 7, 0), None);
        // Deep down, a parent and its child still are.
        assert_eq!(kin(10, 9, 9, 8), Some("made your item"));
        assert_eq!(kin(9, 8, 10, 9), Some("made by your item"));
    }
}
