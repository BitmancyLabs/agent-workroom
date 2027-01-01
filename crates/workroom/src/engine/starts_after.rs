//! A task that starts by itself once other tasks of its project are finished ("after").
//!
//! It is no list of its own: a link of kind `blocks` (`links.rs`) carries `starts = 1` while the task it blocks is to
//! start after its other end. A link made without asking for this has `starts = 0` and means what it always did.
//!
//! - **Finished** means that the other task's work is in the project: it was merged, or it was closed, or ended as done in
//!   its workflow, with nothing on its branch to merge. One that ended with work still to be merged is waited for, as is one that was
//!   sent back.
//! - The task takes nothing while it waits: no session, no copy of the project, no place in the line for room
//!   (`turn_line.rs`). Its copy is made when it starts, from the project as it is then, and from then on it is a start
//!   like any other, which may have to wait in that line.
//! - Whether it is due is looked at when a task ends, when its links change, and with the schedules' look every few
//!   seconds. That look is also what finds it after a restart, or once what held it (a paused project, an account that
//!   rests, "Before you start") holds it no more.
//! - One it waits for that is discarded, or ends in its workflow in another way than done, never brings its work: the
//!   task then starts by itself no more, says why, and the project's coordinator is told, once.
//! - The person can start it at any time. That, too, ends the wait.

use super::*;
use crate::marks::unquoted;

/// How many tasks one task may start after.
pub(super) const MAX_AFTER: usize = 10;
/// How many of them are named where a task says what it waits for.
const NAMED: usize = 2;

/// What has become of a task that another one waits for.
#[derive(Clone, Debug, PartialEq)]
enum Other {
    /// Its work is in the project, or it had none.
    Finished,
    /// It goes on.
    Open,
    /// Its workflow is through, and its work waits for the Finish that brings it into the project.
    Unmerged,
    /// It ended without being finished, in these words.
    Gone(&'static str),
}

/// One task that another waits for.
#[derive(Clone, Debug)]
struct Awaited {
    title: String,
    /// Its title as an agent may read it, where that is another one (`let_in.rs`).
    told: Option<String>,
    how: Other,
    /// Its workflow waits for room (`actions/room.rs`).
    for_room: bool,
    /// Who asked for the wait, as the record names them, and when.
    by: String,
    since: i64,
    /// Which person asked for it, or for whom (`crate::people`).
    person: String,
}

/// "“A”", "“A” and “B”", "“A”, “B” and 2 more".
fn named(titles: &[&str]) -> String {
    let quoted: Vec<String> = titles
        .iter()
        .take(NAMED)
        .map(|t| format!("“{}”", clip(&unquoted(t), 80)))
        .collect();
    match titles.len() {
        n if n > NAMED => format!("{} and {} more", quoted.join(", "), n - NAMED),
        _ => quoted.join(" and "),
    }
}

/// What a task that waits says: what it starts after, and what more there is to know.
fn words(on: &[Awaited], held: impl FnOnce() -> Option<String>) -> (String, String) {
    let titles = |want: &dyn Fn(&Other) -> bool| -> Vec<&str> {
        on.iter()
            .filter(|a| want(&a.how))
            .map(|a| a.title.as_str())
            .collect()
    };
    let left = titles(&|h| *h != Other::Finished);
    if left.is_empty() {
        return (
            "Starts by itself soon".into(),
            held().unwrap_or_else(|| "what it waited for is finished".into()),
        );
    }
    let head = format!(
        "Starts when {} {} finished",
        named(&left),
        if left.len() == 1 { "is" } else { "are" }
    );
    let unmerged = titles(&|h| *h == Other::Unmerged);
    let for_room: Vec<&str> = on
        .iter()
        .filter(|a| a.for_room && a.how == Other::Open)
        .map(|a| a.title.as_str())
        .collect();
    let why = if unmerged.is_empty() && !for_room.is_empty() {
        format!(
            "{} {} for room in {} workflow first",
            named(&for_room),
            if for_room.len() == 1 { "waits" } else { "wait" },
            if for_room.len() == 1 { "its" } else { "their" }
        )
    } else if unmerged.is_empty() {
        "it starts by itself, with that work in its copy of the project".to_string()
    } else {
        format!(
            "{} {} done, and waits for its Finish",
            named(&unmerged),
            if unmerged.len() == 1 { "is" } else { "are" }
        )
    };
    (head, why)
}

/// Why a task will not start by itself any more.
fn gone_words(on: &[Awaited]) -> Option<String> {
    let gone: Vec<String> = on
        .iter()
        .filter_map(|a| match a.how {
            Other::Gone(how) => Some(format!("“{}” {how}", clip(&unquoted(&a.title), 80))),
            _ => None,
        })
        .collect();
    (!gone.is_empty()).then(|| {
        format!(
            "{}. This task was to start after it, so it does not start by itself any more: start it when you like, or \
             discard it too.",
            gone.join(", and ")
        )
    })
}

/// The same tasks, by the titles agents may read; none where those are the same.
fn as_told(on: &[Awaited]) -> Option<Vec<Awaited>> {
    let told = |a: &Awaited| Awaited {
        title: a.told.as_ref().unwrap_or(&a.title).clone(),
        ..a.clone()
    };
    let other = on.iter().any(|a| a.told.is_some());
    other.then(|| on.iter().map(told).collect())
}

impl Engine {
    /// What each task that waits for others waits for, by task: `only` one, or all.
    fn awaited(&self, only: Option<i64>) -> HashMap<i64, Vec<Awaited>> {
        let rows = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT l.to_task, l.by, l.ts, l.person_id, t.id, t.source, t.note, t.title, t.state, t.step, t.workflow, t.workflow_sha, t.base_sha, \
                     t.head_sha, t.flow FROM links l JOIN tasks w ON w.id = l.to_task JOIN tasks t ON t.id = l.from_task \
                     WHERE l.starts = 1 AND w.state = 'new' AND (?1 = 0 OR l.to_task = ?1) ORDER BY l.id",
                    params![only.unwrap_or(0)],
                )
            })
            .unwrap_or_default();
        let mut versions = HashMap::new();
        let mut out: HashMap<i64, Vec<Awaited>> = HashMap::new();
        for r in rows {
            let how = match TaskState::of(&r) {
                Some(TaskState::Merged | TaskState::Done) => Other::Finished,
                Some(TaskState::Discarded) => Other::Gone("was discarded"),
                _ => {
                    let ended = self.ended_in_flow(&r, &mut versions);
                    if ended.is_null() {
                        Other::Open
                    } else if ended["category"] != json!("done") {
                        Other::Gone("ended without being finished")
                    } else if ended["changed"] == json!(true) {
                        Other::Unmerged
                    } else {
                        Other::Finished
                    }
                }
            };
            out.entry(r["to_task"].as_i64().unwrap_or(0))
                .or_default()
                .push(Awaited {
                    title: r["title"].as_str().unwrap_or("").to_string(),
                    told: self.not_let_in(&r).then(|| self.title_for_agents(&r)),
                    how,
                    for_room: task_facts::waits_for_room(&r),
                    by: r["by"].as_str().unwrap_or("person").to_string(),
                    since: r["ts"].as_i64().unwrap_or(0),
                    person: people::of(&r).to_string(),
                });
        }
        out
    }

    /// Does the task wait for others to be finished, to start by itself then?
    pub(super) fn waits_for_tasks(&self, task_id: i64) -> bool {
        self.awaited(Some(task_id)).contains_key(&task_id)
    }

    /// Every task that waits, for room (`turn_line.rs`), for room in its workflow (`actions/room.rs`: `for` is `step` or
    /// `start`) or for other tasks (`after`), as a task shows it (`line`). `all` is what the same reading asks for the
    /// whole line, so that it is looked along once.
    pub(super) fn waits_view(&self, all: &waits::HoldsAll) -> HashMap<i64, Value> {
        let mut out: HashMap<i64, Value> = self
            .awaited(None)
            .into_iter()
            .map(|(id, on)| {
                let (words, why) = words(&on, || self.start_held(id));
                let since = on.iter().map(|a| a.since).min().unwrap_or(0);
                let mut line =
                    json!({"ahead": 0, "for": "after", "words": words, "why": why, "since": since});
                if let Some(on) = as_told(&on) {
                    line["told"] = json!(self::words(&on, || None).0);
                }
                (id, line)
            })
            .collect();
        // One reason at a time: what a task waits for first.
        out.extend(self.room_waits_view());
        out.extend(self.line_view(all).clone());
        out
    }

    /// Why a task whose wait is over does not start yet: what is no fault of its own, and passes.
    fn start_held(&self, task_id: i64) -> Option<String> {
        if self.require_consent().is_err() {
            return Some("“Before you start” waits for you to read it".into());
        }
        if self.starts_no_turns() {
            return Some("Workroom waits to restart, and starts no turn until it has".into());
        }
        if let Some(why) = self.task_held(task_id) {
            return Some(why);
        }
        if self.not_while_flowing(task_id).is_err() {
            return Some("its workflow is busy with it now".into());
        }
        let task = self.row("tasks", task_id).ok()?;
        if !actions::Flow::of(&task).waiting_for_person().is_empty() {
            return Some("its workflow waits for you first".into());
        }
        let account = self.agent_id(task_id);
        let (until, _) = self.resting(&account)?;
        self.fallback_to(task_id).is_none().then(|| {
            format!(
                "the account {} rests until {} after its usage limit",
                self.account_name(&account),
                rest::when(until)
            )
        })
    }

    /// Checks the tasks a new one is to start after, as its maker named them: tasks of the same project, by number.
    pub(super) fn after_of_new_task(&self, project_id: i64, asked: &Value) -> R<Vec<i64>> {
        let wrong = || {
            no(
                400,
                format!("after: a list of at most {MAX_AFTER} task numbers of the project"),
            )
        };
        let mut out: Vec<i64> = Vec::new();
        if asked.is_null() {
            return Ok(out);
        }
        for n in asked.as_array().ok_or_else(wrong)? {
            let n = n.as_i64().ok_or_else(wrong)?;
            if out.contains(&n) {
                continue;
            }
            // Another project's task is not there for this one, whoever asks.
            let other = self.lead_task(project_id, n)?;
            if other["state"] == TaskState::Discarded {
                return Err(no(
                    409,
                    format!("task {n} was discarded: nothing can start after it"),
                ));
            }
            self.not_an_attempt(n, &format!("made to start after task {n}"))?;
            self.link_room(n)?;
            out.push(n);
        }
        if out.len() > MAX_AFTER {
            return Err(wrong());
        }
        Ok(out)
    }

    /// Whoever holds this is the only one that looks at the task's wait, or ends it. None: another does.
    pub(super) fn after_claim(&self, task_id: i64) -> Option<Looking<'_>> {
        // Made only where the claim is won: one made and let go again here would take this same lock while it is
        // held, and never come back.
        let won = lock(&self.after_looking).insert(task_id);
        won.then(|| Looking {
            engine: self,
            task_id,
        })
    }

    /// Start what is due, each in a thread of its own: its copy of the project is made, which can take a while.
    pub(super) fn after_soon(&self) {
        let Some(me) = self.me.get().and_then(std::sync::Weak::upgrade) else {
            return;
        };
        for (task_id, on) in me.awaited(None) {
            let over = on.iter().all(|a| a.how == Other::Finished);
            let gone = gone_words(&on).is_some();
            if !gone && !(over && me.start_held(task_id).is_none()) {
                continue;
            }
            let me = me.clone();
            let _ = std::thread::Builder::new()
                .name(format!("after-{task_id}"))
                .spawn(move || me.after_look(task_id));
        }
    }

    /// Look at one task's wait again, now that nobody else does, and end it when it is over.
    fn after_look(self: &Arc<Self>, task_id: i64) {
        let Some(_only_one) = self.after_claim(task_id) else {
            return;
        };
        let Some(on) = self.awaited(Some(task_id)).remove(&task_id) else {
            return;
        };
        // Kept with this task, whose agent can read it, so by the titles agents may read.
        if let Some(why) = gone_words(as_told(&on).as_ref().unwrap_or(&on)) {
            self.after_gone(task_id, &why);
            return;
        }
        if on.iter().any(|a| a.how != Other::Finished) || self.start_held(task_id).is_some() {
            return;
        }
        let by = on.last().map_or("person", |a| a.by.as_str());
        self.tell(
            task_id,
            0,
            "What it waited for is finished: it starts now, with that work in its copy of the project.",
        );
        let cause = actions::Cause::event("links".into(), "after");
        // No request sets this off: it is a step of whoever asked for the wait.
        let person = on.last().map_or("", |a| a.person.as_str());
        let started = people::by(person, || {
            acting::with_principal("links", || self.after_start(task_id, by, cause))
        });
        if let Err(e) = started {
            // Held back since it was looked at (its workflow took it in that moment, say): it goes on waiting, and the
            // next look starts it.
            if actions::is_busy(&e) || self.start_held(task_id).is_some() {
                return;
            }
            self.after_over(task_id);
            // Started by hand or discarded in the same moment: nothing went wrong.
            let task = self.task(task_id).ok();
            if let Some(task) = task.filter(|t| t.state == TaskState::New.as_str()) {
                // A turn that could not start has said so already.
                if !task.note.starts_with("the start failed") {
                    self.start_failed(task_id, 0, &e);
                }
                self.lead_news(
                    task_id,
                    "failed",
                    &format!(
                        "what it waited for is finished, and it could not start: {}",
                        e.text
                    ),
                );
            }
        }
    }

    /// The task starts, as a press of Start does; one whose workflow has not begun begins it.
    fn after_start(self: &Arc<Self>, task_id: i64, by: &str, cause: actions::Cause) -> R<()> {
        let here = cause.by == actions::starts::HERE;
        if !self.flow_begins_after(task_id, by, cause)?
            && (here || !self.flow_begins(task_id, by)?)
        {
            self.begin_task_as(task_id, by)?;
        }
        self.after_over(task_id);
        Ok(())
    }

    /// What comes before a plain start by `by`: the person starts a task that waits for others, or whose workflow has not
    /// begun since it was to; anyone starts one that has to wait for room in its workflow (`actions/room.rs`), or whose
    /// workflow begins with a start (`actions/starts.rs`), unless its agent is to run where it is (`here`). None: it is
    /// none of these, and starts as any other.
    pub(super) fn start_before(
        self: &Arc<Self>,
        task_id: i64,
        by: &str,
        here: bool,
    ) -> Option<R<Value>> {
        let how = if here { actions::starts::HERE } else { "start" };
        if let Some(done) = self.room_before_start(task_id, by, how) {
            return Some(done.and_then(|()| self.task_view(task_id)));
        }
        let waits = by == "person"
            && (self.waits_for_tasks(task_id)
                || self
                    .row("tasks", task_id)
                    .is_ok_and(|t| actions::Flow::of(&t).starts_after()));
        if !waits {
            if here {
                return None;
            }
            return match self.flow_begins(task_id, by) {
                Ok(false) => None,
                Ok(true) => Some(self.task_view(task_id)),
                Err(e) => Some(Err(e)),
            };
        }
        // It is starting by itself in this moment.
        let Some(_only_one) = self.after_claim(task_id) else {
            return Some(self.task_view(task_id));
        };
        Some(
            self.require_consent()
                .and_then(|()| self.after_start(task_id, "person", actions::Cause::person(how)))
                .and_then(|()| self.task_view(task_id)),
        )
    }

    /// The task waits for no other any more: its links say only what blocks it.
    fn after_over(&self, task_id: i64) -> bool {
        let over = self
            .db(|c| {
                db::exec(
                    c,
                    "UPDATE links SET starts = 0 WHERE to_task = ?1 AND starts = 1",
                    params![task_id],
                )
            })
            .is_ok_and(|n| n > 0);
        if over {
            self.emit(task_id, 0, "state", json!({"links": 0}));
        }
        over
    }

    /// One it waited for never brings its work: said on the task, and to the project's coordinator, once.
    fn after_gone(&self, task_id: i64, why: &str) {
        if !self.after_over(task_id) {
            return;
        }
        self.note(task_id, "workroom", "task.after_gone", json!({"why": why}));
        self.tell(task_id, 0, why);
        if !self.flow_after_gone(task_id, why) {
            self.set_task(task_id, TaskState::New, why);
        }
        self.lead_news(task_id, "after", why);
    }
}

pub(super) struct Looking<'a> {
    engine: &'a Engine,
    task_id: i64,
}

impl Drop for Looking<'_> {
    fn drop(&mut self) {
        lock(&self.engine.after_looking).remove(&self.task_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn other(title: &str, how: Other) -> Awaited {
        Awaited {
            title: title.into(),
            told: None,
            how,
            for_room: false,
            by: "person".into(),
            since: 1,
            person: String::new(),
        }
    }

    #[test]
    fn who_comes_second_to_a_wait_is_told_so_and_neither_hangs_nor_ends_the_firsts_look() {
        let dir = testdir::TestDir::new("wr", "after-claim");
        let engine = crate::engine::tests::engine_in(&dir, "");
        let (done, through) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let first = engine.after_claim(1);
            let others = [
                engine.after_claim(1).is_some(),
                engine.after_claim(1).is_some(),
            ];
            drop(first);
            let _ = done.send((others, engine.after_claim(1).is_some()));
        });
        let told = through.recv_timeout(Duration::from_secs(20));
        assert_eq!(told, Ok(([false, false], true)));
    }

    #[test]
    fn an_agent_is_told_of_a_wait_by_the_titles_it_may_read() {
        let plain = other("A", Other::Open);
        assert!(as_told(std::slice::from_ref(&plain)).is_none());
        let mut kept = other("From outside", Other::Open);
        kept.told = Some("by a webhook".into());
        let told = as_told(&[plain, kept]).expect("titles of its own");
        assert_eq!(
            words(&told, || None).0,
            "Starts when “A” and “by a webhook” are finished"
        );
    }

    #[test]
    fn a_task_says_what_it_starts_after() {
        let head = |on: &[Awaited]| words(on, || None).0;
        let (a, b) = (other("A", Other::Open), other("B", Other::Open));
        assert_eq!(
            head(std::slice::from_ref(&a)),
            "Starts when “A” is finished"
        );
        assert_eq!(
            head(&[a.clone(), b.clone()]),
            "Starts when “A” and “B” are finished"
        );
        let many = [a, b, other("C", Other::Open), other("D", Other::Open)];
        assert_eq!(head(&many), "Starts when “A”, “B” and 2 more are finished");
    }

    #[test]
    fn what_is_finished_already_is_not_waited_for() {
        let on = [other("A", Other::Finished), other("B", Other::Unmerged)];
        let (head, why) = words(&on, || None);
        assert_eq!(head, "Starts when “B” is finished");
        assert!(why.starts_with("“B” is done"), "{why}");
        let (head, why) = words(&on[..1], || Some("the project is paused".into()));
        assert_eq!(
            (head.as_str(), why.as_str()),
            ("Starts by itself soon", "the project is paused")
        );
    }

    #[test]
    fn one_that_never_brings_its_work_ends_the_wait() {
        assert_eq!(gone_words(&[other("A", Other::Open)]), None);
        let why = gone_words(&[
            other("A", Other::Open),
            other("B", Other::Gone("was discarded")),
        ])
        .unwrap();
        assert!(
            why.starts_with("“B” was discarded. This task was to start"),
            "{why}"
        );
    }
}
