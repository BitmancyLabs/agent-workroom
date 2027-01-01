//! Work that starts by itself: schedules and webhooks. Each makes a new item in a workflow, as a person would
//! through `POST /api/tasks`, and through the same checks; neither runs an old item again.
//!
//! **Schedules** are written in a workflow file (`schedules:`), which holds nothing of the machine. So two things
//! of this machine's settings decide whether one fires here: `intake.schedules = on` (off unless the person says
//! so: an organization's folder copied to a machine starts nothing by being there), and a project that carries the
//! word the schedule names (`intake = "WORD"` in the project's table). One thread (`clock.rs`) looks at the clock every few
//! seconds. A time that passed while Workroom was not running, or was more than `GRACE` seconds ago when the
//! thread next looked (the machine slept), is let pass: nothing is caught up. While the item a schedule made
//! last has not ended, the schedule makes no other (`overlap: skip`), unless its file says `overlap: allow`. While that
//! item waits for an agent the person paused (`agent_pause.rs`), no schedule makes another.
//!
//! **Webhooks** are tables of the settings file (`[hooks.ID]`), each with a key kept apart (`crate::hooks`).
//! `POST /hooks/ID` is answered without the page password: the request's signature is what lets it in. What this
//! file promises of it:
//!
//! - nothing is made, and nothing is written to the record, for a request without a right signature of that
//!   hook's key over its own bytes, with a time within five minutes of this machine's. Such a request is counted,
//!   in memory, and that is all: a stranger cannot fill the record or the database;
//! - a hook takes at most `hooks::PER_MINUTE` signed requests a minute; requests without its key only count, so
//!   however many there are they never keep the real sender out;
//! - one `webhook-id` makes one item: the ids of taken requests are kept for as long as a request of their time
//!   would still be taken, in the database, so a restart does not forget them;
//! - the item's text holds the request's body as data between two marker lines, said to be from outside;
//! - the item's first step does not run by itself (`intake.hooks_start = wait`, the default): what it holds was
//!   written by someone else, and an agent that reads it may be told things by it. The person reads it and lets
//!   it go (`release_task`), or sets `intake.hooks_start = run`, which "Before you start" then names.
//!
//! Every item made here is in the record as `task.create` by `schedule:ORG/WORKFLOW/ID` or `hook:ID`, beside the
//! `schedule.fire` or `hook.receive` that made it, and what the item's workflow then does names the same
//! principal.

use serde_json::{json, Value};

use super::for_project::{Put, Stands};
use super::settings_page::SAVING_SETTINGS;
use super::*;
use crate::cron::{self, Cron};
use crate::hooks::{self, Bad};
use crate::settings::{HookText, Settings};
use crate::workflows::{self, Schedule};

/// How late a firing may be and still happen. Later than this it is let pass.
pub(crate) const GRACE: i64 = 5 * 60;

/// How much a clock may be put back in all, since a schedule's time fired, for that time to stay done. After more it was
/// a wrong clock that the time fired by, and the right time is still to come.
const PUT_BACK: i64 = 15 * 60;

/// What coming into a step does to an item: `starts` when its `enter` list does work (an agent, a command, a move,
/// new items), `asks` when it only waits for the person, `nothing` when it has none.
fn then_of(step: Option<&workflows::Step>) -> &'static str {
    use workflows::Action;
    let enter: Vec<&Action> = step
        .into_iter()
        .flat_map(|s| s.on.iter())
        .filter(|(t, _)| t == "enter")
        .flat_map(|(_, list)| list.iter())
        .collect();
    if enter
        .iter()
        .any(|a| !matches!(a, Action::WaitForPerson | Action::UseOutcome))
    {
        "starts"
    } else if enter.iter().any(|a| matches!(a, Action::WaitForPerson)) {
        "asks"
    } else {
        "nothing"
    }
}

/// What is kept in memory of schedules and hooks. A restart starts it again: the next time of each schedule is
/// worked out from the clock then, and the counts of refused requests begin at nothing.
#[derive(Default)]
pub(super) struct Intake {
    timers: HashMap<String, Timer>,
    /// Schedules whose last firing was skipped for an item that has not ended: the skip is recorded once.
    skipping: HashSet<String>,
    pub(super) counters: hooks::Counters,
}

/// When a schedule fires next, and for which cron line and zone that was worked out.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Timer {
    spec: String,
    next: Option<i64>,
    /// The last time that was let pass, when one was.
    missed: Option<i64>,
    /// What the clock said at the last look, and the time that fired last: it fires no more.
    seen: i64,
    done: Option<i64>,
    /// How much was taken back from the clock since then, all corrections together.
    back: i64,
}

impl Timer {
    /// The clock was put back: the next time is worked out from what it says now. A time that fired does not fire
    /// again when only a little was taken back; after more, the clock was wrong when it fired. One that was only let
    /// pass is still to come.
    fn clock_went_back(&mut self, now: i64, next_after: impl Fn(i64) -> Option<i64>) {
        self.back += self.seen - now;
        self.done = self.done.filter(|_| self.back <= PUT_BACK);
        self.next = next_after(self.done.map_or(now, |done| done.max(now)));
        self.missed = self.missed.filter(|missed| *missed <= now);
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Due {
    No,
    Fire(i64),
    Missed(i64),
}

/// One look at the clock for one schedule. A schedule seen for the first time, or whose line changed, gets its
/// next time from now on: nothing before now is owed. Of several times that passed since the last look, the newest
/// fires when it is no older than `GRACE`, and the others are let pass.
fn look(
    timer: &mut Option<Timer>,
    spec: &str,
    now: i64,
    next_after: impl Fn(i64) -> Option<i64>,
) -> Due {
    let Some(t) = timer.as_mut().filter(|t| t.spec == spec) else {
        *timer = Some(Timer {
            spec: spec.to_string(),
            next: next_after(now),
            missed: None,
            seen: now,
            done: None,
            back: 0,
        });
        return Due::No;
    };
    if now < t.seen {
        t.clock_went_back(now, &next_after);
    }
    t.seen = now;
    let Some(at) = t.next.filter(|at| *at <= now) else {
        return Due::No;
    };
    let later = |t: &i64| next_after(*t).filter(|next| *next <= now);
    let newest = std::iter::successors(later(&at.max(now - GRACE - 1)), later)
        .last()
        .unwrap_or(at);
    t.next = next_after(now);
    if newest > at || now - at > GRACE {
        t.missed = Some(at);
    }
    if now - newest > GRACE {
        Due::Missed(at)
    } else {
        (t.done, t.back) = (Some(newest), 0);
        Due::Fire(newest)
    }
}

/// A schedule of a workflow file, as it is now.
struct Found {
    org: String,
    workflow: String,
    sha: String,
    s: Schedule,
    /// The workflow as its file says it: which projects it may be used for.
    flow: workflows::Workflow,
    /// The step its items are made in, by id and name, and what coming into it does (its `enter` list): `starts`
    /// (an agent, a command, a move, new items), `asks` (it waits for the person) or `nothing` (an item waits there
    /// until someone moves it).
    lands: (String, String, &'static str),
}

impl Found {
    /// The schedule's name in the record, and on the items it makes.
    fn key(&self) -> String {
        format!("schedule:{}/{}/{}", self.org, self.workflow, self.s.id)
    }

    fn subject(&self) -> String {
        format!("schedule/{}/{}/{}", self.org, self.workflow, self.s.id)
    }

    fn spec(&self) -> String {
        format!("{}\n{}", self.s.cron, self.s.tz)
    }
}

fn hook_actor(id: &str) -> String {
    format!("hook:{id}")
}

impl Engine {
    // ------------------------------------------------------------------ schedules

    /// Every schedule of every usable workflow of every usable organization, as the files are now.
    fn schedules_found(&self) -> Vec<Found> {
        let Some(root) = crate::orgs::root() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for org in crate::orgs::list(&root) {
            if org.org.is_err() {
                continue;
            }
            for l in workflows::list(&root, &org.id) {
                self.file_seen(&root, &org.id, &l);
                let Ok(w) = l.usable() else {
                    continue;
                };
                for s in &w.schedules {
                    let at = if s.step.is_empty() { &w.start } else { &s.step };
                    let step = w.steps.iter().find(|x| x.id == *at);
                    let lands = (
                        at.clone(),
                        step.map_or_else(|| at.clone(), |x| x.name.clone()),
                        then_of(step),
                    );
                    out.push(Found {
                        org: org.id.clone(),
                        workflow: l.id.clone(),
                        sha: l.sha.clone(),
                        s: s.clone(),
                        flow: w.clone(),
                        lands,
                    });
                }
            }
        }
        out
    }

    /// One look at the clock. With schedules off nothing is read and no time is kept, so turning them on later
    /// owes nothing from before.
    pub(super) fn schedules_tick(&self, now: i64) {
        if !self.agents().schedules_on {
            let mut intake = lock(&self.intake);
            intake.timers.clear();
            intake.skipping.clear();
            return;
        }
        let found = self.schedules_found();
        let mut due = Vec::new();
        {
            let mut intake = lock(&self.intake);
            let keys: HashSet<String> = found.iter().map(Found::key).collect();
            intake.timers.retain(|k, _| keys.contains(k));
            intake.skipping.retain(|k| keys.contains(k));
            for f in found {
                let Ok(line) = Cron::parse(&f.s.cron) else {
                    continue;
                };
                // A zone this machine does not know fires nothing; the list says why.
                let Ok(tz) = cron::zone(&f.s.tz) else {
                    continue;
                };
                let mut timer = intake.timers.remove(&f.key());
                let what = look(&mut timer, &f.spec(), now, |t| line.next_after(t, &tz));
                if let Some(t) = timer {
                    intake.timers.insert(f.key(), t);
                }
                if let Due::Fire(at) = what {
                    due.push((f, at));
                }
            }
        }
        for (f, at) in due {
            let who = f.key();
            if let Err(refused) = self.fire(&f, Some(at), &who) {
                eprintln!("workroom: {who} made no item: {}", refused.text);
            }
        }
    }

    /// The project a schedule's word names on this machine: the one project of the schedule's organization that
    /// carries it in the settings.
    /// Whether some project of the organization carries the word (one, or more than one).
    fn carried_in(&self, org: &str, word: &str) -> bool {
        let agents = self.agents();
        self.db(project_folder::all)
            .unwrap_or_default()
            .iter()
            .any(|p| {
                p["kind"] != chats::CHATS
                    && agents.intakes.get(p.folder()).is_some_and(|w| w == word)
                    && self.org_of_project(p) == org
            })
    }

    fn project_for(&self, org: &str, word: &str) -> Result<Value, String> {
        let agents = self.agents();
        let rows = self.db(project_folder::all).map_err(|r| r.text)?;
        let mut carrying: Vec<Value> = rows
            .into_iter()
            .filter(|p| {
                p["kind"] != chats::CHATS
                    && agents.intakes.get(p.folder()).is_some_and(|w| w == word)
                    && self.org_of_project(p) == org
            })
            .collect();
        match carrying.len() {
            1 => Ok(carrying.remove(0)),
            0 => Err(format!(
                "no project of the organization {org:?} carries the word {word:?} on this machine: give one of its projects \
                 the word, on the Schedules page or in the project's settings (workroom config project DIR set intake {word})"
            )),
            n => Err(format!(
                "{n} projects of the organization {org:?} carry the word {word:?}: only one may"
            )),
        }
    }

    /// The item a schedule or hook made last, and whether it has ended: it is merged or discarded, or in a final
    /// step of its workflow.
    fn last_made(&self, source: &str) -> Option<(Value, bool)> {
        let task = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT * FROM seen_tasks WHERE source = ?1 ORDER BY id DESC LIMIT 1",
                    params![source],
                )
            })
            .ok()??;
        let closed = TaskState::is_closed(&task);
        let in_final = self
            .version(task["workflow_sha"].as_str().unwrap_or(""))
            .ok()
            .and_then(|p| {
                super::task_facts::step_of(&p, task["step"].as_str().unwrap_or("")).cloned()
            })
            .is_some_and(|s| s["final"] == json!(true));
        Some((task, closed || in_final))
    }

    fn last_made_json(&self, source: &str) -> Value {
        match self.last_made(source) {
            Some((t, ended)) => {
                json!({"id": t["id"], "title": t["title"], "step": t["step"], "state": t["state"],
                "created_ts": t["created_ts"], "ended": ended})
            }
            None => Value::Null,
        }
    }

    /// A schedule fires: one new item, in the workflow as its file is now. `principal` is the schedule itself for
    /// the clock, `person` for "fire now".
    fn fire(&self, f: &Found, due: Option<i64>, principal: &str) -> R<Value> {
        // One firing at a time: the look at the last item and the making of the next are one step.
        let _one = lock(&self.firing);
        let who = f.key();
        if f.s.overlap == "skip" {
            if let Some((last, false)) = self.last_made(&who) {
                // Said once for each run of skips, not at every time the cron line names.
                if lock(&self.intake).skipping.insert(who.clone()) || principal == "person" {
                    self.happened(
                        &who,
                        "schedule.skip",
                        &f.subject(),
                        json!({"org": f.org, "workflow": f.workflow, "schedule": f.s.id, "principal": principal,
                            "due": due, "why": "the item it made last has not ended", "task": last["id"]}),
                    );
                }
                return Err(no(
                    409,
                    format!(
                        "the item this schedule made last (task {}) has not ended, and the schedule says overlap: skip",
                        last["id"]
                    ),
                ));
            }
        }
        // Also where the file says `overlap: allow`: they would only gather while the person has its agent paused.
        if let Some((last, false)) = self.last_made(&who) {
            let id = last["id"].as_i64().unwrap_or(0);
            if let Some(pause) = self.paused_in_line(id) {
                if lock(&self.intake).skipping.insert(who.clone()) || principal == "person" {
                    self.happened(
                        &who,
                        "schedule.skip",
                        &f.subject(),
                        json!({"org": f.org, "workflow": f.workflow, "schedule": f.s.id, "principal": principal,
                            "due": due, "why": "the item it made last waits for an agent that is paused", "task": id}),
                    );
                }
                return Err(no(
                    409,
                    format!(
                        "the item this schedule made last (task {id}) waits for {}, which you paused: start that agent again first",
                        pause.name
                    ),
                ));
            }
        }
        lock(&self.intake).skipping.remove(&who);
        let project = self
            .project_for(&f.org, &f.s.project)
            .map_err(|why| no(409, why))?;
        let mut body = json!({
            "project_id": project["id"],
            "title": f.s.title,
            "prompt": if f.s.prompt.trim().is_empty() { &f.s.title } else { &f.s.prompt },
            "workflow": f.workflow,
        });
        if !f.s.agent.is_empty() {
            body["agent"] = json!(f.s.agent);
        }
        if !f.s.step.is_empty() {
            body["step"] = json!(f.s.step);
        }
        let by = new_task::Made {
            parent: 0,
            for_task: 0,
            principal,
            source: &who,
            by: if principal == "person" {
                "fire"
            } else {
                "schedule"
            },
            hold: None,
        };
        let task = self.create_task_by(&body, &who, Some(by))?;
        if principal != "person" {
            let tid = task["id"].as_i64().unwrap_or(0);
            self.notice(notices::Notice {
                key: format!("made-{tid}"),
                kind: "made",
                task_id: tid,
                room_id: 0,
                title: format!(
                    "The schedule {} made “{}”",
                    f.s.id,
                    task["title"].as_str().unwrap_or("")
                ),
                body: format!("Workflow {}", f.workflow),
            });
        }
        let detail = json!({
            "org": f.org, "workflow": f.workflow, "workflow_sha": f.sha, "schedule": f.s.id, "principal": principal,
            "task": task["id"], "project": project["id"], "cron": f.s.cron,
            "tz": if f.s.tz.is_empty() { "UTC" } else { &f.s.tz }, "due": due, "overlap": f.s.overlap,
        });
        self.happened(&who, "schedule.fire", &f.subject(), detail);
        Ok(json!({"ok": true, "task": task}))
    }

    /// Every schedule as the files are now: when it fires next, the item it made last, and why it would make
    /// none, when it would not.
    pub fn schedules_view(&self) -> R<Value> {
        let on = self.agents().schedules_on;
        let at = crate::clock::clock();
        let rows: Vec<Value> = self
            .schedules_found()
            .iter()
            .map(|f| {
                let who = f.key();
                let zone = cron::zone(&f.s.tz);
                let timer = lock(&self.intake).timers.get(&who).cloned();
                let next = match (&zone, Cron::parse(&f.s.cron)) {
                    (Ok(tz), Ok(line)) => timer
                        .as_ref()
                        .filter(|t| t.spec == f.spec())
                        .map_or_else(|| line.next_after(at, tz), |t| t.next),
                    _ => None,
                };
                let project = self.project_for(&f.org, &f.s.project);
                let problem = zone.as_ref().err().cloned().map(Stands::from);
                let problem = problem.or_else(|| match &project {
                    Err(why) => Some(why.clone().into()),
                    // An agent it names is everybody's or the workflow's workspace's own (`workflows::check_in`).
                    Ok(p) => match self.may_be_used(&Put::workflow(&f.flow), p) {
                        Err(r) => Some(Stands::at(r.text, "project", "")),
                        Ok(()) if f.s.agent.is_empty() => self.new_tasks_refused(p, false),
                        Ok(()) => None,
                    },
                });
                let mut v = f.s.json();
                v["org"] = json!(f.org);
                v["workflow"] = json!(f.workflow);
                v["actor"] = json!(who);
                v["next_ts"] = json!(next);
                v["next"] = json!(next.map(cron::utc_text));
                v["fires"] = json!(on && problem.is_none() && next.is_some());
                v["problem"] = json!(problem.as_ref().map(|p| &p.text));
                v["change"] = json!(problem.and_then(|p| p.change));
                // Whether no project of its organization carries its word yet: the page then offers to give it one.
                v["needs_project"] =
                    json!(project.is_err() && !self.carried_in(&f.org, &f.s.project));
                v["project_id"] = project.map_or(Value::Null, |p| p["id"].clone());
                v["missed_ts"] = json!(timer.and_then(|t| t.missed));
                v["last"] = self.last_made_json(&who);
                // Where its items are made, and whether they start there or wait for someone to move them.
                v["lands"] = json!({"step": f.lands.0, "name": f.lands.1, "then": f.lands.2});
                v
            })
            .collect();
        Ok(json!({
            "on": on,
            "setting": crate::settings::INTAKE_SCHEDULES,
            "said": if on {
                "Schedules fire. A time that passes while Workroom is not running is not caught up."
            } else {
                "Schedules are off on this machine, so none fires: workroom config set intake.schedules on"
            },
            "schedules": rows,
        }))
    }

    /// The person fires a schedule now. It is the schedule that makes the item, as at its own time, and the
    /// person who set it off. Refused while schedules are off, as the clock's firing is.
    pub fn fire_schedule(&self, org: &str, workflow: &str, id: &str) -> R<Value> {
        if !self.agents().schedules_on {
            return Err(no(
                409,
                "schedules are off on this machine (intake.schedules), so none makes an item: workroom config set intake.schedules on",
            ));
        }
        let found = self
            .schedules_found()
            .into_iter()
            .find(|f| f.org == org && f.workflow == workflow && f.s.id == id)
            .ok_or_else(|| {
                no(
                    404,
                    format!("the workflow {workflow:?} of the organization {org:?} has no schedule {id:?} that can be used"),
                )
            })?;
        self.fire(&found, None, "person")
    }

    // ------------------------------------------------------------------ hooks

    /// What stands in the way of a hook making an item, as things are now: its project, its organization and its
    /// workflow. Gives the project.
    fn hook_project(&self, hook: &HookText) -> Result<Value, Stands> {
        let project = self
            .db(|c| project_folder::at(c, &hook.project))
            .map_err(|r| r.text)?
            .filter(|p| p["kind"] != chats::CHATS)
            .ok_or_else(|| format!("{} is not a project of this Workroom", hook.project))?;
        let org = self.org_of_project(&project);
        if !hook.org.is_empty() && hook.org != org {
            let text = format!(
                "the hook was made for the organization {:?}, and its project is in {org:?} now",
                hook.org
            );
            return Err(text.into());
        }
        if !hook.workflow.is_empty() {
            let l = self.load_workflow(&org, &hook.workflow).ok_or_else(|| {
                format!(
                    "the organization {org:?} has no workflow {:?}",
                    hook.workflow
                )
            })?;
            let w = l
                .usable()
                .map_err(|why| format!("the workflow {:?} cannot be used: {why}", hook.workflow))?;
            self.may_be_used(&Put::workflow(w), &project)
                .map_err(|r| Stands::at(r.text, "project", ""))?;
        }
        Ok(project)
    }

    fn hook_json(&self, id: &str, hook: &HookText) -> Value {
        let project = self.hook_project(hook);
        let has_key = hooks::read_key(&self.home, id).is_some();
        let n = lock(&self.intake).counters.of(id);
        let problem = match &project {
            Err(stands) => Some(stands.clone()),
            // What its items get where it does not say: a request would be refused with that.
            Ok(p) => self.new_tasks_refused(p, hook.workflow.is_empty()),
        };
        let problem = problem.or_else(|| {
            (!has_key).then(|| {
                "it has no key yet, so it takes nothing: POST /api/hooks/ID/secret makes one"
                    .to_string()
                    .into()
            })
        });
        json!({
            "id": id, "project": hook.project, "workflow": hook.workflow, "org": hook.org, "title": hook.title,
            "project_id": project.map_or(Value::Null, |p| p["id"].clone()),
            "path": format!("/hooks/{id}"),
            "has_key": has_key,
            "actor": hook_actor(id),
            "problem": problem.as_ref().map(|p| &p.text),
            "change": problem.as_ref().and_then(|p| p.change.as_ref()),
            "since_start": {"taken": n.taken, "refused": n.refused, "too_many": n.too_many,
                "last_refused_ts": n.last_refused, "last_refusal": n.last_refusal},
            "last": self.last_made_json(&hook_actor(id)),
        })
    }

    pub fn hooks_view(&self) -> R<Value> {
        let agents = self.agents();
        let unknown = lock(&self.intake).counters.of(hooks::UNKNOWN);
        Ok(json!({
            "start": if agents.hooks_run { "run" } else { "wait" },
            "setting": crate::settings::INTAKE_HOOKS_START,
            "said": if agents.hooks_run {
                "An item a hook makes runs its first step by itself."
            } else {
                "An item a hook makes waits for you: its first step runs when you let it go."
            },
            "limits": {"body_bytes": hooks::MAX_BODY, "per_minute": hooks::PER_MINUTE, "tolerance_secs": hooks::TOLERANCE},
            "unknown_since_start": {"refused": unknown.refused, "too_many": unknown.too_many},
            "hooks": agents.hooks.iter().map(|(id, h)| self.hook_json(id, h)).collect::<Vec<_>>(),
        }))
    }

    /// A hook's table as a request to make or change one says it: the project by its number here, a workflow of
    /// that project's organization, and a pointer to the title.
    fn hook_from(&self, body: &Value, before: Option<&HookText>) -> R<HookText> {
        let word = |key: &str, was: &str| match &body[key] {
            Value::String(s) => Ok(s.trim().to_string()),
            Value::Null => Ok(was.to_string()),
            _ => Err(no(400, format!("{key} is text"))),
        };
        let mut hook = before.cloned().unwrap_or_default();
        if let Some(n) = body["project_id"].as_i64() {
            let project = self.row("projects", n).map_err(named_in_body)?;
            if project["kind"] == chats::CHATS {
                return Err(no(400, "a hook makes its items in a project of yours"));
            }
            hook.project = project.folder().to_string();
            // The organization it is made for is its project's now. A project put in another one later stops
            // the hook until the person has looked at it again.
            hook.org = self.org_of_project(&project);
        } else if before.is_none() {
            return Err(no(
                400,
                "say which project its items are made in: {\"project_id\": N}",
            ));
        }
        hook.workflow = word("workflow", &hook.workflow)?;
        hook.title = word("title", &hook.title)?;
        if !hook.workflow.is_empty() && !workflows::word_ok(&hook.workflow) {
            return Err(no(400, "workflow is a workflow's id"));
        }
        if !hook.title.is_empty() && !hooks::pointer_ok(&hook.title) {
            return Err(no(
                400,
                "title is a JSON pointer into the request's body, such as /issue/title",
            ));
        }
        self.hook_project(&hook).map_err(|why| no(400, why.text))?;
        Ok(hook)
    }

    /// Write a hook's table to the settings file, or take it out, and say so in the record.
    pub(super) fn hook_save(&self, id: &str, new: Option<&HookText>, action: &str) -> R<()> {
        // The organization's files first, then the settings file, as every change that needs both takes them: its workflow
        // is not given to another workspace between this look and the save (`given.rs`).
        let _files = lock(&agents_page::SAVING_ORG_FILES);
        let _one = lock(&SAVING_SETTINGS);
        if let Some(hook) = new.filter(|h| !h.workflow.is_empty()) {
            let project = self
                .db(|c| project_folder::at(c, &hook.project))?
                .ok_or_else(|| bad_input("its project is gone"))?;
            let root = crate::orgs::root().unwrap_or_default();
            let org = self.org_of_project(&project);
            let w = workflows::named_usable(&root, &org, &hook.workflow).map_err(bad_input)?;
            self.may_be_used(&Put::workflow(&w), &project)?;
        }
        let before = Settings::load().map_err(unusable)?;
        let was = before.hook_text(id);
        match (action, &was) {
            ("hook.add", Some(_)) => {
                return Err(no(
                    409,
                    format!(
                        "there is a hook {id:?} already: change it, or give this one another id"
                    ),
                ))
            }
            // A key left by a hook of this name that was taken out of the file by hand is not this one's.
            ("hook.add", None) => hooks::remove_key(&self.home, id),
            ("hook.change" | "hook.remove", None) => return Err(not_found("hook", id)),
            _ => {}
        }
        let mut after = before.clone();
        after.put_hook(id, new);
        let table = |h: &HookText| json!({"project": h.project, "workflow": h.workflow, "org": h.org, "title": h.title});
        self.save_settings(
            &before,
            &after,
            settings_page::SettingsChange {
                check_key: None,
                action,
                subject: &format!("hook/{id}"),
                detail: json!({"id": id, "hook": new.map(table), "was": was.as_ref().map(table),
                    "principal": "person"}),
            },
        )?;
        Ok(())
    }

    fn hook_id(id: &str) -> R<&str> {
        if hooks::id_ok(id) {
            Ok(id)
        } else {
            Err(no(
                400,
                "a hook's id is a lower-case letter, then lower-case letters, digits and dashes",
            ))
        }
    }

    /// A new hook. It takes nothing until it has a key (`new_hook_key`).
    pub fn add_hook(&self, body: &Value) -> R<Value> {
        let id = Self::hook_id(body["id"].as_str().unwrap_or("").trim())?.to_string();
        if self.agents().hooks.contains_key(&id) {
            return Err(no(
                409,
                format!("there is a hook {id:?} already: change it, or give this one another id"),
            ));
        }
        let hook = self.hook_from(body, None)?;
        self.hook_save(&id, Some(&hook), "hook.add")?;
        self.emit(0, 0, "state", json!({"hook": id}));
        Ok(json!({"ok": true, "hook": self.hook_json(&id, &hook)}))
    }

    pub fn change_hook(&self, id: &str, body: &Value) -> R<Value> {
        let id = Self::hook_id(id)?;
        let before = self
            .agents()
            .hooks
            .get(id)
            .cloned()
            .ok_or_else(|| not_found("hook", id))?;
        let hook = self.hook_from(body, Some(&before))?;
        if hook != before {
            self.hook_save(id, Some(&hook), "hook.change")?;
        }
        self.emit(0, 0, "state", json!({"hook": id}));
        Ok(json!({"ok": true, "hook": self.hook_json(id, &hook)}))
    }

    /// A hook taken away: its table, its key, and what was kept of its requests. Items it made stay.
    pub fn remove_hook(&self, id: &str) -> R<Value> {
        let id = Self::hook_id(id)?;
        self.hook_save(id, None, "hook.remove")?;
        hooks::remove_key(&self.home, id);
        lock(&self.intake).counters.forget(id);
        // A hook made under this id again has no key, and the making of one forgets them (`new_hook_key`).
        self.save_may_lose("that a removed hook's requests are forgotten", |c| {
            db::exec(c, "DELETE FROM hook_seen WHERE hook = ?1", params![id]).map(|_| ())
        });
        self.emit(0, 0, "state", json!({"hook": id}));
        Ok(json!({"ok": true}))
    }

    /// Make a hook's key, in place of any it had, and give it this once. It is kept in a file of the data folder
    /// that only its owner reads; the record says that a key was made, never the key.
    pub fn new_hook_key(&self, id: &str) -> R<Value> {
        let id = Self::hook_id(id)?;
        if !self.agents().hooks.contains_key(id) {
            return Err(not_found("hook", id));
        }
        let had = hooks::read_key(&self.home, id).is_some();
        let key = hooks::new_key().map_err(|e| no(500, e))?;
        // The record first: a key that is not in it is not made.
        self.rec(
            "person",
            "hook.secret",
            &format!("hook/{id}"),
            json!({"id": id, "replaced": had, "principal": "person"}),
        )
        .map_err(|e| {
            no(
                500,
                format!("no key was made: the record could not be written ({e})"),
            )
        })?;
        // The ids taken under the old key are forgotten, as when the hook is removed: a sender given a new key may
        // count its ids from the start again, and its requests would be answered as taken already and lost. A
        // request signed with the old key is refused by its signature, so nothing old is taken twice. Both in one step:
        // while the old key holds, what was taken under it stays known.
        let _one = lock(&self.firing);
        let mut written = false;
        let done = self.db(|c| {
            let kept = |e| format!("what was taken before could not be forgotten ({e})");
            let tx = db::write_tx(c).map_err(kept)?;
            db::exec(&tx, "DELETE FROM hook_seen WHERE hook = ?1", params![id]).map_err(kept)?;
            hooks::write_key(&self.home, id, &key)?;
            written = true;
            tx.commit().map_err(|e| kept(e.to_string()))
        });
        if let Err(e) = done {
            if !written {
                let why = "no new key was given, and one there was still holds";
                return Err(no(500, format!("{why}: {}. Try again", e.text)));
            }
            // The new key holds, so it is given all the same. The old ids simply run out: forgotten later, they could
            // take ids with them that were taken under the new key.
            let what = format!("that hook {id} forgets what its old key took");
            self.unsaved.lost(&what, &e.text);
        }
        Ok(json!({
            "ok": true, "id": id, "secret": key, "replaced": had,
            "said": "This is shown once. Give it to the sender; Workroom keeps it and never shows it again. A new one takes its place.",
        }))
    }

    /// The hook and the time of a request its key signed, by what holds now; else the refusal, counted. It came at `at`.
    fn hook_let_in(
        &self,
        id: &str,
        (msg_id, timestamp, signatures): (Option<&str>, Option<&str>, Option<&str>),
        body: &[u8],
        at: i64,
    ) -> Result<(HookText, i64), (u16, Value)> {
        let hook = Some(id)
            .filter(|id| hooks::id_ok(id))
            .and_then(|id| self.agents().hooks.get(id).cloned());
        // An id nobody made is counted under one name, so made-up ids fill nothing.
        let name = if hook.is_some() { id } else { hooks::UNKNOWN };
        let refuse = |why: &'static str| {
            lock(&self.intake).counters.refused(name, why, at);
            // The same words whatever was wrong: a sender without the key learns nothing from them.
            Err((401, json!({"error": "not taken"})))
        };
        if body.len() > hooks::MAX_BODY {
            lock(&self.intake).counters.refused(name, "too large", at);
            return Err((413, json!({"error": "the request is too large"})));
        }
        let Some(hook) = hook else {
            return refuse("no such hook");
        };
        let Some(key) = hooks::read_key(&self.home, id) else {
            return refuse("the hook has no key");
        };
        let sent = match hooks::verify(&key, msg_id, timestamp, signatures, body, at) {
            Ok(sent) => sent,
            Err(Bad::Headers) => return refuse("headers"),
            Err(Bad::Time) => return refuse("time"),
            Err(Bad::Signature) => return refuse("signature"),
        };
        Ok((hook, sent))
    }

    /// `POST /hooks/ID`: a request from outside. Gives the answer's status and body. See the head of this file
    /// for what is promised; the order here is the order of the guards.
    pub fn hook_receive(
        &self,
        id: &str,
        msg_id: Option<&str>,
        timestamp: Option<&str>,
        signatures: Option<&str>,
        body: &[u8],
    ) -> (u16, Value) {
        let at = now();
        let look = || self.hook_let_in(id, (msg_id, timestamp, signatures), body, at);
        if let Err(refused) = look() {
            return refused;
        }
        // Only a request signed with the hook's key counts toward its limit, so that requests without the key,
        // however many, never keep the real sender out.
        if !lock(&self.intake).counters.admit(id, at) {
            return (
                429,
                json!({"error": "too many requests for this hook; try again in a minute"}),
            );
        }
        let msg_id = msg_id.unwrap_or("");
        let who = hook_actor(id);
        // From here on the sender holds the key. One request at a time: the look for its id and the making of
        // its item are one step.
        let _one = lock(&self.firing);
        // What holds now lets it in and says where its item goes: the key or the hook may have changed while it waited.
        let (hook, sent) = match look() {
            Ok(now) => now,
            Err(refused) => return refused,
        };
        // This request's own, it may be, which goes together with the id it was taken under.
        if self.unsaved.waits(new_task::NOT_MADE) {
            let why =
                "a task that could not be made is still to be taken away: send this again later";
            return (500, json!({"error": why}));
        }
        let seen = self.db(|c| {
            db::exec(c, "DELETE FROM hook_seen WHERE expires < ?1", params![at])?;
            db::one(
                c,
                "SELECT task_id FROM hook_seen WHERE hook = ?1 AND msg_id = ?2",
                params![id, msg_id],
            )
        });
        match seen {
            Ok(None) => {}
            // The sender did not hear the first answer and sent it again: it is told it was taken, and nothing
            // more is made.
            Ok(Some(first)) => {
                return (
                    200,
                    json!({"ok": true, "duplicate": true, "task": first["task_id"]}),
                )
            }
            Err(e) => return (500, json!({"error": e.text})),
        }
        let unplaced = |status: u16, why: String| {
            lock(&self.intake)
                .counters
                .refused(id, "could not be placed", at);
            self.happened(
                &who,
                "hook.refuse",
                &format!("hook/{id}"),
                json!({"id": id, "principal": who, "msg_id": msg_id, "sent_ts": sent, "bytes": body.len(),
                    "body_sha256": ledger::hex::sha256_hex(String::from_utf8_lossy(body).as_bytes()), "why": clip(&why, 1500)}),
            );
            (status, json!({"error": why}))
        };
        let project = match self.hook_project(&hook) {
            Ok(p) => p,
            Err(why) => return unplaced(409, why.text),
        };
        let mark = match crate::password::random_hex::<8>() {
            // leak-gate: allow password module call, no secret
            Ok(mark) => mark,
            Err(e) => return (500, json!({"error": e})),
        };
        let run = self.agents().hooks_run;
        let mut task_body = json!({
            "project_id": project["id"],
            "title": hooks::title_of(id, &hook.title, body, msg_id),
            "prompt": hooks::prompt_of(id, &mark, body),
        });
        if !hook.workflow.is_empty() {
            task_body["workflow"] = json!(hook.workflow);
        }
        let by = new_task::Made {
            parent: 0,
            for_task: 0,
            principal: &who,
            source: &who,
            by: "hook",
            hold: (!run).then(|| {
                format!(
                    "This item came from outside, by the hook {id}. Nothing of its step runs until you have read it \
                     and let it go."
                )
            }),
        };
        // Kept with the task, for as long as the sender may send it again, each time signed at a new time: not only for
        // as long as a request of this time would be taken.
        let request = (id, msg_id, sent.max(at) + hooks::SEEN_SECS);
        let task = match self.create_task_for(&task_body, &who, Some(by), Some(request)) {
            Ok(t) => t,
            Err(refused) => {
                return unplaced(if refused.status >= 500 { 500 } else { 409 }, refused.text)
            }
        };
        self.happened(
            &who,
            "hook.receive",
            &format!("hook/{id}"),
            json!({"id": id, "principal": who, "task": task["id"], "msg_id": msg_id, "sent_ts": sent,
                "bytes": body.len(), "body_sha256": ledger::hex::sha256_hex(String::from_utf8_lossy(body).as_bytes()),
                "held": !run, "workflow": task["workflow"], "workflow_sha": task["workflow_sha"]}),
        );
        let tid = task["id"].as_i64().unwrap_or(0);
        self.notice(notices::Notice {
            key: format!("made-{tid}"),
            kind: "made",
            task_id: tid,
            room_id: 0,
            title: format!(
                "The webhook {id} made “{}”",
                task["title"].as_str().unwrap_or("")
            ),
            body: if run {
                String::new()
            } else {
                "It waits for you to read it and let it in.".to_string()
            },
        });
        lock(&self.intake).counters.taken(id);
        (200, json!({"ok": true, "task": task["id"], "held": !run}))
    }

    /// A request to a hook was refused from its head, its body not read: it declared more than a hook takes (`why` is
    /// "too large"), or did not say how long it is ("no length"). Counted, as any refused one. It is not signed as far
    /// as anyone knows, so it uses up nothing of the hook's limit, which is for signed requests.
    pub(crate) fn hook_unread(&self, id: &str, why: &'static str) {
        let name = if self.has_hook(id) {
            id
        } else {
            hooks::UNKNOWN
        };
        lock(&self.intake).counters.refused(name, why, now());
    }

    /// Is there a hook of this id? Asked before a request's body is read: only a hook that is there takes a hook's
    /// size of body.
    pub(crate) fn has_hook(&self, id: &str) -> bool {
        hooks::id_ok(id) && self.agents().hooks.contains_key(id)
    }

    /// Are there hooks at all? Asked before a request from another account of this machine is read.
    pub(crate) fn has_hooks(&self) -> bool {
        !self.agents().hooks.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_schedule_owes_nothing_from_before_it_was_seen_and_lets_a_late_time_pass() {
        let line = Cron::parse("0 * * * *").unwrap();
        let next = |t: i64| line.next_after(t, &jiff::tz::TimeZone::UTC);
        let noon = cron::utc(2026, 3, 2, 12, 0);
        let mut timer = None;
        // First seen at 12:30: the 12:00 that passed is not owed.
        assert_eq!(look(&mut timer, "a", noon + 1800, next), Due::No);
        assert_eq!(timer.as_ref().unwrap().next, Some(noon + 3600));
        assert_eq!(look(&mut timer, "a", noon + 3599, next), Due::No);
        // At its time, and a little after it: it fires once.
        assert_eq!(
            look(&mut timer, "a", noon + 3603, next),
            Due::Fire(noon + 3600)
        );
        assert_eq!(look(&mut timer, "a", noon + 3608, next), Due::No);
        assert_eq!(timer.as_ref().unwrap().next, Some(noon + 7200));
        // The machine slept through 14:00, 15:00 and 16:00 and woke at 16:20: none is caught up.
        assert_eq!(
            look(&mut timer, "a", noon + 4 * 3600 + 1200, next),
            Due::Missed(noon + 7200)
        );
        assert_eq!(timer.as_ref().unwrap().missed, Some(noon + 7200));
        assert_eq!(look(&mut timer, "a", noon + 4 * 3600 + 1205, next), Due::No);
        assert_eq!(
            look(&mut timer, "a", noon + 5 * 3600, next),
            Due::Fire(noon + 5 * 3600)
        );
        // Late by no more than the grace: it still fires.
        assert_eq!(
            look(&mut timer, "a", noon + 6 * 3600 + GRACE, next),
            Due::Fire(noon + 6 * 3600)
        );
        // The line was changed in its file: the next time is worked out again, and nothing is owed.
        assert_eq!(look(&mut timer, "b", noon + 9 * 3600, next), Due::No);
        assert_eq!(timer.as_ref().unwrap().next, Some(noon + 10 * 3600));
    }

    /// docs/workflows.md: a time is let pass when it "is more than five minutes old when it next looks".
    #[test]
    fn after_a_sleep_a_time_of_two_minutes_ago_fires_though_older_ones_passed() {
        let line = Cron::parse("0 9 * * *").unwrap();
        let next = |t: i64| line.next_after(t, &jiff::tz::TimeZone::UTC);
        let nine = |day| cron::utc(2026, 3, day, 9, 0);
        let mut timer = None;
        // Seen on Friday; the lid is closed until Monday, 09:02.
        assert_eq!(look(&mut timer, "a", nine(6) + 3600, next), Due::No);
        assert_eq!(
            look(&mut timer, "a", nine(9) + 120, next),
            Due::Fire(nine(9))
        );
        assert_eq!(timer.as_ref().unwrap().next, Some(nine(10)));
    }

    /// The machine began with a clock two hours ahead (one kept in local time), which was put right a minute later.
    #[test]
    fn a_clock_that_was_ahead_and_is_put_right_does_not_skip_the_days_time() {
        let line = Cron::parse("0 9 * * *").unwrap();
        let next = |t: i64| line.next_after(t, &jiff::tz::TimeZone::UTC);
        let nine = cron::utc(2026, 3, 9, 9, 0);
        let mut timer = None;
        // It is 08:30, and the clock says 10:30.
        assert_eq!(look(&mut timer, "a", nine + 5400, next), Due::No);
        assert_eq!(look(&mut timer, "a", nine - 1740, next), Due::No);
        assert_eq!(look(&mut timer, "a", nine + 3, next), Due::Fire(nine));
    }

    /// A clock that is put right by seconds, as every machine's is now and then, does nothing twice and forgets nothing.
    #[test]
    fn a_small_correction_of_the_clock_fires_nothing_twice() {
        let line = Cron::parse("0 9 * * *").unwrap();
        let next = |t: i64| line.next_after(t, &jiff::tz::TimeZone::UTC);
        let nine = |day| cron::utc(2026, 3, day, 9, 0);
        let mut timer = None;
        assert_eq!(look(&mut timer, "a", nine(9) - 60, next), Due::No);
        assert_eq!(look(&mut timer, "a", nine(9) - 70, next), Due::No);
        assert_eq!(look(&mut timer, "a", nine(9) + 1, next), Due::Fire(nine(9)));
        for after in [-20, -25, 2, -1, 4] {
            assert_eq!(look(&mut timer, "a", nine(9) + after, next), Due::No);
            assert_eq!(timer.as_ref().unwrap().next, Some(nine(10)));
        }
    }

    /// What counts is how much the clock was put back in all, and not how far it is before the time that fired.
    #[test]
    fn corrections_one_after_another_fire_nothing_twice_until_they_are_a_wrong_clock_put_right() {
        let line = Cron::parse("0 9 * * *").unwrap();
        let next = |t: i64| line.next_after(t, &jiff::tz::TimeZone::UTC);
        let nine = cron::utc(2026, 3, 9, 9, 0);
        let fired = || {
            let mut timer = None;
            assert_eq!(look(&mut timer, "a", nine - 60, next), Due::No);
            assert_eq!(look(&mut timer, "a", nine + 2, next), Due::Fire(nine));
            timer
        };
        let mut timer = fired();
        for after in [-200, -400, 2, -400, 3] {
            assert_eq!(look(&mut timer, "a", nine + after, next), Due::No, "twice");
        }
        // Half an hour at once, or in steps: it fired by a wrong clock.
        for steps in [&[-1800][..], &[-600, -1200, -1800]] {
            let mut timer = fired();
            for after in steps {
                assert_eq!(look(&mut timer, "a", nine + after, next), Due::No);
            }
            assert_eq!(look(&mut timer, "a", nine + 1, next), Due::Fire(nine));
        }
    }

    /// Times let pass by a clock that was far ahead were not missed: they are still to come.
    #[test]
    fn what_a_clock_that_was_ahead_let_pass_is_not_missed_once_it_is_put_right() {
        let line = Cron::parse("0 9 * * *").unwrap();
        let next = |t: i64| line.next_after(t, &jiff::tz::TimeZone::UTC);
        let nine = cron::utc(2026, 3, 9, 9, 0);
        let mut timer = None;
        assert_eq!(look(&mut timer, "a", nine - 1800, next), Due::No);
        assert_eq!(look(&mut timer, "a", nine + 5400, next), Due::Missed(nine));
        assert_eq!(look(&mut timer, "a", nine - 1740, next), Due::No);
        assert_eq!(timer.as_ref().unwrap().next, Some(nine));
        assert_eq!(timer.as_ref().unwrap().missed, None);
        assert_eq!(look(&mut timer, "a", nine + 3, next), Due::Fire(nine));
    }

    /// The same where it is put right to a few minutes before the time, which did not fire and so is not done.
    #[test]
    fn a_time_let_pass_by_a_wrong_clock_fires_also_when_it_is_put_right_shortly_before() {
        let line = Cron::parse("0 9 * * *").unwrap();
        let next = |t: i64| line.next_after(t, &jiff::tz::TimeZone::UTC);
        let nine = cron::utc(2026, 3, 9, 9, 0);
        let mut timer = None;
        assert_eq!(look(&mut timer, "a", nine - 300, next), Due::No);
        assert_eq!(look(&mut timer, "a", nine + 3600, next), Due::Missed(nine));
        assert_eq!(look(&mut timer, "a", nine - 200, next), Due::No);
        let t = timer.clone().unwrap();
        assert_eq!((t.next, t.missed), (Some(nine), None), "still to come");
        assert_eq!(look(&mut timer, "a", nine + 3, next), Due::Fire(nine));
    }

    /// Of several times within the five minutes the newest fires, once, and the rest are let pass.
    #[test]
    fn of_several_recent_times_only_the_newest_fires() {
        let line = Cron::parse("* * * * *").unwrap();
        let next = |t: i64| line.next_after(t, &jiff::tz::TimeZone::UTC);
        let noon = cron::utc(2026, 3, 2, 12, 0);
        let mut timer = None;
        assert_eq!(look(&mut timer, "a", noon - 30, next), Due::No);
        let woke = noon + 3600 + 10;
        assert_eq!(look(&mut timer, "a", woke, next), Due::Fire(noon + 3600));
        assert_eq!(timer.as_ref().unwrap().missed, Some(noon));
        assert_eq!(look(&mut timer, "a", woke + 5, next), Due::No);
    }

    /// The hour that comes twice in autumn: the clock the machine counts by does not go back in it.
    #[test]
    fn a_time_in_the_hour_that_comes_twice_fires_once() {
        let line = Cron::parse("30 2 * * *").unwrap();
        let Ok(tz) = cron::zone("Europe/Berlin") else {
            return;
        };
        let next = |t: i64| line.next_after(t, &tz);
        // 02:30 in summer time; an hour later the clocks on the wall say 02:30 again.
        let first = cron::utc(2026, 10, 25, 0, 30);
        let mut timer = None;
        assert_eq!(look(&mut timer, "a", first - 60, next), Due::No);
        assert_eq!(look(&mut timer, "a", first + 2, next), Due::Fire(first));
        assert_eq!(look(&mut timer, "a", first + 3602, next), Due::No);
        // A small correction within it changes nothing.
        assert_eq!(look(&mut timer, "a", first + 3590, next), Due::No);
        assert_eq!(look(&mut timer, "a", first + 3610, next), Due::No);
    }
}
