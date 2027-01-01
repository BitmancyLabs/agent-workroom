//! What the "always allow" answers in the database were given for: each tool and each project's organization, as the
//! settings had them when everything was last taken back. The settings of now are held against this picture, not against
//! what this run read before, so a change is found also when it was made, or a stop came, before it was taken back.
//!
//! The settings refuse a key by its shape only, so a tool may hold a short password. The picture has a digest of each
//! tool, keyed with a random value in a file of the data folder ([`KEY`]), which is in no backup: who has a copy of the
//! database alone can't try passwords against it.
//!
//! Area: Accounts and agents.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use hmac::{Hmac, KeyInit, Mac};
use ledger::hex::hex;
use rusqlite::{params, Connection};
use sha2::Sha256;

use crate::database::GIVEN_FOR;
use crate::settings::Agents;

/// The file of the value the digests are keyed with.
const KEY: &str = "answers.key";

#[derive(PartialEq)]
pub(super) struct Picture {
    /// The digest of no tool: another one, and the digests can't be compared.
    pub(super) key: String,
    /// The digest of each tool, and whether it is every agent's.
    tools: BTreeMap<String, (String, bool)>,
    /// The organization of each project that is not in the built-in one, by its folder.
    orgs: BTreeMap<String, String>,
}

impl Picture {
    /// The settings as they are now.
    pub(super) fn of(agents: &Agents, home: &Path) -> Result<Picture, String> {
        let keyed = Hmac::<Sha256>::new_from_slice(&key(home)?).map_err(|e| e.to_string())?;
        let digest = |text: &str| hex(&keyed.clone().chain_update(text).finalize().into_bytes());
        // `McpServer::json` says all that makes the tool, and not its shown name. Another form of it there would count as
        // a change of every tool.
        let tools = agents.mcp.iter().map(|tool| {
            let every = agents.mcp_every.contains(&tool.id);
            (tool.id.clone(), (digest(&tool.json().to_string()), every))
        });
        let (key, tools, orgs) = (digest(""), tools.collect(), agents.orgs.clone());
        Ok(Picture { key, tools, orgs })
    }

    /// The one kept. None: nothing was ever taken back by one, as at the first start that keeps it.
    pub(super) fn kept(c: &Connection) -> Result<Option<Picture>, String> {
        let sql = "SELECT stage FROM upkeep WHERE name = ?1";
        let Some(row) = super::db::one(c, sql, params![GIVEN_FOR])? else {
            return Ok(None);
        };
        let text = row["stage"].as_str().unwrap_or("");
        let (key, tools, orgs) = serde_json::from_str(text).map_err(|e| e.to_string())?;
        Ok(Some(Picture { key, tools, orgs }))
    }

    pub(super) fn keep(&self, c: &Connection) -> Result<(), String> {
        let text = serde_json::json!([self.key, self.tools, self.orgs]).to_string();
        let sql = "INSERT OR REPLACE INTO upkeep (name, stage, ts) VALUES (?1, ?2, ?3)";
        super::db::exec(c, sql, params![GIVEN_FOR, text, super::now()]).map(|_| ())
    }

    /// The tools that are not what they were, or not for whom they were, each with whether it is or was every agent's.
    /// A new one is among them only where every agent has it: an ACP agent's answer by kind would cover it.
    pub(super) fn changed_tools(&self, now: &Picture) -> Vec<(String, bool)> {
        let ids: BTreeSet<&String> = self.tools.keys().chain(now.tools.keys()).collect();
        let changed = ids.into_iter().filter_map(|id| {
            let (was, is) = (self.tools.get(id), now.tools.get(id));
            let every = [was, is].iter().flatten().any(|(_, every)| *every);
            (was != is && (was.is_some() || every)).then(|| (id.clone(), every))
        });
        changed.collect()
    }

    /// The folders of the projects that are in another organization now.
    pub(super) fn moved(&self, now: &Picture) -> Vec<String> {
        let mut folders: BTreeSet<&String> = self.orgs.keys().chain(now.orgs.keys()).collect();
        folders.retain(|f| self.orgs.get(*f) != now.orgs.get(*f));
        folders.into_iter().cloned().collect()
    }
}

/// The value the digests are keyed with, made where there is none: every tool counts as changed then. One that can't be
/// read is not replaced.
fn key(home: &Path) -> Result<Vec<u8>, String> {
    let file = home.join(KEY);
    let failed = |e: std::io::Error| format!("{}: {e}", file.display());
    match std::fs::read(&file) {
        Ok(key) if key.len() == 32 => return Ok(key),
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(failed(e)),
        _ => {}
    }
    let key = basics::random::random::<32>()?;
    crate::fsutil::write_atomic(&file, &key, crate::fsutil::WriteOpts::PRIVATE).map_err(failed)?;
    Ok(key.to_vec())
}

#[cfg(test)]
mod tests {
    use super::super::tests::engine_in;
    use super::super::*;
    use super::*;

    const NOTES: &str = "[mcp.notes]\ncommand = \"notes\"\nenv = { PLACE = \"hunter2\" }\n";

    /// The settings of a Workroom that runs are others now. Nothing is taken back yet.
    fn change(e: &Engine, more: &str) {
        let file = e.home.with_file_name("changed.toml");
        std::fs::write(&file, format!("[agent]\nprogram = \"/bin/true\"\n{more}")).unwrap();
        let settings = crate::settings::Settings::load_from(Some(file)).unwrap();
        lock(&e.agents).1 = Arc::new(Agents::of(&settings, None, &e.home).unwrap());
        e.taking_back.set(false);
    }

    /// A task with the tool, and three answers of its project: for the tool, for an ACP agent's kind, and for neither.
    fn allow(e: &Engine) -> i64 {
        let task = "INSERT INTO tasks (project_id, title, prompt, state, created_ts, agent_tools) VALUES (?1, 't', 'p', 'draft', 1, 'notes')";
        let answer = "INSERT INTO project_rules (project_id, tool, created_ts) VALUES (?1, ?2, 1)";
        e.db(|c| {
            let one = project_folder::for_a_test(c, "one", "/tmp/no-such-one")?;
            for tool in ["mcp__notes__save", "acp:other", "Bash"] {
                db::exec(c, answer, params![one, tool])?;
            }
            db::insert(c, task, params![one])
        })
        .unwrap()
    }

    /// How many answers each entry of the record says went.
    fn said(e: &Engine, action: &str) -> Vec<Value> {
        let all = e.record_entries(None, Some(action), 100).unwrap();
        let all = all["entries"].as_array().unwrap().iter();
        all.map(|x| x["detail"]["grants_dropped"].clone()).collect()
    }

    #[test]
    fn a_start_takes_back_what_changed_while_stopped_and_nothing_else() {
        let dir = testdir::TestDir::new("wr", "off");
        let e = engine_in(&dir, NOTES);
        let task = allow(&e);
        // As before the update: the first start that keeps a picture takes nothing out.
        e.db(|c| db::exec(c, "DELETE FROM upkeep", [])).unwrap();
        drop(e);
        for same in [NOTES, &format!("# mine\n{NOTES}name = \"Mine\"\n")] {
            let e = engine_in(&dir, same);
            assert_eq!(e.grants(task).len(), 3, "{same}");
            // A service's key, and another one at the next start.
            std::fs::create_dir_all(e.home.join("keys")).unwrap();
            std::fs::write(e.home.join("keys/notes.key"), same).unwrap();
        }
        // One value of its `env` alone.
        let changed = NOTES.replace("hunter2", "hunter3");
        let e = engine_in(&dir, &changed);
        assert_eq!(e.grants(task).len(), 1);
        assert_eq!(said(&e, "settings.mcp.grants_dropped"), [2]);
        let asked_before = e.tool_changed_since("mcp__notes__save", task, now() - 60);
        assert_eq!(asked_before.unwrap().as_deref(), Some("notes"));
        let kept = e.db(|c| db::rows(c, "SELECT stage FROM upkeep", []));
        let kept = json!(kept.unwrap()).to_string();
        assert!(kept.contains("notes") && !kept.contains("hunter") && !kept.contains("PLACE"));
        // The value the digests are keyed with is lost: the tool counts as changed.
        let again =
            "INSERT INTO rules (task_id, tool, created_ts) VALUES (?1, 'mcp__notes__save', 1)";
        e.db(|c| db::exec(c, again, params![task])).unwrap();
        std::fs::remove_file(e.home.join(KEY)).unwrap();
        drop(e);
        assert_eq!(engine_in(&dir, &changed).grants(task).len(), 1);
    }

    #[test]
    fn what_a_stop_or_a_failure_left_is_not_used_and_goes_at_the_next_look() {
        let dir = testdir::TestDir::new("wr", "cut");
        let e = engine_in(&dir, NOTES);
        let task = allow(&e);
        let changed = NOTES.replace("hunter2", "hunter3");
        let run = |sql: &str| e.db(|c| c.execute_batch(sql).map_err(|e| e.to_string()));
        run("CREATE TRIGGER no BEFORE DELETE ON project_rules BEGIN SELECT RAISE(ABORT, 'full'); END").unwrap();
        run("INSERT INTO rules (task_id, tool, created_ts) SELECT id, 'mcp__notes__save', 1 FROM tasks").unwrap();
        change(&e, &changed);
        e.take_back_rest();
        assert!(e.grants(task).is_empty() && e.task_shares(task).is_err());
        assert!(e.tool_changed_since("Bash", task, now() + 9).is_err());
        run("DROP TRIGGER no").unwrap();
        e.lapse_tick(0);
        assert_eq!(e.grants(task).len(), 1, "the clock's look finds it again");
        assert_eq!(said(&e, "settings.mcp.grants_dropped"), [3]);
        // Cut between taking the settings and taking the answers out.
        let moved = format!("{changed}[projects.\"/tmp/no-such-one\"]\norg = \"press\"\n");
        change(&e, &moved);
        drop(e);
        let e = engine_in(&dir, &moved);
        assert_eq!(e.grants(task).len(), 0);
        assert_eq!(said(&e, "project.left_behind"), [1]);
    }

    #[test]
    fn a_tool_that_becomes_or_was_every_agents_counts_and_a_new_one_for_some_does_not() {
        let picture = |tools: &[(&str, bool)]| {
            let one = |(id, every): &(&str, bool)| (id.to_string(), (String::new(), *every));
            let tools = tools.iter().map(one).collect();
            let (key, orgs) = (String::new(), BTreeMap::new());
            Picture { key, tools, orgs }
        };
        let was = picture(&[("a", false), ("b", true), ("c", false)]);
        let now = picture(&[("a", true), ("b", false), ("d", false), ("e", true)]);
        let changed = [("a", true), ("b", true), ("c", false), ("e", true)];
        let changed = changed.map(|(id, every)| (id.to_string(), every));
        assert_eq!(was.changed_tools(&now), changed);
    }
}
