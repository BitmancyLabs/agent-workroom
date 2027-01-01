//! Notices: what happened that the person may want to know about, kept until they clear it. The page shows them
//! behind the bell at the bottom of the left column, newest first, with a count of the unread ones.
//!
//! A notice is a pointer, not a decision: it never answers, moves or starts anything, and clearing one changes
//! nothing else. Each is written once (its `key` is unique), where the thing happens:
//!
//! - `asks`: an agent asks a permission or a question (one per request)
//! - `ready`: an item's turn ended and nothing more runs on it, so it waits for the person
//! - `failed`: an item's turn failed, its update waits for a choice between two versions, or GitHub refused what a project's settings have it asked (`ci_ask_went`)
//! - `interrupted`: an item's turn, or its workflow's command, was cut by a restart of Workroom (`recover.rs`)
//! - `held`: a message between agents is held for the person, or one to another project waits for their yes
//! - `budget`: a budget passed its warning mark (once per budget and period)
//! - `made`: a schedule or a webhook made an item
//! - `room`: a team chat's round ended (settled, stopped at its cap, or an agent could not answer)
//! - `news`: Workroom was updated, and what is new since the last start (`news.rs`)
//! - `sign_in`: an account's sign-in ends in 3 days, or in one (`sign_in_ends.rs`)
//!
//! Read and cleared are marks on the notice alone, but one that tells of what is settled since is read by itself
//! (`read_settled_notices`). The newest MAX_KEPT are kept.

use super::maker::{maker_of, Maker, ANSWER};
use super::placing::Place;
use super::*;

pub(super) const MAX_KEPT: i64 = 500;
const MAX_SHOWN: usize = 100;
pub(crate) const MAX_BODY: usize = 300;

/// One notice, as it is written.
pub(super) struct Notice<'a> {
    pub key: String,
    pub kind: &'a str,
    pub task_id: i64,
    pub room_id: i64,
    pub title: String,
    pub body: String,
}

/// How the keys begin of the notices that a piece of work given to several agents can be chosen from.
pub(super) fn choice_key(try_id: i64) -> String {
    format!("choose-{try_id}-")
}

/// In the key of every notice that tells of a choice between two versions of a file, before the number of the ask.
const VERSIONS: &str = "-versions-";

/// How such a key ends. `ask`: the line of the conversation that asked, or 0 where the task's own copy asks nothing.
pub(super) fn of_versions(ask: i64) -> String {
    format!("{VERSIONS}{ask}")
}

fn choose_title(title: &str) -> String {
    format!("{title}: choose which version to keep")
}

impl Engine {
    /// Put a notice into the table, once for its key: its number, or 0 when it is there already.
    fn keep_notice(&self, n: &Notice) -> R<i64> {
        // What an agent asks is told as it asked it; what went wrong, of an attempt whose doer is hidden, with no name.
        let body = match n.kind {
            "asks" => n.body.clone(),
            _ if n.task_id == 0 => n.body.clone(),
            _ => self.said_of(n.task_id, &n.body),
        };
        self.put_notice(n, &body)
    }

    /// Write a notice, once for its key. A failure to write one is not the caller's: what it tells of is in the
    /// record and on the item already.
    pub(super) fn notice(&self, n: Notice) {
        let what = if n.body.trim().is_empty() {
            n.title.clone()
        } else {
            format!("{} ({})", n.title, clip(n.body.trim(), 300))
        };
        self.notice_told(n, &what);
    }

    /// The same, with words of its own (`lead`) for the project's coordinator.
    pub(super) fn notice_told(&self, n: Notice, lead: &str) {
        let made = self.keep_notice(&n);
        // Told already.
        if matches!(made, Ok(0)) {
            return;
        }
        // What a task of a project with a coordinator tells of is news for that coordinator too (`leads.rs`), also where
        // the notice itself could not be written.
        if n.task_id != 0 {
            self.lead_news(n.task_id, n.kind, lead);
            // Whose move a task is that somebody else drives is seen when all that follows its turn is known: the clock's
            // next look, some seconds from now, tells the person of it, or leaves it to its maker
            // (`tell_what_is_theirs`). Until then what was written stays out of the bell and has no time, so it is not
            // taken for a notice the person had, and keeps the same from being news to the coordinator twice.
            // So is one the person has put aside until later: only what is new on it is told (`later.rs`).
            let driven = || {
                self.row("tasks", n.task_id)
                    .is_ok_and(|t| maker_of(&t) != Maker::Person || t["later"] != "")
            };
            if matches!(n.kind, "ready" | "failed" | "interrupted") && driven() {
                if let Ok(id) = made {
                    self.mark_notice(id, "ts = 0, cleared_ts = ?1");
                }
                return;
            }
        }
        self.tell_of_notice(made, n.kind);
    }

    fn mark_notice(&self, id: i64, set: &str) {
        let _ = self.db(|c| {
            db::exec(
                c,
                &format!("UPDATE notices SET {set} WHERE id = ?2"),
                params![now(), id],
            )
        });
    }

    /// The notices put aside by [`Engine::notice`] that nothing was decided of yet: number, task and kind.
    pub(super) fn notices_put_aside(&self) -> Vec<(i64, i64, String)> {
        self.db(|c| {
            db::rows(
                c,
                "SELECT id, task_id, kind FROM notices WHERE ts = 0 AND read_ts = 0 ORDER BY id",
                [],
            )
        })
        .unwrap_or_default()
        .iter()
        .filter_map(|r| {
            let kind = r["kind"].as_str()?.to_string();
            Some((r["id"].as_i64()?, r["task_id"].as_i64()?, kind))
        })
        .collect()
    }

    /// Its task's maker has the next move, or nothing waits any more: the person is not told.
    pub(super) fn put_aside_for_good(&self, id: i64) {
        self.mark_notice(id, "read_ts = ?1");
    }

    /// Its task waits for the person: it is in the bell from now on.
    pub(super) fn tell_after_all(&self, id: i64, kind: &str) {
        self.mark_notice(id, "ts = ?1, cleared_ts = 0");
        self.tell_of_notice(Ok(id), kind);
    }

    /// Write a notice that is news to nobody but the person.
    pub(super) fn write_notice(&self, n: Notice) {
        let made = self.keep_notice(&n);
        self.tell_of_notice(made, n.kind);
    }

    /// What a notice of an item told of is settled: an ask answered, or cancelled when its turn ended (a Stop, a
    /// restart); an item that was ready, failed, cut or made, now merged, discarded or at work again. Its unread
    /// notices of those are marked read, so the bell does not count what waits for nobody. So are those the person put
    /// away by archiving the item; one that comes after that is news again. A message of it to another project that was
    /// decided is settled too, and one to it that was held, once it is let go or dropped. Called when the item's state
    /// changes, when an ask of it is answered (`emit`), when such a message is decided (`messages/crossing_person.rs`,
    /// `messages/person.rs`) and when it is archived.
    ///
    /// One that was put aside (`notice`) and never told of is settled the same way, and for good: the item works again,
    /// so its next rest has a notice of its own, and the old one would stand beside it as if it had just happened.
    pub(super) fn read_settled_notices(&self, task_id: i64) {
        let at = now();
        let marked = self.db(|c| {
            db::exec(
                c,
                "UPDATE notices SET read_ts = ?1 WHERE task_id = ?2 AND read_ts = 0 AND ts = 0 \
                 AND EXISTS (SELECT 1 FROM tasks t WHERE t.id = ?2 AND t.state IN ('merged', 'done', 'discarded', 'working'))",
                params![at, task_id],
            )?;
            db::exec(
                c,
                "UPDATE notices SET read_ts = ?1 WHERE task_id = ?2 AND read_ts = 0 AND cleared_ts = 0 AND ( \
                   (kind = 'asks' AND NOT EXISTS (SELECT 1 FROM permissions p WHERE p.task_id = ?2 AND p.state = 'pending' AND notices.key = 'ask-' || p.id)) \
                   OR (key LIKE 'cross-%' AND NOT EXISTS (SELECT 1 FROM crossings x WHERE x.from_task = ?2 AND x.state = 'open' AND notices.key = 'cross-' || x.id)) \
                   OR (key LIKE 'held-%' AND NOT EXISTS (SELECT 1 FROM messages m WHERE m.to_task = ?2 AND m.state = 'held' AND notices.key = 'held-' || m.id)) \
                   OR (kind IN ('ready', 'failed', 'interrupted', 'made') \
                       AND EXISTS (SELECT 1 FROM tasks t WHERE t.id = ?2 AND (t.state IN ('merged', 'done', 'discarded', 'working') OR t.archived_ts - t.archived_working >= notices.ts))))",
                params![at, task_id],
            )
        });
        if marked.is_ok_and(|n| n > 0) {
            self.emit(
                0,
                0,
                "notice",
                json!({"marked": "settled", "task_id": task_id}),
            );
        }
    }

    /// The title an item goes by in a notice: an attempt's says which it is.
    fn notice_title(&self, task_id: i64) -> String {
        let title = self
            .row("tasks", task_id)
            .ok()
            .and_then(|t| t["title"].as_str().map(str::to_string))
            .unwrap_or_else(|| format!("Item {task_id}"));
        self.title_with_attempt(task_id, &title)
    }

    /// An attempt's start was refused, by a budget for example, while the others may go on. A task of its own has no
    /// notice for that: whoever pressed Start reads it there.
    pub(super) fn notice_not_started(&self, task_id: i64, why: &str) {
        if !self.is_unkept_attempt(task_id) {
            return;
        }
        self.notice(Notice {
            key: format!("not-started-{task_id}-{}", now()),
            kind: "failed",
            task_id,
            room_id: 0,
            title: format!("{}: it could not start", self.notice_title(task_id)),
            body: why.to_string(),
        });
    }

    /// The page of the piece of work that a notice says can be chosen from; None for any other notice.
    fn chosen_on(&self, notice: &Value) -> Option<String> {
        let key = notice["key"].as_str()?.strip_prefix("choose-")?;
        let id = key.split('-').next()?.parse().ok()?;
        let project = self.row("tries", id).ok()?["project_id"].as_i64()?;
        Some(attempts::page_of(project, id))
    }

    /// The choice between the attempts at a piece of work is made: the bell does not ask for it any more.
    pub(super) fn read_choice_notices(&self, try_id: i64) {
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE notices SET read_ts = ?1 WHERE read_ts = 0 AND key LIKE ?2 || '%'",
                params![now(), choice_key(try_id)],
            )
        });
        self.emit(0, 0, "notice", json!({"marked": "settled"}));
    }

    /// An agent asks the person something: a permission, or a question.
    pub(super) fn notice_ask(&self, task_id: i64, permission: i64, tool: &str, what: &str) {
        let title = self.notice_title(task_id);
        let asks = if tool == rules::QUESTION_TOOL {
            "asks you a question".to_string()
        } else if tool == rules::PLAN_TOOL {
            "wants to start work on its plan".to_string()
        } else {
            format!("asks to use {tool}")
        };
        self.notice(Notice {
            key: format!("ask-{permission}"),
            kind: "asks",
            task_id,
            room_id: 0,
            title: format!("{title} {asks}"),
            body: local_paths(&self.home, what),
        });
    }

    /// A turn has ended and everything that follows it has run: when nothing more runs on the item, it waits for
    /// the person, or its turn failed. A turn the person stopped tells them nothing new; a team chat's agent tells
    /// of its room instead (`room_round_ended`).
    pub(super) fn notice_after_turn(&self, task_id: i64, turn_id: i64, said: &str) {
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        if task["room"].as_str().is_some_and(|r| !r.is_empty()) {
            return;
        }
        if self.goes_on_by_itself(task_id) {
            // A step that waits for a check keeps nobody from choosing.
            self.notice_choice(&task, "");
            return;
        }
        let turn = self.turn(turn_id).ok();
        let title = self.title_with_attempt(task_id, task["title"].as_str().unwrap_or("An item"));
        match &turn {
            Some(turn) if turn.state == "failed" => {
                let waits = turn.outcome.starts_with(versions::WAITS);
                if waits && self.notice_choice(&task, "") {
                    return;
                }
                self.notice(Notice {
                    key: format!("failed-{turn_id}"),
                    kind: "failed",
                    task_id,
                    room_id: 0,
                    title: if waits {
                        choose_title(&title)
                    } else {
                        format!("{title}: the turn failed")
                    },
                    body: turn.outcome.clone(),
                });
                // An update that waited for this turn's end may have asked since.
                self.notice_choice(&task, "");
            }
            Some(turn) if turn.state == "done" => {
                self.notice_ready(&task, format!("ready-{turn_id}"), said)
            }
            _ => {
                self.notice_choice(&task, "");
            }
        }
    }

    /// What was to go on by itself after the turn `turn_id` was refused for good, which the bell says in place of that
    /// turn's end. That may have been done, and for one held for a restart it is the newest of any task, so the key has
    /// the task too.
    pub(super) fn notice_not_again(&self, task_id: i64, turn_id: i64, why: &str) {
        let in_room = self.in_a_team(task_id);
        if in_room || self.is_side(task_id) || self.goes_on_by_itself(task_id) {
            return;
        }
        self.notice(Notice {
            key: format!("not-again-{task_id}-{turn_id}"),
            kind: "failed",
            task_id,
            room_id: 0,
            title: format!("{}: its agent could not go on", self.notice_title(task_id)),
            body: format!("It could not be started again: {why}"),
        });
    }

    /// The last two times the update that a task at rest is in the middle of asked the person which version to keep,
    /// newest first: the number of each line of the conversation (`id`), and its `files`.
    pub(super) fn choice_asks(&self, task: &Value) -> Vec<Value> {
        let wt = Path::new(task["worktree"].as_str().unwrap_or(""));
        if TaskState::of(task) != Some(TaskState::Idle) {
            return Vec::new();
        }
        let Some(began) = worktree::merge_began(wt) else {
            return Vec::new();
        };
        let began = began
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        // An ask of an earlier update, which is over, is none of this one.
        self.db(|c| {
            db::rows(
                c,
                "SELECT id, json_extract(data, '$.ask_versions') AS files FROM events \
                 WHERE task_id = ?1 AND kind = 'note' AND ts >= ?2 AND json_valid(data) \
                 AND json_extract(data, '$.ask_versions') IS NOT NULL ORDER BY id DESC LIMIT 2",
                params![task["id"].as_i64().unwrap_or(0), began],
            )
        })
        .unwrap_or_default()
    }

    /// An update was asked for: where it left a choice between two versions with no turn, the bell tells of it now. While
    /// what follows a turn is not over, that turn's own notice does (`notice_after_turn`).
    pub(super) fn notice_choice_at_rest(&self, task_id: i64) {
        if lock(&self.following).contains_key(&task_id) {
            return;
        }
        if let Ok(task) = self.row("tasks", task_id) {
            self.notice_choice(&task, "");
        }
    }

    /// Whether a choice between two versions waits for the person in the task's copy. The bell has one notice of it,
    /// written here unless it is there already. Asked again for the same files, an unread one stands for that ask too.
    /// Not while a turn runs or waits in line, whose end tells, nor for the line of finished work, which says it itself.
    /// `ended`: the key of the turn's end or the wait's that brings the item to the person now, or empty. That is news
    /// again where what was told of the choice is read.
    fn notice_choice(&self, task: &Value, ended: &str) -> bool {
        let task_id = task["id"].as_i64().unwrap_or(0);
        let asks = self.choice_asks(task);
        let Some(ask) = asks.first() else {
            return false;
        };
        if !matches!(self.running_session(task_id), Ok(None))
            || self.in_line(task_id)
            || self.waits_for_command(task_id)
            || self.finish_combining(task_id)
        {
            return false;
        }
        let open = worktree::unsettled(Path::new(task["worktree"].as_str().unwrap_or("")));
        let open = open.unwrap_or_default();
        let files: Vec<&str> = open.iter().map(|c| c.file.as_str()).collect();
        if files.is_empty() {
            return false;
        }
        let of = |ask: &Value| of_versions(ask["id"].as_i64().unwrap_or(0));
        let its = of(ask);
        let told = self.db(|c| {
            if let Some(before) = asks.get(1).filter(|b| b["files"] == ask["files"]) {
                db::exec(
                    c,
                    "UPDATE notices SET key = replace(key, ?2, ?3) WHERE task_id = ?1 AND key LIKE '%' || ?2 \
                     AND read_ts = 0 AND (cleared_ts = 0 OR ts = 0)",
                    params![task_id, of(before), its],
                )?;
            }
            db::one(
                c,
                "SELECT id FROM notices WHERE task_id = ?1 AND key LIKE '%' || ?2 \
                 AND (?3 = '' OR (read_ts = 0 AND (cleared_ts = 0 OR ts = 0)))",
                params![task_id, its, ended],
            )
        });
        if !matches!(told, Ok(None)) {
            return true;
        }
        // One of other files asks for what is no longer so.
        self.read_version_notices(task_id);
        self.notice(Notice {
            key: match ended {
                "" => format!("choice-{task_id}{its}"),
                _ => format!("{ended}{its}"),
            },
            kind: "failed",
            task_id,
            room_id: 0,
            title: choose_title(&self.notice_title(task_id)),
            body: format!("{}: {}", versions::WAITS, glance::listed(&files)),
        });
        true
    }

    /// The choice between two versions in the task is made: no notice of it is unread any more, whoever wrote it.
    pub(super) fn read_version_notices(&self, task_id: i64) {
        let marked = self.db(|c| {
            db::exec(
                c,
                "UPDATE notices SET read_ts = ?1 WHERE task_id = ?2 AND read_ts = 0 AND key LIKE '%' || ?3 || '%'",
                params![now(), task_id, VERSIONS],
            )
        });
        if marked.is_ok_and(|n| n > 0) {
            let told = json!({"marked": "settled", "task_id": task_id});
            self.emit(0, 0, "notice", told);
        }
    }

    /// The item is at rest and waits for the person, who is told once for each `key`. An attempt waits for the others
    /// first: that the person can choose is told once for all of them (`tell_of_choices`).
    pub(super) fn notice_ready(&self, task: &Value, key: String, said: &str) {
        let task_id = task["id"].as_i64().unwrap_or(0);
        if self.is_unkept_attempt(task_id) || self.notice_choice(task, &key) {
            return;
        }
        let title = task["title"].as_str().unwrap_or("An item");
        let chat = self.is_chat(task_id);
        // A step that waits for the person says why; that is what they need to read first.
        let why = actions::Flow::of(task).why();
        // An item its workflow brought to a final step of the `done` kind has nothing left of its workflow:
        // what is left is the person's Finish, and that is what it says.
        let ended = self.finish_left(task);
        self.notice(Notice {
            key,
            kind: "ready",
            task_id,
            room_id: 0,
            title: if chat {
                format!("{title}: the agent answered")
            } else if ended.is_some() {
                format!("{title} is done in its workflow")
            } else if self.word_at_rest(task) == ANSWER {
                format!("{title}: its answer is ready to read")
            } else {
                format!("{title} is ready for you")
            },
            body: match &ended {
                Some((base, true)) => format!("Finish it to merge its work into {base}."),
                Some((_, false)) => "Its branch has no change to merge.".to_string(),
                None => why.unwrap_or_else(|| glance::line(said, MAX_BODY)),
            },
        })
    }

    /// Its next turn runs, waits in line for room, or is kept until Workroom has restarted, its workflow waits for
    /// the project's check, for its command's place or for room, or Workroom tries the quick check it made: it does not wait for the person.
    pub(super) fn goes_on_by_itself(&self, task_id: i64) -> bool {
        matches!(self.running_session(task_id), Ok(Some(_)))
            || self.in_line(task_id)
            || self.turn_held(task_id)
            || self.waits_for_check(task_id)
            || self.waits_for_command(task_id)
            || self.own_words_trying(task_id)
            || self
                .row("tasks", task_id)
                .is_ok_and(|t| task_facts::waits_for_room(&t))
            // The line of finished work looks at what its agent combined, and says how that went.
            || self.finish_combining(task_id)
    }

    /// What the item's workflow waited for (the project's check, or room) is over and was followed: when that brought the
    /// item to the person, they are told now (`said`), as the end of its last turn told them nothing.
    pub(super) fn notice_after_wait(&self, task_id: i64, key: String, said: &str) {
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        if TaskState::is_closed(&task) || self.goes_on_by_itself(task_id) {
            return;
        }
        self.notice_ready(&task, key, said);
    }

    /// A turn was running when Workroom last ended, was cut there, and does not go on by itself: the item needs the
    /// person, not as one whose turn ended. `given_up`: it was cut so often with nobody asking for it that it may be
    /// the cause (`cuts.rs`). `access`: whether anything of it is kept. A team chat's agent tells of nothing of its
    /// own.
    pub(super) fn notice_interrupted(
        &self,
        task_id: i64,
        turn_id: i64,
        given_up: bool,
        access: Access,
    ) {
        let Ok(task) = self.task(task_id) else {
            return;
        };
        if !task.room.is_empty() {
            return;
        }
        let title = self.title_with_attempt(task_id, &task.title);
        let next = self.once_kept(task_id, "Send a follow-up to go on.");
        let stopped = if given_up {
            "Workroom stopped at least three times while it worked, and nobody had asked it to."
        } else {
            "Workroom stopped while it worked."
        };
        let work = match access {
            Access::Reads => "It only read the work.",
            Access::Tries => "It tried things in a copy, and nothing of that is kept.",
            Access::Writes if self.not_brought_back(task_id).is_some() => {
                "Not all of its work was brought back: the task says where it is."
            }
            Access::Writes => "Its work so far is kept.",
        };
        self.notice(Notice {
            key: format!("interrupted-{turn_id}"),
            kind: "interrupted",
            task_id,
            room_id: 0,
            title: format!("{title} needs you: it does not go on by itself"),
            body: format!("{stopped} {work} {next}"),
        });
    }

    /// The same for a command of its workflow that ran since `since`, and is not run again by itself: `why`.
    pub(super) fn notice_command_cut(&self, task_id: i64, since: i64, why: &str) {
        self.notice(Notice {
            key: format!("interrupted-command-{task_id}-{since}"),
            kind: "interrupted",
            task_id,
            room_id: 0,
            title: format!(
                "{} needs you: it does not go on by itself",
                self.notice_title(task_id)
            ),
            body: format!("{why}."),
        });
    }

    /// When an item's own workflow has ended in a final step of the `done` kind, its work neither merged nor
    /// discarded: the base branch its Finish would merge into, and whether its branch holds work to merge.
    pub(super) fn finish_left(&self, task: &Value) -> Option<(String, bool)> {
        let ended = self.ended_in_flow(task, &mut HashMap::new());
        if ended["category"] != "done" {
            return None;
        }
        let project = self
            .project(task["project_id"].as_i64().unwrap_or(0))
            .ok()?;
        Some((
            project.base_branch().to_string(),
            ended["changed"] == json!(true),
        ))
    }

    /// GET /api/notices: the notices not cleared, newest first, each with where it opens and whether what it tells
    /// of still waits; and how many are unread. Asked for one organization (`?org=ID`), only those in it and this
    /// computer's own, with `elsewhere`: how many unread ones the others have.
    pub fn notices_view(&self, org: Option<&str>) -> R<Value> {
        let placing = org.map(|org| self.placing(org)).transpose()?;
        let mut rows = self.db(|c| {
            db::rows(
                c,
                "SELECT * FROM notices WHERE cleared_ts = 0 ORDER BY id DESC",
                [],
            )
        })?;
        let new = |rows: &[Value]| rows.iter().filter(|n| n["read_ts"] == json!(0)).count();
        let of_all = new(&rows);
        if let (Some(org), Some(placing)) = (org, &placing) {
            rows.retain(|n| placing.of_notice(n, org) != Place::Elsewhere);
        }
        let unread = new(&rows);
        rows.truncate(MAX_SHOWN);
        // Where who does an attempt is hidden, its notices lead to the page of the work: its own page names it.
        let mut hidden = self.db(|c| attempts::tried_rows(c, 0))?;
        hidden.retain(attempts_hidden::is_hidden);
        let notices: Vec<Value> = rows
            .into_iter()
            .map(|mut n| {
                let task = n["task_id"].as_i64().unwrap_or(0);
                let room = n["room_id"].as_i64().unwrap_or(0);
                let hidden = hidden.iter().find(|a| a["task_id"] == n["task_id"]);
                if hidden.is_some() {
                    n["hidden"] = json!(true);
                }
                n["open"] = json!(if n["kind"] == "news" {
                    "news".to_string()
                } else if room != 0 {
                    format!("team/{room}")
                } else if let Some(work) = self.chosen_on(&n) {
                    work
                } else if let Some(a) = hidden {
                    let int = |key: &str| a[key].as_i64().unwrap_or(0);
                    let page = attempts::page_of(int("project_id"), int("try_id"));
                    format!("{page}?attempt={}", int("place"))
                } else if task != 0 {
                    format!("task-{task}")
                } else if let Some(project) = placing::project_told_of(&n) {
                    format!("project/{project}")
                } else if placing::account_told_of(&n).is_some() {
                    "accounts".to_string()
                } else {
                    "needs".to_string()
                });
                n["read"] = json!(n["read_ts"].as_i64().unwrap_or(0) != 0);
                // Whether what it tells of still waits for the person: an ask still unanswered, a held message
                // still held. Null where there is nothing to wait for.
                let key = n["key"].as_str().unwrap_or("").to_string();
                n["waiting"] = match (n["kind"].as_str(), key.split_once('-')) {
                    (Some("asks"), Some((_, id))) => json!(self
                        .db(|c| db::one(
                            c,
                            "SELECT state FROM permissions WHERE id = ?1",
                            params![id.parse::<i64>().unwrap_or(0)]
                        ))
                        .ok()
                        .flatten()
                        .is_some_and(|p| p["state"] == "pending")),
                    (Some("held"), Some(("cross", id))) => json!(self
                        .row("crossings", id.parse::<i64>().unwrap_or(0))
                        .is_ok_and(|ask| ask["state"] == "open")),
                    (Some("held"), Some((_, id))) => json!(self
                        .row("messages", id.parse::<i64>().unwrap_or(0))
                        .is_ok_and(|m| m["state"] == "held")),
                    _ => Value::Null,
                };
                // Where an item a notice told was ready stands now, when that changed what is left for the person:
                // `merged`, `discarded`, or `finish` (its workflow ended in a final step; Finish merges it into
                // `into`). Null otherwise, and where the notice is of its pull request: that work is sent already.
                n["now"] = Value::Null;
                if n["kind"] == "ready" && task != 0 {
                    if let Ok(t) = self.row("tasks", task) {
                        match t["state"].as_str() {
                            Some(s @ ("merged" | "done" | "discarded")) => n["now"] = json!(s),
                            _ if key.starts_with("pull-") => {}
                            _ => {
                                if let Some((base, true)) = self.finish_left(&t) {
                                    n["now"] = json!("finish");
                                    n["into"] = json!(base);
                                }
                            }
                        }
                    }
                }
                n
            })
            .collect();
        Ok(json!({"notices": notices, "unread": unread, "elsewhere": of_all - unread}))
    }

    /// POST /api/notices/read and /clear: `{"ids": [N, ...]}` or `{"all": true}`, which is every one the asked
    /// organization's list holds: what waits in another is not marked by who does not see it.
    pub fn notices_mark(&self, org: Option<&str>, body: &Value, what: &str) -> R<Value> {
        let column = match what {
            "read" => "read_ts",
            "clear" => "cleared_ts",
            _ => return Err(no(404, "a notice is read or cleared")),
        };
        let at = now();
        let ids: Vec<i64> = if body["all"] == json!(true) {
            let placing = org.map(|org| self.placing(org)).transpose()?;
            // Not those put aside (`ts = 0`): the person has not seen them, and may yet be told.
            let open = format!(
                "SELECT id, key, task_id, room_id FROM notices WHERE {column} = 0 AND ts > 0"
            );
            self.db(|c| db::rows(c, &open, []))?
                .iter()
                .filter(|n| match (org, &placing) {
                    (Some(org), Some(placing)) => placing.of_notice(n, org) != Place::Elsewhere,
                    _ => true,
                })
                .filter_map(|n| n["id"].as_i64())
                .collect()
        } else {
            let ids = body["ids"].as_array().ok_or_else(|| {
                no(
                    400,
                    "say which notices: {\"ids\": [N, ...]} or {\"all\": true}",
                )
            })?;
            let number = |id: &Value| {
                id.as_i64()
                    .ok_or_else(|| no(400, "a notice is named by its number"))
            };
            ids.iter().map(number).collect::<R<_>>()?
        };
        self.db(|c| {
            for id in &ids {
                db::exec(
                    c,
                    &format!("UPDATE notices SET {column} = ?1 WHERE id = ?2 AND {column} = 0"),
                    params![at, id],
                )?;
            }
            Ok(())
        })?;
        self.emit(0, 0, "notice", json!({"marked": what}));
        self.notices_view(org)
    }
}

/// A path inside a session's work copy, as the agent names it, from the work copy's top: the long folder in front
/// of it is the sandbox's and says nothing to a reader (the page's `local` does the same).
fn local_paths(home: &Path, text: &str) -> String {
    let top = format!("{}/sessions/s", home.display());
    let (mut out, mut rest) = (String::new(), text);
    while let Some(at) = rest.find(&top) {
        out.push_str(&rest[..at]);
        let after = &rest[at + top.len()..];
        let digits = after.chars().take_while(char::is_ascii_digit).count();
        match after[digits..].strip_prefix("/work") {
            Some(tail) if digits > 0 && tail.starts_with('/') => rest = &tail[1..],
            // The work copy's top itself.
            Some(tail) if digits > 0 && (tail.is_empty() || tail.starts_with([' ', '\n'])) => {
                out.push('.');
                rest = tail;
            }
            _ => {
                out.push_str(&top);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::finish_line::tests::{place, Place};

    /// A task that changed a.txt, which the project removed since: its update asks with no turn.
    fn removed(name: &str) -> (Place, i64) {
        let p = place(name, false);
        let hash = p.e.consent_view().unwrap()["hash"].clone();
        p.e.accept_consent(hash.as_str().unwrap()).unwrap();
        let t = p.task("a.txt", "mine\n");
        std::fs::remove_file(p.dir.join("project/a.txt")).unwrap();
        worktree::commit_all(&p.dir.join("project"), "gone", "test").unwrap();
        (p, t)
    }

    /// The task's notices, oldest first: title, body and whether each is unread.
    fn bell(p: &Place, t: i64) -> Vec<(String, String, bool)> {
        let sql = "SELECT title, body, read_ts FROM notices WHERE task_id = ?1 ORDER BY id";
        let rows = p.e.db(|c| db::rows(c, sql, params![t])).unwrap();
        let text = |v: &Value| v.as_str().unwrap().to_string();
        rows.iter()
            .map(|n| (text(&n["title"]), text(&n["body"]), n["read_ts"] == 0))
            .collect()
    }

    fn choose(unread: bool) -> (String, String, bool) {
        let title = "t: choose which version to keep".to_string();
        (
            title,
            "Two versions wait for your choice: a.txt".into(),
            unread,
        )
    }

    /// A turn of the task's that ended so.
    fn turn(p: &Place, t: i64, state: &str, outcome: &str) -> i64 {
        let sql = "INSERT INTO turns (session_id, prompt, state, outcome, started_ts) \
                   SELECT id, 'p', ?2, ?3, 1 FROM sessions WHERE task_id = ?1";
        p.e.db(|c| db::insert(c, sql, params![t, state, outcome]))
            .unwrap()
    }

    #[test]
    fn a_choice_that_came_at_rest_is_told_once_until_it_is_made() {
        let (p, t) = removed("bell-rest");
        p.e.update(t, false).unwrap();
        assert_eq!(bell(&p, t), [choose(true)]);
        // Asked again: the unread one stands for it, also where a wait for a check ends then.
        p.e.update(t, false).unwrap();
        p.e.notice_after_wait(t, "ready-1".into(), "Done.");
        assert_eq!(bell(&p, t), [choose(true)]);
        // Read, it is told of a new ask.
        p.set("UPDATE notices SET read_ts = 1 WHERE task_id = ?1", t);
        p.e.update(t, false).unwrap();
        assert_eq!(bell(&p, t), [choose(false), choose(true)]);
        let made = json!({"choices": {"a.txt": "agent"}});
        p.e.settle_versions(t, &made).unwrap();
        assert_eq!(bell(&p, t), [choose(false), choose(false)]);
    }

    /// The person asks the agent about the two versions first: a turn that only reads leaves the question as it was.
    #[test]
    fn a_turn_or_a_wait_that_ends_while_the_choice_still_waits_is_told() {
        let (p, t) = removed("bell-answered");
        p.e.update(t, false).unwrap();
        p.e.set_task(t, TaskState::Working, "");
        p.e.set_task(t, TaskState::Idle, "");
        assert_eq!(bell(&p, t), [choose(false)], "read as the task worked");
        let turn = turn(&p, t, "done", "");
        for _ in 0..2 {
            p.e.notice_after_turn(t, turn, "They differ so.");
            assert_eq!(bell(&p, t), [choose(false), choose(true)]);
        }
        p.set("UPDATE notices SET read_ts = 1 WHERE task_id = ?1", t);
        p.e.notice_after_wait(t, "wait-1".into(), "Done.");
        assert_eq!(bell(&p, t)[2..], [choose(true)]);
        let made = json!({"choices": {"a.txt": "agent"}});
        p.e.settle_versions(t, &made).unwrap();
        assert!(bell(&p, t).iter().all(|n| *n == choose(false)));
    }

    #[test]
    fn a_choice_asked_as_a_turn_ends_is_told_in_place_of_ready() {
        for (state, step) in [("done", ""), ("stopped", ""), ("done", "run_check")] {
            let (p, t) = removed("bell-turn-end");
            let turn = turn(&p, t, state, "");
            let follows = p.e.following(t);
            p.e.update(t, false).unwrap();
            assert_eq!(bell(&p, t), [], "what follows the turn is not over");
            if !step.is_empty() {
                let flow = json!({"running": {"action": step}});
                p.set(
                    &format!("UPDATE tasks SET flow = '{flow}' WHERE id = ?1"),
                    t,
                );
                assert!(p.e.goes_on_by_itself(t));
            }
            p.e.notice_after_turn(t, turn, "All done.");
            drop(follows);
            assert_eq!(bell(&p, t), [choose(true)], "{state} {step}");
        }
    }

    /// The choice can be made while a turn is held until Workroom has restarted.
    #[test]
    fn a_choice_that_came_while_a_turn_is_held_is_told_at_once() {
        let (p, t) = removed("bell-held");
        p.set(
            "INSERT INTO resume_after_limit (session_id, task_id, at, since, prompt, why, held) \
             SELECT id, task_id, 0, 1, 'p', 'restart', 1 FROM sessions WHERE task_id = ?1",
            t,
        );
        assert!(p.e.turn_held(t));
        p.e.update(t, false).unwrap();
        assert_eq!(bell(&p, t), [choose(true)]);
        p.set("DELETE FROM resume_after_limit WHERE task_id = ?1", t);
        let turn = turn(&p, t, "done", "");
        p.e.notice_after_turn(t, turn, "All done.");
        assert_eq!(bell(&p, t), [choose(true)]);
    }

    #[test]
    fn a_choice_that_a_turn_left_is_told_as_that_turns_end() {
        let (p, t) = removed("bell-turn-left");
        let follows = p.e.following(t);
        p.e.update(t, false).unwrap();
        let turn = turn(&p, t, "failed", &choose(true).1);
        p.e.notice_after_turn(t, turn, "");
        drop(follows);
        assert_eq!(bell(&p, t), [choose(true)]);
        p.set("UPDATE tasks SET state = 'discarded' WHERE id = ?1", t);
        p.e.read_settled_notices(t);
        assert_eq!(bell(&p, t), [choose(false)]);
    }

    #[test]
    fn a_choice_in_the_line_of_finished_work_is_told_by_the_line_alone() {
        let (p, t) = removed("bell-line");
        p.set(
            "INSERT INTO finish_line (task_id, project_id, pos, since, run, state, seen, choices, kind, why) \
             VALUES (?1, 1, 1, 1, 1, 'combines', 'x', '', 'choose', 'both changed a.txt')",
            t,
        );
        p.e.update_by(t, finish_combine::FOR_THE_LINE).unwrap();
        assert_eq!(bell(&p, t), []);
        p.walk();
        let told = bell(&p, t);
        assert!(told.len() == 1 && told[0].0 == "t did not go in" && told[0].2);
        // Asked again, and the end of a wait: it is that question's one entry.
        p.e.update(t, false).unwrap();
        p.e.notice_after_wait(t, "ready-1".into(), "Done.");
        assert_eq!(bell(&p, t), told);
        let made = json!({"choices": {"a.txt": "mine"}});
        p.e.settle_versions(t, &made).unwrap();
        assert!(!bell(&p, t)[0].2, "the choice is made");
    }

    #[test]
    fn an_ask_names_a_file_from_its_work_copys_top_not_the_sandboxs_folder() {
        let home = Path::new("/opt/a/data");
        assert_eq!(
            local_paths(home, "/opt/a/data/sessions/s1/work/notes.py"),
            "notes.py"
        );
        assert_eq!(
            local_paths(
                home,
                "cat /opt/a/data/sessions/s12/work/src/a.rs > /opt/a/data/sessions/s12/work/b.txt"
            ),
            "cat src/a.rs > b.txt"
        );
        assert_eq!(local_paths(home, "ls /opt/a/data/sessions/s3/work"), "ls .");
        // Not a work copy: left as it is.
        for kept in [
            "/opt/a/data/sessions/s1/home/x",
            "/opt/a/data/sessions/sx/work/y",
            "/opt/a/data/sessions/s1/workshop",
        ] {
            assert_eq!(local_paths(home, kept), kept);
        }
    }
}
