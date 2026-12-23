#[cfg(test)]
mod tests {
    use super::super::*;

    /// An engine in `dir` whose settings give both reaches as `reach`.
    fn engine(dir: &Path, reach: &str) -> Arc<Engine> {
        let (home, cfg_file) = (dir.join("home"), dir.join("settings.toml"));
        std::fs::write(
            &cfg_file,
            format!(
                "[agent]\nprogram = \"/bin/true\"\n[messages]\nreach = \"{reach}\"\n[sessions]\nreach = \"{reach}\"\n"
            ),
        )
        .unwrap();
        let settings = crate::settings::Settings::load_from(Some(cfg_file)).unwrap();
        let agents = crate::settings::Agents::of(&settings, None, &home).unwrap();
        Engine::open(
            home,
            Config {
                fence_bin: PathBuf::from("/bin/true"),
                program_bin: PathBuf::from("/bin/true"),
                agents,
                flags: Vec::new(),
                settings_at_start: Vec::new(),
                page_port: None,
            },
        )
        .unwrap()
    }

    /// Projects one, two and the quick chats' own, and tasks named by what they are to `me` (task 10 of project one,
    /// with the goal `ship`, made by `mum`).
    fn setup(eng: &Engine) {
        eng.db(|c| {
            c.execute_batch(
                "INSERT INTO projects (id, name, path, base_branch, created_ts, kind, lead_on, lead_task) VALUES
                   (1, 'one', '/tmp/no-such-one', 'main', 1, '', 1, 40), (2, 'two', '/tmp/no-such-two', 'main', 1, '', 0, 0),
                   (3, 'Quick chats', '/tmp/no-such-chats', 'main', 1, 'chats', 0, 0);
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
            let eng = engine(&dir, reach);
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
}
