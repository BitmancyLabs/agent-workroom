//! What every agent can already do with Workroom's own tools, for the Tools page: `GET /api/abilities`.
//!
//! One row for each ability, not for each call, in words for a person who knows nothing of calls; and how it stands as
//! this computer is set: on, asks first, off, or only for some. It only reads. What an agent is really given is
//! decided where the tools are handed out ([`super::mcp_server::Given`]); the tests here hold the rows to that, so a
//! tool with no row, and a row with a tool that is gone, both fail.

use super::web::{own_tools_of, Own};
use super::*;
use crate::settings::{setting, MESSAGES_REACH, SESSIONS_REACH, WEB_SEARCH};
use agent::rules::Answer;

const OTHER_TOOLS: &str = "rules.other_tools";
const EDITS: &str = "rules.edits";

/// What the settings of this computer say that a row goes by.
struct Set {
    messages: bool,
    sessions: bool,
    /// Where Workroom's web searches go, in words; none when they go nowhere.
    searches: Option<String>,
    others: Answer,
    /// The rule for changing files.
    edits: Answer,
    /// An agent offered here has a web search of its own (Claude Code at Anthropic's service).
    own_search: bool,
    /// The programs offered here whose calls of Workroom's tools go by the rule for other tools, in words.
    ruled: Vec<&'static str>,
}

/// How an ability stands: the word the page colours it by, and what it says.
type Stands = (&'static str, &'static str);
const ON: Stands = ("on", "On");
const ASKS: Stands = ("ask", "Asks you first");
const OFF: Stands = ("off", "Off");
const NOT_IN_CHATS: Stands = ("on", "On, not in quick chats");

struct Ability {
    id: &'static str,
    name: &'static str,
    /// What it is, in the few words the closed row has room for.
    short: &'static str,
    about: &'static str,
    stands: Stands,
    /// Where agents differ, or why it is off; empty for nothing to say.
    differs: String,
    /// The settings that decide it.
    settings: &'static [&'static str],
    /// The calls it is made of: each one's own name, and what it does.
    calls: &'static [(&'static str, &'static str)],
}

/// The web's calls, Claude Code's own search among them, go by the rule for other tools; what makes a file by the one
/// for changing files.
fn by_rule(rule: Answer) -> Stands {
    match rule {
        Answer::Allow => ON,
        Answer::Ask => ASKS,
        Answer::Deny => OFF,
    }
}

const REFUSED: &str = "Your rule for other tools refuses it.";
const NOT_LEADS: &str = "A project's coordinator does not have this.";

fn abilities(set: &Set) -> Vec<Ability> {
    let refused = set.others == Answer::Deny;
    let search = match (&set.searches, set.others) {
        (None, _) if !set.own_search => OFF,
        (None, Answer::Ask) => ("some", "Only Claude Code, asks you first"),
        (None, Answer::Allow) => ("some", "Only Claude Code"),
        (_, rule) => by_rule(rule),
    };
    let searches = match &set.searches {
        _ if refused => REFUSED.to_string(),
        Some(to) => format!(
            "Claude Code with an Anthropic account uses its own search. Other agents' searches go to {to}."
        ),
        None => "Only Claude Code with an Anthropic account can search, with its own search: other agents' searches \
                 are off."
            .to_string(),
    };
    vec![
        Ability {
            id: "search",
            name: "Search the web",
            short: "Finds pages and what they say",
            about: "Look something up and get the titles, addresses and extracts of what was found.",
            stands: search,
            differs: searches,
            settings: &[WEB_SEARCH, OTHER_TOOLS],
            calls: &[("web_search", "Search the web")],
        },
        Ability {
            id: "page",
            name: "Read a web page",
            short: "Reads the text of one address",
            about: "Get the text of one public web page.",
            stands: by_rule(set.others),
            differs: if refused { REFUSED.into() } else { String::new() },
            settings: &[OTHER_TOOLS],
            calls: &[("read_web_page", "Read one web page")],
        },
        Ability {
            id: "question",
            name: "Ask you a question",
            short: "Waits for your answer, then goes on",
            about: "Ask when it needs a decision from you, and wait for your answer.",
            stands: ON,
            differs: "Claude Code asks with its own question tool.".into(),
            settings: &[],
            calls: &[("ask_user", "Ask you a question")],
        },
        Ability {
            id: "messages",
            name: "Message other agents",
            short: "Asks or tells the agent of another task",
            about: "Tell or ask the agent of another task something, and read what others sent.",
            stands: if set.messages { NOT_IN_CHATS } else { OFF },
            differs: String::new(),
            settings: &[MESSAGES_REACH],
            calls: &[
                ("list_peers", "See which agents it can message"),
                ("send_message", "Send a message"),
                ("read_messages", "Read the messages sent to it"),
                ("wait_for", "Wait for an answer"),
            ],
        },
        Ability {
            id: "conversations",
            name: "Look at earlier conversations",
            short: "Sees what was said and done before",
            about: "Read what other tasks were asked, and what their agents said and did.",
            stands: if set.sessions { NOT_IN_CHATS } else { OFF },
            differs: if set.sessions { NOT_LEADS.into() } else { String::new() },
            settings: &[SESSIONS_REACH],
            calls: &[
                ("list_sessions", "List the conversations it may read"),
                ("read_session", "Read one of them"),
                ("search_sessions", "Search them for words"),
            ],
        },
        Ability {
            id: "notes",
            name: "Keep notes for the project",
            short: "What later tasks should know",
            about: "Write down what later tasks of the project should know, and read what earlier ones wrote.",
            stands: NOT_IN_CHATS,
            differs: String::new(),
            settings: &[],
            calls: &[
                ("memory_list", "List the notes"),
                ("memory_read", "Read a note"),
                ("memory_write", "Write a note"),
                ("memory_delete", "Delete a note"),
            ],
        },
        Ability {
            id: "files",
            name: "Use the project's files",
            short: "Reads what you added, saves finished work",
            about: "Read the files you added to the project, and save finished work there for you.",
            stands: NOT_IN_CHATS,
            differs: String::new(),
            settings: &[],
            calls: &[
                ("project_files", "List the project's files"),
                ("project_file_read", "Read one of them"),
                ("project_file_save", "Save a file to the project"),
            ],
        },
        Ability {
            id: "office_read",
            name: "Read Word and Excel files",
            short: "Opens them itself, without code",
            about: "Read what a Word document or an Excel workbook says, in its own work and in folders you share with it.",
            stands: ON,
            differs: String::new(),
            settings: &[],
            calls: &[("read_office_file", "Read a Word document or an Excel workbook")],
        },
        Ability {
            id: "office",
            name: "Make Word and Excel files",
            short: "Writes them itself, without code",
            about: "Turn its text into a Word document, or its tables and sums into an Excel workbook, without writing code.",
            stands: by_rule(set.edits),
            differs: if set.edits == Answer::Deny {
                "Your rule for changing files refuses it.".into()
            } else {
                String::new()
            },
            settings: &[EDITS],
            calls: &[
                ("make_word_file", "Make a Word document"),
                ("make_excel_file", "Make an Excel workbook"),
            ],
        },
        Ability {
            id: "check",
            name: "Run the project's check",
            short: "Tests its own work before it is done",
            about: "Test its own work with the check you gave the project, before it says it is done.",
            stands: ("on", "On, in projects with a check"),
            differs: format!("{NOT_LEADS} The check is set in each project's own settings."),
            settings: &[],
            calls: &[
                ("run_check", "Run the check, or a part of it"),
                ("wait_for", "Wait for its result"),
            ],
        },
        Ability {
            id: "newest",
            name: "Bring in the project's newest version",
            short: "Takes in what other tasks finished",
            about: "Take what other tasks finished meanwhile into its own copy of the work.",
            stands: ("on", "On, in a project's tasks"),
            differs: String::new(),
            settings: &[],
            calls: &[("bring_in_newest", "Bring in the newest version")],
        },
        Ability {
            id: "pull_text",
            name: "Write what a pull request says",
            short: "A draft; you see it at Finish",
            about: "Draft the title and the text of the pull request that finished work goes into. You see both when you press Finish, and can change them.",
            stands: ("some", "Only where finished work goes online"),
            differs: "How finished work goes in is set in each project's own settings.".into(),
            settings: &[],
            calls: &[("pull_request_text", "Draft a pull request's title and text")],
        },
        Ability {
            id: "suggest",
            name: "Suggest a task",
            short: "You decide whether it starts",
            about: "Put work it found before you as a new task, which you start or dismiss.",
            stands: ON,
            differs: String::new(),
            settings: &[],
            calls: &[("propose_task", "Suggest a task")],
        },
        Ability {
            id: "learn",
            name: "Suggest notes and skills for itself",
            short: "What it learned; you approve each one",
            about: "Suggest a short note it should be told in later tasks, or a skill: a longer how-to that it opens when a task needs it. Nothing changes until you approve it.",
            stands: ("some", "Only your named agents"),
            differs: "What each agent may suggest is set on its page, under Agents.".into(),
            settings: &[],
            calls: &[
                ("suggest_note", "Suggest a note"),
                ("suggest_skill", "Suggest a skill"),
                ("read_skill", "Open one of its skills"),
                ("agent_notes", "See the notes and skills of its organization's agents"),
            ],
        },
        Ability {
            id: "folder",
            name: "Ask for a folder",
            short: "You pick the folder, and it is only read",
            about: "Ask to read a folder of yours that it cannot see; you pick the folder.",
            stands: ASKS,
            differs: String::new(),
            settings: &[],
            calls: &[("ask_for_folder", "Ask to read a folder")],
        },
        Ability {
            id: "coordinate",
            name: "Coordinate a project",
            short: "Starts tasks, or suggests them to you",
            about: "See how the project's tasks stand, start new ones or suggest them to you, and close its own that changed nothing. Where you let it start tasks, it also starts its own again when they stop, and sends them back when something is wrong.",
            stands: ("some", "Only a project's coordinator"),
            differs: "You turn a coordinator on in each project's own settings.".into(),
            settings: &[],
            calls: &[
                ("project_status", "See how the project's tasks stand"),
                ("task_summary", "Read one task's summary"),
                ("start_task", "Start a task, or suggest it"),
                ("restart_task", "Start a task it started again"),
                ("send_back_task", "Send a task it started back"),
                ("end_task", "Close a task it started that changed nothing"),
            ],
        },
    ]
}

/// Settings as the page leads to them: the key, its label, and the section it is in.
fn led_to(keys: &[&str]) -> Vec<Value> {
    keys.iter()
        .filter_map(|key| setting(key))
        .map(|s| json!({"key": s.key, "label": s.label, "section": s.section}))
        .collect()
}

/// What holds for all rows with some programs: their calls of Workroom's tools go by the rule for other tools, which
/// cannot tell them from another tool's (docs/messages.md).
fn ruled_note(set: &Set) -> Option<String> {
    let (last, first) = set.ruled.split_last()?;
    let who = if first.is_empty() {
        last.to_string()
    } else {
        format!("{} or {last}", first.join(", "))
    };
    match set.others {
        Answer::Allow => None,
        Answer::Ask => Some(format!(
            "With {who}, you may be asked before any of these, as your rule for other tools says."
        )),
        Answer::Deny => Some(format!(
            "With {who}, any of these may be refused, as your rule for other tools says."
        )),
    }
}

fn view(set: &Set) -> Value {
    let rows: Vec<Value> = abilities(set)
        .iter()
        .map(|a| {
            json!({
                "id": a.id, "name": a.name, "short": a.short, "about": a.about, "state": a.stands.0, "said": a.stands.1,
                "differs": a.differs, "settings": led_to(a.settings),
                "calls": a.calls.iter().map(|(name, words)| json!({"name": name, "words": words})).collect::<Vec<_>>(),
            })
        })
        .collect();
    json!({
        "abilities": rows,
        "note": ruled_note(set).map(|text| json!({"text": text, "settings": led_to(&[OTHER_TOOLS])})),
    })
}

impl Engine {
    /// `GET /api/abilities`: the rows, as this computer's settings are now.
    pub fn abilities_view(&self) -> Value {
        let here = self.agents();
        let offered = here.offered("");
        let mut ruled = Vec::new();
        for agent in &offered {
            let goes_by_it = matches!(
                agent.kind,
                AgentKind::Antigravity | AgentKind::Copilot | AgentKind::Hermes | AgentKind::Acp
            );
            if goes_by_it && !ruled.contains(&agent.kind.name()) {
                ruled.push(agent.kind.name());
            }
        }
        view(&Set {
            messages: here.messages_reach != "off",
            sessions: here.sessions_reach != "off",
            searches: here.searches.as_ref().map(|s| s.said()),
            others: here.every.rules.other_tools,
            edits: here.every.rules.edits,
            own_search: offered.iter().any(|a| own_tools_of(a) != Own::Nothing),
            ruled,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::mcp_server::Given;
    use super::super::web::WebTools;
    use super::*;
    use crate::web::Service;
    use std::collections::BTreeSet;

    fn set() -> Set {
        Set {
            messages: true,
            sessions: true,
            searches: Some(Service::Exa.said()),
            others: Answer::Ask,
            edits: Answer::Ask,
            own_search: true,
            ruled: Vec::new(),
        }
    }

    /// Everything Workroom hands to any agent. No `..`: a new kind of tool does not compile until it is given here.
    fn everything() -> Given {
        Given {
            messages: Some(true),
            across: true,
            reads: true,
            asks: true,
            server: true,
            newest: Some(("main".into(), false)),
            leads: Some(true),
            memory: true,
            files: true,
            check: Some(json!({"check_command": "make test"})),
            check_time: None,
            web: Some(WebTools {
                searches: Some(Service::Exa),
                own: Own::Nothing,
            }),
            suggests: Some(suggestions::May::Others),
            skills: Some(suggestions::May::Others),
            pull_text: Some(String::new()),
            services: false,
            wait_most: messages::MAX_WAIT,
        }
    }

    /// What an agent has in a quick chat: one with no question tool or search of its own, or Claude Code.
    fn in_a_chat(claude: bool) -> Given {
        Given {
            messages: None,
            across: false,
            reads: false,
            asks: !claude,
            newest: None,
            leads: None,
            memory: false,
            files: false,
            check: None,
            web: Some(WebTools {
                searches: (!claude).then_some(Service::Exa),
                own: if claude { Own::Search } else { Own::Nothing },
            }),
            suggests: None,
            skills: None,
            pull_text: None,
            ..everything()
        }
    }

    fn names(given: &Given) -> BTreeSet<String> {
        let name = |t: &Value| t["name"].as_str().unwrap().to_string();
        given.tools().iter().map(name).collect()
    }

    fn row(set: &Set, id: &str) -> Ability {
        abilities(set).into_iter().find(|a| a.id == id).unwrap()
    }

    #[test]
    fn every_tool_handed_to_agents_has_a_row_and_every_row_names_tools_that_are_there() {
        let shown: BTreeSet<String> = abilities(&set())
            .iter()
            .flat_map(|a| a.calls.iter().map(|(name, _)| name.to_string()))
            .collect();
        assert_eq!(
            shown,
            names(&everything()),
            "left: what the Tools page shows; right: what agents are handed"
        );
    }

    #[test]
    fn a_row_with_no_limit_is_one_every_agent_has_and_says_where_claude_code_has_its_own() {
        let (other, claude) = (names(&in_a_chat(false)), names(&in_a_chat(true)));
        for a in abilities(&set()) {
            let unlimited = [ON, ASKS].contains(&a.stands);
            for (call, _) in a.calls {
                assert_eq!(other.contains(*call), unlimited, "{call} in a quick chat");
                assert!(
                    !unlimited || claude.contains(*call) || a.differs.contains("Claude Code"),
                    "{call} is not Claude Code's, and the row does not say so"
                );
            }
        }
    }

    #[test]
    fn a_row_stands_as_the_settings_say() {
        let mut s = set();
        assert_eq!(row(&s, "search").stands, ASKS);
        assert!(row(&s, "search").differs.contains("Exa"));
        assert_eq!(row(&s, "messages").stands, NOT_IN_CHATS);
        s.messages = false;
        assert_eq!(row(&s, "messages").stands, OFF);
        assert_eq!(row(&s, "conversations").stands, NOT_IN_CHATS);
        s.sessions = false;
        assert_eq!(row(&s, "conversations").stands, OFF);
        // Searches off: Claude Code's own stays, where there is one.
        s.searches = None;
        assert_eq!(row(&s, "search").stands.0, "some");
        s.others = Answer::Allow;
        assert_eq!(row(&s, "search").stands.1, "Only Claude Code");
        assert_eq!(row(&s, "page").stands, ON);
        s.own_search = false;
        assert_eq!(row(&s, "search").stands, OFF);
        // The rule refuses both, Claude Code's own search too.
        s = set();
        s.others = Answer::Deny;
        for id in ["search", "page"] {
            let a = row(&s, id);
            assert_eq!((a.stands, a.differs.as_str()), (OFF, REFUSED), "{id}");
        }
        s.searches = None;
        assert_eq!(row(&s, "search").stands, OFF);
    }

    #[test]
    fn a_row_leads_to_settings_that_are_there_and_the_note_names_the_programs_it_is_about() {
        let mut s = set();
        for a in abilities(&s) {
            assert_eq!(led_to(a.settings).len(), a.settings.len(), "{}", a.id);
            assert!(a.short.len() <= 42, "{}: the row has one line for it", a.id);
        }
        assert!(view(&s)["note"].is_null());
        s.ruled = vec!["Antigravity CLI", "Hermes Agent"];
        let said = view(&s)["note"]["text"].to_string();
        assert!(said.contains("With Antigravity CLI or Hermes Agent, you may be asked"));
        s.others = Answer::Allow;
        assert!(view(&s)["note"].is_null());
    }
}
