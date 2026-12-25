//! Quick chats: a conversation with an agent that needs no project of the person's.
//!
//! A quick chat is a task of a project Workroom keeps for itself (`kind` `chats`): a repository in Workroom's own
//! folder (`HOME/chats`), made on the first chat, with one empty commit on `main`. So a chat runs as every task runs,
//! in the same sandbox, behind the same proxy and the same rules, on a scratch folder of its own (the chat's worktree)
//! that starts empty. Its files are committed after each turn as a task's are, so the person can read what it wrote.
//! A chat has no base branch the person cares about: it is never checked, brought up to date or merged.
//! When a chat turns out to be work for a project, the person carries it into a new task there: the task's prompt
//! holds what was said in the chat, and the chat keeps a note of where it went.

use super::*;

pub(super) use crate::rows::CHATS;

/// How much of a chat a task carried from it is given, and how much of each message.
const MAX_CARRY: usize = 16_000;
const MAX_CARRY_MESSAGE: usize = 3_000;

/// Held by the one that makes the quick chats' project, the first time one is asked for.
static MAKING_CHATS: Mutex<()> = Mutex::new(());

/// What the agent of a chat is told besides the usual note.
pub(super) const CHAT_NOTE: &str = "This is a quick chat, not a task on one of the person's projects. Your working \
folder is a scratch folder of this chat's own, which started empty: there is no project to read. Answer what the person \
asks in your reply. Write files only when they ask for them or when a file is the answer (a script, a draft); they can \
open, save and put into a project every file you leave in the folder, from this chat's Files.";

/// What the agent of a team chat is told instead. Which of the person's folders it can read changes from one answer to the
/// next, so that is said with each turn (`room_project.rs`).
const ROOM_NOTE: &str = "You are one of the agents of a team chat, not on a task of one of the person's projects. Your \
working folder is yours, and each time you are asked in the team chat it gets the team's newest files first: what \
whoever answered before you left there. What you write is the team's once you have answered there, and the next one goes on from \
it. It started empty. Answer in your reply. Write files only when the person asks for \
them or when a file is the answer (a plan, a draft, a table), and name each one in your reply as it is called in the \
folder. The person sees the team's files beside the team chat, where they open them, save them and put them into a \
project; never ask them to copy a file out of your folder by hand. A file whose name begins with a dot, or that agent \
programs read as instructions or settings (AGENTS.md, CLAUDE.md), stays with you and is not handed on.";

/// One message of what was said in a chat.
enum Said {
    Me(String),
    Agent(String),
    /// A question the agent asked on a card, and the person's answer. The two are cut and left out together: an answer
    /// says nothing without its question.
    Answered(String, String),
}

impl Said {
    /// As the new task's prompt has it.
    fn words(&self) -> String {
        let cut = |who: &str, text: &str| clip(&format!("{who}: {text}"), MAX_CARRY_MESSAGE);
        match self {
            Said::Me(text) => cut("Me", text),
            Said::Agent(text) => cut("Agent", text),
            Said::Answered(question, answer) => {
                format!("{}\n\n{}", cut("Agent", question), cut("Me", answer))
            }
        }
    }
}

impl Engine {
    /// The project that holds the quick chats, made the first time: Workroom's own repository in `HOME/chats`.
    pub(super) fn chats_project(&self) -> R<i64> {
        let found = || {
            let row = self.db(|c| {
                db::one(
                    c,
                    "SELECT id FROM projects WHERE kind = ?1 ORDER BY id LIMIT 1",
                    params![CHATS],
                )
            })?;
            Ok::<_, Refusal>(row.map(|row| row["id"].as_i64().unwrap_or(0)))
        };
        if let Some(id) = found()? {
            return Ok(id);
        }
        // One at a time makes it. Two that came at once both found none, and git refused the second a folder that the
        // first was making a repository just then: so whoever waited here looks again.
        let _one = lock(&MAKING_CHATS);
        if let Some(id) = found()? {
            return Ok(id);
        }
        let dir = self.home.join("chats");
        crate::fsutil::private_dir(&dir).map_err(|e| no(500, e))?;
        let repo = match worktree::inspect(&dir) {
            Ok(r) => r,
            Err(_) => worktree::start_tracking(&dir, "Quick chats start here").map_err(|e| {
                no(
                    500,
                    format!("the folder for quick chats could not be made: {e}"),
                )
            })?,
        };
        let shown = dir.to_string_lossy().into_owned();
        let id = self.db(|c| {
            // A project row for the same folder (an earlier build's, or one the person added by hand) becomes it.
            if let Some(row) = project_folder::at(c, &shown)? {
                let id = row["id"].as_i64().unwrap_or(0);
                db::exec(
                    c,
                    "UPDATE projects SET kind = ?1 WHERE id = ?2",
                    params![CHATS, id],
                )?;
                return Ok(id);
            }
            let new = project_folder::New {
                name: "Quick chats",
                folder: &shown,
                base_branch: &repo.branch,
                history: "",
                kind: CHATS,
            };
            project_folder::add(c, &new)
        })?;
        self.happened(
            "workroom",
            "chats.make",
            &format!("project/{id}"),
            json!({"path": shown, "base_branch": repo.branch, "head": repo.head}),
        );
        Ok(id)
    }

    /// The chat note, after a blank line, for a chat's agent; nothing for a task's.
    pub(super) fn chat_note(&self, task_id: i64) -> String {
        // A project's coordinator is told what it is instead (`leads.rs`).
        if let Some(note) = self.lead_note(task_id) {
            format!("\n\n{note}")
        } else if self.in_a_team(task_id) {
            format!("\n\n{ROOM_NOTE}")
        } else if self.is_chat(task_id) {
            format!("\n\n{CHAT_NOTE}")
        } else {
            String::new()
        }
    }

    /// Start a quick chat: the prompt, and the same choices a task has (model, thinking level, file edits, and any
    /// other the task's body takes). Its title is the first words of the prompt, unless one is given.
    pub fn create_chat(self: &Arc<Self>, body: &Value) -> R<Value> {
        self.require_consent()?;
        let prompt = body["prompt"].as_str().unwrap_or("").trim().to_string();
        if prompt.is_empty() {
            return Err(no(400, "say what you want to ask the agent"));
        }
        let given = body["title"].as_str().unwrap_or("").trim();
        let title = if given.is_empty() {
            subject_line(&prompt, 60)
        } else {
            given.to_string()
        };
        let mut body = body.clone();
        body["project_id"] = json!(self.chats_project()?);
        body["title"] = json!(title);
        body["prompt"] = json!(prompt);
        body["chat"] = json!(true);
        body["from_chat"] = Value::Null;
        let task = self.create_task(&body)?;
        let id = task["id"].as_i64().unwrap_or(0);
        // A chat that could not start stays, with Start on it and the reason in its note, as a task does.
        let _ = self.start_task(id);
        self.row("tasks", id)
    }

    /// What a new task carried from a chat starts with: the chat's title, and a prompt that holds what was said in it,
    /// the newest kept when it is long. The person reads it and adds to it before the task is made.
    pub fn carry_chat(&self, task_id: i64) -> R<Value> {
        if !self.is_chat(task_id) {
            return Err(no(400, "only a quick chat is carried into a task"));
        }
        let task = self.task(task_id)?;
        let (kept, whole) = self.newest_said(task_id, None)?;
        let mut prompt = format!(
            "This task carries on from a quick chat, \"{}\". What was said there:\n\n",
            task.title
        );
        if !whole {
            prompt.push_str("(the start of the chat is left out)\n\n");
        }
        for m in kept {
            prompt.push_str(&m);
            prompt.push_str("\n\n");
        }
        prompt.push_str("What to do now, in this project:\n");
        // The agent the chat ran as: the task carries on with it where its project offers it. So does the named agent the
        // chat was held with, unless the chat was moved to another account since.
        let kind = self.agent_id(task_id);
        let org = if task.org.is_empty() {
            crate::orgs::DEFAULT
        } else {
            &task.org
        };
        let named = agents_page::named_agent(org, &task.named_agent)
            .ok()
            .filter(|a| a.runs_as() == kind)
            .map(|a| a.id);
        Ok(json!({"title": task.title, "prompt": prompt, "kind": kind, "agent": named}))
    }

    /// What was said in a task's conversation, as text for an agent that has not read it: the newest messages, as many
    /// as [`MAX_CARRY`] holds, in their order; and whether that is all of them. `before`: only what was said before that
    /// event of the conversation.
    pub(super) fn newest_said(&self, task_id: i64, before: Option<i64>) -> R<(Vec<String>, bool)> {
        let events = self.db(|c| {
            db::rows(
                c,
                "SELECT e.kind, e.data FROM events e LEFT JOIN sessions s ON s.id = e.session_id \
                 WHERE e.task_id = ?1 AND e.kind IN ('prompt', 'say', 'ask', 'answer') AND (s.role IS NULL OR s.role = 'author') \
                 AND (?2 IS NULL OR e.id < ?2) ORDER BY e.id",
                params![task_id, before],
            )
        })?;
        let mut said: Vec<Said> = Vec::new();
        // The questions of each card, in the order they were asked: answers are kept by the question's words, in no order.
        let mut asked: HashMap<String, Vec<String>> = HashMap::new();
        for e in &events {
            let data: Value = e["data"]
                .as_str()
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or(Value::Null);
            let card = data["permission_id"].to_string();
            if e["kind"] == "ask" {
                let questions = data["input"]["questions"].as_array().into_iter().flatten();
                let words = questions.filter_map(|q| q["question"].as_str().map(str::to_string));
                asked.insert(card, words.collect());
                continue;
            }
            // A question on a card and what the person answered to it. One they did not answer has no answers.
            if e["kind"] == "answer" {
                let mut answers: Vec<_> =
                    data["answers"].as_object().into_iter().flatten().collect();
                let order = asked.get(&card).map_or(&[][..], Vec::as_slice);
                answers.sort_by_key(|(q, _)| {
                    order.iter().position(|o| o == *q).unwrap_or(order.len())
                });
                for (question, answer) in answers {
                    said.push(Said::Answered(
                        question.trim().to_string(),
                        answer.as_str().unwrap_or("").trim().to_string(),
                    ));
                }
                continue;
            }
            let text = marked_words::said_with_marks(&data);
            if text.is_empty() {
                continue;
            }
            // An agent's reply comes in parts (text between its tool calls): the parts of one reply are one message.
            match said.last_mut() {
                _ if e["kind"] == "prompt" => said.push(Said::Me(text)),
                Some(Said::Agent(reply)) => {
                    reply.push_str("\n\n");
                    reply.push_str(&text);
                }
                _ => said.push(Said::Agent(text)),
            }
        }
        let said: Vec<String> = said.iter().map(Said::words).collect();
        let all = said.len();
        let mut kept: Vec<String> = Vec::new();
        let mut size = 0;
        for m in said.into_iter().rev() {
            if size + m.len() > MAX_CARRY && !kept.is_empty() {
                break;
            }
            size += m.len();
            kept.push(m);
        }
        kept.reverse();
        let whole = kept.len() == all;
        Ok((kept, whole))
    }

    /// A task was made from a chat: the chat says where it went, and so does the record.
    pub(super) fn carried_from_chat(&self, chat_id: i64, task: &Value) {
        let project = self
            .project(task["project_id"].as_i64().unwrap_or(0))
            .map(|p| p.name)
            .unwrap_or_default();
        self.note(
            chat_id,
            "person",
            "chat.carry",
            json!({"task": task["id"], "project": task["project_id"]}),
        );
        self.emit(
            chat_id,
            0,
            "note",
            json!({"text": format!("Carried into the task \"{}\" on {project}.", task["title"].as_str().unwrap_or("")),
                "task": task["id"]}),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_the_person_answered_goes_along_and_one_they_did_not_does_not() {
        let dir = testdir::TestDir::new("wr", "carry-answers");
        let e = crate::engine::tests::engine_in(&dir, "");
        let project = e.chats_project().map_err(|e| e.text).unwrap();
        let chat = e
            .db(|c| {
                db::insert(
                    c,
                    "INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (?1, 'Offer', 'p', 'idle', 1)",
                    params![project],
                )
            })
            .unwrap();
        let question =
            |q: &str| json!({"question": true, "input": {"questions": [{"question": q}]}});
        let two = json!([{"question": "Who is it for?"}, {"question": "By when?"}]);
        for (kind, data) in [
            ("prompt", json!({"text": "Write the offer"})),
            ("say", json!({"text": "First, what I found. ".repeat(200)})),
            ("ask", question("What does it cost?")),
            (
                "answer",
                json!({"decision": "allow", "answers": {"What does it cost?": "$24, until Sunday"}}),
            ),
            (
                "answer",
                json!({"decision": "allow", "answers": {}, "tool": "Bash"}),
            ),
            (
                "ask",
                json!({"question": true, "permission_id": 7, "input": {"questions": two}}),
            ),
            (
                "answer",
                json!({"decision": "allow", "permission_id": 7, "answers": {"By when?": "Friday", "Who is it for?": "Shops"}}),
            ),
            ("ask", question("Which colour?")),
            ("answer", json!({"decision": "deny", "message": "No"})),
            ("say", json!({"text": "It is in offer.txt."})),
        ] {
            e.emit(chat, 0, kind, data);
        }
        let prompt = e.carry_chat(chat).map_err(|e| e.text).unwrap()["prompt"].clone();
        // The question stands whole, however much its agent said before it.
        let said = "not shown)\n\nAgent: What does it cost?\n\nMe: $24, until Sunday\n\n\
                    Agent: Who is it for?\n\nMe: Shops\n\nAgent: By when?\n\nMe: Friday\n\n\
                    Agent: It is in offer.txt.\n\nWhat to do now";
        assert!(prompt.as_str().unwrap().contains(said), "{prompt}");
    }

    #[test]
    fn first_quick_chats_begun_at_the_same_moment_all_get_the_one_project() {
        let dir = testdir::TestDir::new("wr", "first-chats");
        let engine = crate::engine::tests::engine_in(&dir, "");
        let together = Arc::new(std::sync::Barrier::new(8));
        let asking: Vec<_> = (0..8)
            .map(|_| {
                let (engine, together) = (engine.clone(), together.clone());
                std::thread::spawn(move || {
                    together.wait();
                    engine.chats_project().map_err(|e| e.text)
                })
            })
            .collect();
        let got: Vec<_> = asking.into_iter().map(|t| t.join().unwrap()).collect();
        assert!(got[0].is_ok(), "{got:?}");
        assert!(got.iter().all(|g| *g == got[0]), "{got:?}");
        let projects =
            engine.db(|c| db::rows(c, "SELECT id FROM projects WHERE kind = ?1", params![CHATS]));
        assert_eq!(projects.map(|p| p.len()).map_err(|e| e.text), Ok(1));
        // Made once: a second maker that got through would have left a second commit.
        let commits = std::process::Command::new("git")
            .args(["rev-list", "--count", "HEAD"])
            .current_dir(engine.home.join("chats"))
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&commits.stdout).trim(), "1");
    }
}
