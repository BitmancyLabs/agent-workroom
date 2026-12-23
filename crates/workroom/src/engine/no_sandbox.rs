//! Agents with no sandbox, where the person chose that (`settings::sandbox_off`).
//!
//! Whether a turn runs so is asked before each one, of [`SandboxOff::answer`], and never answered for any other reason:
//! a sandbox that cannot be made refuses the turn. [`Engine::live_for`] makes the session as it makes any other, and
//! what is here stands in for what only a sandbox has:
//!
//! - **Workroom's tools.** There is no bridge to reach them over, so they are given to every agent as programs: two small
//!   scripts ([`Engine::open_programs`]) that name the session's own socket, where Workroom answers as it does otherwise.
//! - **Places.** What the sandbox would show at a place of its own is found where it is on this machine
//!   (`fence::none::Places`), also in what the agent is told ([`Open::words`]).
//! - **The network.** The program connects by itself, and Workroom sees none of it.
//! - **The sign-in.** Claude Code is told where the person's own is kept, so that it renews it as their other sessions
//!   do: a renewal kept anywhere else would sign the person out of those.
//!
//! What cannot be had without one is said, to the person and to the agent, and nothing is refused in its place: such an
//! agent has the person's own reach on this computer.
//!
//! Area: Turns.

use super::*;
use crate::settings::sandbox_off::{Began, Held, Runs, SandboxOff};

/// A session with no sandbox: who began what runs in it, and Workroom's folder for it.
#[derive(Debug, Clone)]
pub(super) struct Open {
    pub began: Began,
    dir: PathBuf,
}

impl Open {
    /// What the agent is told, with the folders shared with it named where it finds them.
    pub fn words(&self, text: &str) -> String {
        let here = self.shared().to_string_lossy().into_owned();
        text.replace(&format!("{}/", shares::SHARE_ROOT), &format!("{here}/"))
    }

    /// The folder with a link to each folder shared with the agent, by its name.
    pub fn shared(&self) -> PathBuf {
        self.dir.join("ref")
    }

    fn programs(&self) -> PathBuf {
        self.dir.join("bin")
    }

    /// The settings Claude Code is given with `--settings`.
    pub fn claude_settings(&self) -> PathBuf {
        self.dir.join("settings.json")
    }

    /// The binds that stand for what is in the folder, for `fence::none::Places`.
    pub fn binds(&self) -> [(String, String); 2] {
        let text = |p: PathBuf| p.to_string_lossy().into_owned();
        [
            (
                text(self.programs()),
                crate::run_check_cli::FENCED_BIN_DIR.to_string(),
            ),
            (text(self.shared()), shares::SHARE_ROOT.to_string()),
        ]
    }
}

/// What an agent with no sandbox is told of where it runs, in place of what the notes say of the sandbox's network.
const NO_SANDBOX: &str = "No sandbox holds you: the person chose that for this project. You run as the person, on their \
own computer, with their files, their network and their other programs in reach, and nothing outside your working folder \
is undone or shown to them afterwards. So leave everything else on the computer as it is unless they asked for it, open \
no file that holds keys or sign-ins, and do not change Workroom's own settings or files. What you leave running is \
ended with your turn.";

/// The same for a turn that only reads the work, in place of what [`READER_NOTE`] says of the folder.
const READS: &str = "\n\nThis turn only reads. Change no file, in your working folder or anywhere else: what you change \
there is not brought back, and nothing is committed. Requests to change files are refused, and so is every command that \
does more than read. Read what you need, and say what you found in your reply.";

/// One of the notes of `mod.rs` for the turn's agent: about its network, or that it has no sandbox at all.
pub(super) fn where_it_runs(
    note: &str,
    open: bool,
    told: &ToldNetwork,
    web: Option<&web::WebTools>,
) -> String {
    if !open {
        return with_network(note, told, web);
    }
    let note = note.replacen("inside Workroom, in a sandbox.", "inside Workroom.", 1);
    let mut place = NO_SANDBOX.to_string();
    if let Some(web) = web {
        place.push(' ');
        place.push_str(&web.note());
    }
    note.replace(NETWORK_MARK, &place)
}

/// What a turn that only reads is told.
pub(super) fn reads_only(open: bool) -> &'static str {
    if open {
        READS
    } else {
        READER_NOTE
    }
}

/// Who began the work, by who starts the turn and what set that off (`acting.rs`); none where Workroom itself goes on
/// with what was there: it sends a failed check back, or starts a cut turn again.
fn began_by(by: &str, principal: &str) -> Option<Began> {
    if by == "person" || principal == "person" {
        Some(Began::Person)
    } else if by == "workroom" && principal.is_empty() {
        None
    } else {
        Some(Began::ByItself)
    }
}

/// The address the agent's program finds the account's model server at: the bridge's for one that is reached through it,
/// and the server's own where there is no sandbox.
pub(super) fn server_at(server: &agent::server::ModelServer, open: bool) -> String {
    if server.bridged() && !open {
        fence::bwrap::SANDBOX_PROXY_URL.to_string()
    } else {
        server.base_url()
    }
}

/// `word` as one word of a shell's.
fn quoted(word: &str) -> String {
    format!("'{}'", word.replace('\'', "'\\''"))
}

impl TurnCtx {
    /// What the turn's agent is told, with the folders shared with it named where it finds them.
    pub(super) fn words(&self, text: &str) -> String {
        self.open
            .as_ref()
            .map_or_else(|| text.to_string(), |open| open.words(text))
    }
}

impl Engine {
    /// What may run with no sandbox now: the settings' word, held to the organizations of this computer.
    fn sandbox_off(&self) -> SandboxOff {
        let off = match test_hook!("WORKROOM_TEST_SANDBOX_OFF") {
            Some(when) => SandboxOff::of(Some(&when), Some("off"), []),
            None => self.agents().sandbox_off.clone(),
        };
        match crate::orgs::root() {
            Some(root) if off.switched_on() => off.held_to(crate::orgs::sandbox_off_cap(&root)),
            _ => off,
        }
    }

    /// How the agent of a task runs.
    pub(super) fn agent_runs(&self, task_id: i64, agent: &AgentEntry, began: Began) -> R<Runs> {
        let project = self.project(self.task(task_id)?.project_id)?;
        Ok(match self.sandbox_off().answer(project.folder(), began) {
            Runs::Open if agent.server.as_ref().is_some_and(|s| s.key.is_some()) => {
                Runs::Held(Held::Key)
            }
            how => how,
        })
    }

    /// Who began the work that a turn of the session, started by `by` now, does. Where Workroom goes on with what was
    /// there, it is whoever began the turns before it; where nobody is known to have, nobody was there.
    pub(super) fn began(&self, sid: i64, by: &str) -> Began {
        let principal = acting::acting_for().unwrap_or_default();
        began_by(by, &principal)
            .or_else(|| {
                let before = self.db(|c| {
                    db::one(
                        c,
                        "SELECT by, principal FROM turns WHERE session_id = ?1 AND NOT (by = 'workroom' AND principal = '') \
                         ORDER BY id DESC LIMIT 1",
                        params![sid],
                    )
                });
                let before = before.ok().flatten()?;
                began_by(before["by"].as_str()?, before["principal"].as_str()?)
            })
            .unwrap_or(Began::ByItself)
    }

    /// The session with no sandbox, with Workroom's folder for it made anew: a link to each of the folders shared with
    /// its agent (`binds`), and Claude Code's settings.
    pub(super) fn open_session(
        &self,
        sid: i64,
        began: Began,
        agent: &AgentEntry,
    ) -> Result<Open, String> {
        let open = Open {
            began,
            dir: self.home.join("open").join(format!("s{sid}")),
        };
        self.forget_open(sid);
        for dir in [open.programs(), open.shared()] {
            crate::fsutil::private_dir(&dir)?;
        }
        for (folder, at) in &agent.extra_ro {
            // One name below it, as Workroom's own are.
            let name = Path::new(at).strip_prefix(shares::SHARE_ROOT);
            if let Some(name) = name.ok().filter(|n| n.components().count() == 1) {
                std::os::unix::fs::symlink(folder, open.shared().join(name))
                    .map_err(|e| format!("cannot make a link to {folder}: {e}"))?;
            }
        }
        let settings = format!("{:#}\n", wall::open_settings(agent.login_file.as_deref()));
        std::fs::write(open.claude_settings(), settings)
            .map_err(|e| format!("cannot write {}: {e}", open.claude_settings().display()))?;
        Ok(open)
    }

    /// Workroom's folder for a session with no sandbox goes with it. The links in it are removed, never what they lead to.
    pub(super) fn forget_open(&self, sid: i64) {
        let _ = std::fs::remove_dir_all(self.home.join("open").join(format!("s{sid}")));
    }

    /// Workroom's tools as programs for a session with no sandbox: the same two the sandbox shows, each a script that
    /// starts `program` with the session's own socket.
    pub(super) fn open_programs(
        &self,
        open: &Open,
        program: &str,
        sock: &Path,
    ) -> Result<(), String> {
        use std::os::unix::fs::PermissionsExt;
        for (name, word) in [
            ("run-check", crate::RUN_CHECK_AT),
            ("workroom-tools", crate::TOOLS_AT),
        ] {
            let file = open.programs().join(name);
            let script = format!(
                "#!/bin/sh\nexec {} {word} {} \"$@\"\n",
                quoted(program),
                quoted(&sock.to_string_lossy())
            );
            std::fs::write(&file, script)
                .and_then(|()| {
                    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700))
                })
                .map_err(|e| format!("cannot write {}: {e}", file.display()))?;
        }
        Ok(())
    }

    /// Stop the turns that run with no sandbox where the settings, or an organization, no longer let them: the choice is
    /// asked for before each turn, and this holds it for those under way.
    pub(super) fn open_tick(&self) {
        let lives: Vec<Arc<Live>> = lock(&self.live).values().cloned().collect();
        for live in lives {
            let (Some(open), task_id) = (&live.open, live.task_id) else {
                continue;
            };
            if lock(&live.turn).is_none() || lock(&live.ended_for).is_some() {
                continue;
            }
            let runs = self
                .agent_in_turn(task_id, &live)
                .and_then(|agent| self.agent_runs(task_id, &agent, open.began));
            let why = match runs {
                Ok(Runs::Open) | Err(_) => continue,
                Ok(Runs::Held(why)) => why.why(),
                Ok(Runs::Sandboxed) => "its project's agents run in a sandbox again",
            };
            *lock(&live.ended_for) = Some(format!(
                "Workroom stopped the agent, which ran with no sandbox: {why}. Its work so far is kept. Send a message to \
                 go on, in a sandbox"
            ));
            turn::end_at_once(&live);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_persons_own_start_is_a_persons() {
        for (by, principal, began) in [
            ("person", "", Some(Began::Person)),
            ("person", "message:3", Some(Began::Person)),
            ("workflow:o/w", "person", Some(Began::Person)),
            ("room:2", "person", Some(Began::Person)),
            ("workroom", "", None),
            ("workroom", "message:3", Some(Began::ByItself)),
            ("workflow:o/w", "schedule:o/w", Some(Began::ByItself)),
            ("workflow:o/w", "", Some(Began::ByItself)),
            ("", "", Some(Began::ByItself)),
        ] {
            assert_eq!(began_by(by, principal), began, "{by} for {principal}");
        }
    }

    #[test]
    fn an_agent_with_no_sandbox_is_not_told_of_one() {
        let told = ToldNetwork {
            reaches: vec!["api.example.com:443".into()],
            alone: vec![],
            opened: vec![],
            commands_closed: true,
        };
        for note in [AUTHOR_NOTE, AUTHOR_NOTE_ACP] {
            let held = where_it_runs(note, false, &told, None);
            assert_eq!(held, with_network(note, &told, None));
            let open = where_it_runs(note, true, &told, None);
            assert!(open.contains("No sandbox holds you"), "{open}");
            for not in [
                "in a sandbox",
                "network is closed",
                "api.example.com",
                NETWORK_MARK,
            ] {
                assert!(!open.contains(not), "{not}: {open}");
            }
        }
        assert_eq!(reads_only(false), READER_NOTE);
        assert!(!reads_only(true).contains("read-only"));
    }

    #[test]
    fn shared_folders_are_named_where_they_are() {
        let open = Open {
            began: Began::Person,
            dir: "/data/open/s4".into(),
        };
        assert_eq!(
            open.words("- /opt/ref/notes: the notes, not /opt/reference"),
            "- /data/open/s4/ref/notes: the notes, not /opt/reference"
        );
    }

    #[test]
    fn a_path_is_one_word_of_the_shells() {
        assert_eq!(quoted("/a b/it's"), r"'/a b/it'\''s'");
    }
}
