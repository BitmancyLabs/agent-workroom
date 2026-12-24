//! Agents with no sandbox, where the person chose that (`settings::sandbox_off`).
//!
//! Whether a turn runs so is asked before each one (`how_runs.rs`). [`Engine::live_for`] makes the session as it makes any other, and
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

use super::how_runs::NoSandbox;
use super::*;

/// A session with no sandbox: by what right, and Workroom's folder for it.
#[derive(Debug, Clone)]
pub(super) struct Open {
    pub by: NoSandbox,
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
ended with your turn. The project's setup and check, and what you run with run_check, run the same way: where you are \
told of a sandbox of theirs, or that they have no network, there is none.";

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

/// What follows the note of where it runs, for the agent of a turn that does not change the work. One that tries things
/// always has a sandbox.
pub(super) fn may_do(access: Access, open: bool) -> String {
    match access {
        Access::Writes => String::new(),
        Access::Reads => reads_only(open).to_string(),
        Access::Tries => format!("\n\n{}", access::TOLD_TRIES),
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
    /// The session with no sandbox, with Workroom's folder for it made anew: a link to each of the folders shared with
    /// its agent (`binds`), and Claude Code's settings.
    pub(super) fn open_session(
        &self,
        sid: i64,
        by: NoSandbox,
        agent: &AgentEntry,
    ) -> Result<Open, String> {
        let open = Open {
            by,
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
            let Some(open) = &live.open else {
                continue;
            };
            if lock(&live.turn).is_none() || lock(&live.ended_for).is_some() {
                continue;
            }
            let Some(why) = self.no_longer(&open.by) else {
                continue;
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
            by: NoSandbox {
                task_id: 1,
                began: crate::settings::sandbox_off::Began::Person,
            },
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
