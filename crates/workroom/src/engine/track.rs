//! The track record of agents (`crate::track`) as the engine keeps it up and gives it out: `GET /api/track-record`.
//!
//! An answer is read and counted on a connection of its own, so neither the page's regular requests nor anything that
//! writes waits for it. The events since the last look are read first; what older turns need is filled in beside a
//! start, when there are any, and an answer that comes before that is done says so (`counting`).

use std::time::Instant;

use rusqlite::OpenFlags;

use super::*;
use crate::agent_files::Listed;
use crate::track::count::{self, By, Subject};
use crate::track::{self, marks, older};

/// How long an answer waits for events not read yet, before it says that the counting goes on.
const PATIENCE: Duration = Duration::from_millis(1500);

/// What `GET /api/track-record` may ask, from its query.
#[derive(Default)]
pub struct Asked<'a> {
    pub org: Option<&'a str>,
    pub by: Option<&'a str>,
    /// Only tasks worked on in the last so many days; none for all of them.
    pub days: Option<&'a str>,
    pub agent: Option<&'a str>,
    pub life: Option<&'a str>,
    pub login: Option<&'a str>,
    pub unknown: bool,
    pub workflow: Option<&'a str>,
    pub step: Option<&'a str>,
}

/// Whether an organization has an agent's file of that id which cannot be read.
fn unread(org: &str, id: &str) -> bool {
    crate::orgs::root()
        .and_then(|root| crate::agent_files::find(&crate::orgs::agents_of(&root, org), id))
        .is_some_and(|a| a.agent.is_err())
}

impl Engine {
    // What is noted of an agent's file, where it is read or written anyway. A failure is said and stops nothing: the
    // version is then not known.

    /// The version of its file a named agent runs with from now on, as a task's `agent_file` holds it. It is looked at
    /// first: what the page reads waits for a write only where a changed file is to be noted.
    pub(super) fn agent_file_now(&self, org: &str, a: &crate::agent_files::NamedAgent) -> String {
        let kept = self.db(|c| track::kept_version(c, org, a)).ok().flatten();
        kept.or_else(|| self.noted(|c| track::note_version(c, org, a, false, now())))
            .map_or_else(String::new, |id| id.to_string())
    }

    pub(super) fn agent_was_added(&self, org: &str, a: &crate::agent_files::NamedAgent) {
        self.noted(|c| track::note_version(c, org, a, true, now()));
    }

    pub(super) fn agent_was_removed(&self, org: &str, id: &str) {
        self.noted(|c| track::note_removed(c, org, id, now()));
    }

    pub(super) fn org_was_removed(&self, org: &str) {
        self.noted(|c| track::note_org_removed(c, org, now()));
    }

    fn noted<T>(&self, f: impl FnOnce(&Connection) -> Result<T, String>) -> Option<T> {
        page_reads::writing(|| self.db(f))
            .map_err(|e| eprintln!("workroom: an agent's version is not kept: {}", e.text))
            .ok()
    }

    /// Every agent file as it is now: one changed or removed by hand is seen here.
    pub(super) fn note_agent_folders(&self, org: Option<&str>) {
        let Some(root) = crate::orgs::root() else {
            return;
        };
        let note = |org: &str, agents: &[Listed]| {
            self.noted(|c| track::note_folder(c, org, agents, now()));
        };
        match org {
            // Its own folder alone. One that is not there says nothing of its agents, but for the built-in one's.
            Some(org)
                if org == crate::orgs::DEFAULT || crate::orgs::folder_of(&root, org).is_dir() =>
            {
                note(
                    org,
                    &crate::agent_files::list(&crate::orgs::agents_of(&root, org)),
                );
            }
            Some(_) => {}
            None => {
                for o in crate::orgs::list(&root) {
                    note(&o.id, &o.agents);
                }
                // One whose folder is not there has no agent: each of its files is gone.
                for org in self.noted(track::orgs).unwrap_or_default() {
                    if org != crate::orgs::DEFAULT && !crate::orgs::folder_of(&root, &org).is_dir()
                    {
                        note(&org, &[]);
                    }
                }
            }
        }
    }

    /// Which agent of its id a file is now ([`track::life_now`]), given the file as it was just read: one removed and
    /// made again is another. What the file says is noted first.
    pub(super) fn life_of(&self, org: &str, file: &Listed) -> R<i64> {
        if let Ok(a) = &file.agent {
            self.agent_file_now(org, a);
        }
        self.life_seen(org, &file.id, file.agent.is_err())
            .ok_or_else(|| not_found("named agent", &file.id))
    }

    /// The same as it was last seen: none for one that is not known. `unread`: its file is there and cannot be read.
    pub(super) fn life_seen(&self, org: &str, id: &str, unread: bool) -> Option<i64> {
        let versions = self.db(|c| track::versions(c, org, id)).ok()?;
        track::life_now(&versions, unread)
    }

    /// At a start, before anything starts a turn: where older work ends, and the agents as they are; then, beside it,
    /// what older turns need and the events not read yet.
    pub(super) fn start_track(self: &Arc<Self>) {
        let record =
            std::fs::metadata(crate::paths::record_file(&self.home)).map_or(0, |m| m.len());
        let begun = self.db(|c| {
            let begun = older::begin(c, record, now())?;
            // Stopped between the two, the next start has the same turns to fill in, and comes here again.
            if let Some(b) = &begun {
                who_runs::forget_file_version(c, b.seen, b.to)
                    .map_err(|e| format!("database: {e}"))?;
            }
            Ok::<_, String>(begun)
        });
        self.finish_cut_note_changes();
        self.note_agent_folders(None);
        let me = Arc::clone(self);
        let _ = std::thread::Builder::new()
            .name("track-record".into())
            .spawn(move || {
                let done = begun
                    .map_err(|e| e.text)
                    .and_then(|begun| begun.map_or(Ok(()), |b| me.fill_older_turns(&b)))
                    .and_then(|()| me.read_marks(None));
                if let Err(e) = done {
                    eprintln!("workroom: the agents' track record is not complete: {e}");
                }
            });
    }

    fn track_reader(&self) -> Result<Connection, String> {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        Connection::open_with_flags(crate::paths::db_file(&self.home), flags)
            .and_then(|c| c.busy_timeout(Duration::from_secs(5)).map(|()| c))
            .map_err(|e| format!("database: {e}"))
    }

    fn fill_older_turns(&self, begun: &older::Begun) -> Result<(), String> {
        let c = self.track_reader()?;
        let write = |f: &dyn Fn(&Connection) -> Result<i64, String>| self.db(f).map_err(|e| e.text);
        // An agent's lives first: a turn is given one of them.
        if let Some(upto) = begun.record {
            let history = older::history(&crate::paths::record_file(&self.home), upto)?;
            write(&|c| older::keep_history(c, &history).map(|()| 0))?;
        }
        let mut whole = HashSet::new();
        if let Some(mut line) = older::lines_before(&c, begun)? {
            while let Some((turns, to)) = older::whole_turns(&c, line)? {
                whole.extend(turns);
                line = to;
            }
        }
        let mut turn = begun.after;
        loop {
            let filled = older::next(&c, turn, begun.to, &whole, &|id| self.account_name(id))?;
            if filled.is_empty() {
                break;
            }
            turn = write(&|c| older::keep(c, &filled, now()))?;
        }
        write(&|c| older::unmetered(c, begun).map(|()| 0))?;
        write(&|c| older::set_done(c, begun, now()).map(|()| 0))?;
        Ok(())
    }

    /// Read the events nobody has read yet; not longer than `until`. Whether all of them are read.
    fn read_marks(&self, until: Option<Instant>) -> Result<bool, String> {
        let c = self.track_reader()?;
        loop {
            let batch = marks::next(&c)?;
            self.db(|c| marks::keep(c, &batch, now()))
                .map_err(|e| e.text)?;
            if batch.end {
                return Ok(true);
            }
            if until.is_some_and(|t| Instant::now() >= t) {
                return Ok(false);
            }
        }
    }

    /// `GET /api/track-record`: the short numbers of all agents, workflows or steps of an organization, or the whole
    /// record of the one asked for.
    pub fn track_record(&self, asked: &Asked) -> R<Value> {
        let failed = |e: String| no(500, e);
        let org = asked.org.unwrap_or(crate::names::DEFAULT_ORG);
        super::orgs::usable(org)?;
        let by = asked.by.unwrap_or(match (asked.workflow, asked.step) {
            (_, Some(_)) => "step",
            (Some(_), None) => "workflow",
            _ => "agent",
        });
        let is_pattern = by == "pattern";
        let by = if is_pattern {
            None
        } else {
            Some(By::parse(by).ok_or_else(|| no(400, "by is agent, workflow, step or pattern"))?)
        };
        let days: Option<i64> = asked
            .days
            .map(|d| track::patterns::parse_days(d).map_err(|e| no(400, e)))
            .transpose()?;
        let since = days.map_or(0, |d| now() - d * 86_400);
        if !is_pattern {
            self.note_agent_folders(Some(org));
        }
        let all_read = self
            .read_marks(Some(Instant::now() + PATIENCE))
            .map_err(failed)?;
        let conn = self.track_reader().map_err(failed)?;
        // All of one answer is of one moment.
        let c = conn
            .unchecked_transaction()
            .map_err(|e| no(500, format!("database: {e}")))?;
        let counting = !all_read || !older::done(&c).map_err(failed)?;
        let Some(by) = by else {
            let downs = track::turn_times::record_downs(&crate::paths::record_file(&self.home))
                .map_err(failed)?;
            let placing = page_reads::reading(|| self.placed())?;
            return track::patterns::answer(&c, org, days, now(), counting, &downs, |id| {
                placing.of_task(id).map(str::to_string)
            })
            .map_err(failed);
        };
        let mut answer = match self.track_subject(&c, asked, org)? {
            None => {
                let work = count::load(&c, since).map_err(failed)?;
                let rows = count::all(&work, org, by, since);
                self.track_rows(&c, org, rows).map_err(failed)?
            }
            Some(who) => {
                let agent = matches!(who, Subject::Agent { .. });
                // The change of an agent is looked at over all its work, whatever the period.
                let work = count::load(&c, if agent { 0 } else { since }).map_err(failed)?;
                let mut one = count::record(&work, org, by, &who, since);
                for m in one["by_model"].as_array_mut().into_iter().flatten() {
                    let name = AgentKind::parse(m["kind"].as_str()).map(|k| k.name());
                    m["kind_name"] = json!(name.unwrap_or(m["kind"].as_str().unwrap_or("")));
                }
                if let Subject::Agent { id, life } = &who {
                    one["changes"] = count::changes(&c, &work, org, id, *life).map_err(failed)?;
                }
                one["who"] = self.track_name(&c, org, &who).map_err(failed)?;
                self.track_tasks(org, &mut one)?;
                one
            }
        };
        answer["org"] = json!(org);
        answer["days"] = json!(days);
        answer["counting"] = json!(counting);
        Ok(answer)
    }

    /// Work stays with the organization it was done in. What a task and its project are called goes where the project
    /// went: one that is in another organization by now has its number alone, as on the Usage page.
    fn track_tasks(&self, org: &str, one: &mut Value) -> R<()> {
        let placing = page_reads::reading(|| self.placed())?;
        for task in one["tasks"].as_array_mut().into_iter().flatten() {
            if task["id"].as_i64().and_then(|t| placing.of_task(t)) != Some(org) {
                task["title"] = json!("");
                task["project"] = json!("");
                task["project_id"] = Value::Null;
                task["elsewhere"] = json!(true);
            }
        }
        Ok(())
    }

    /// The one that is asked for; none when all are.
    fn track_subject(&self, c: &Connection, asked: &Asked, org: &str) -> R<Option<Subject>> {
        if let Some(id) = asked.agent {
            let versions = track::versions(c, org, id).map_err(|e| no(500, e))?;
            let life = match asked.life {
                Some(n) => n
                    .parse()
                    .map_err(|_| no(400, "life is a number, as the list of agents gives it"))?,
                // The one of today, or the last there was.
                None => track::life_now(&versions, unread(org, id))
                    .ok_or_else(|| not_found("named agent", id))?,
            };
            return Ok(Some(Subject::Agent {
                id: id.into(),
                life,
            }));
        }
        Ok(match (asked.login, asked.workflow, asked.step) {
            (Some(login), _, _) => Some(Subject::Login(login.into())),
            _ if asked.unknown => Some(Subject::Unknown),
            (_, Some(w), Some(step)) => Some(Subject::Step {
                workflow: w.into(),
                step: step.into(),
            }),
            (_, Some(w), None) if asked.by != Some("step") => Some(Subject::Workflow(w.into())),
            (_, None, Some(_)) => return Err(no(400, "name the step's workflow too")),
            _ => None,
        })
    }

    /// Everyone's short numbers, each with what it is called.
    fn track_rows(
        &self,
        c: &Connection,
        org: &str,
        rows: Vec<(Subject, Value)>,
    ) -> Result<Value, String> {
        let mut out =
            json!({"agents": [], "logins": [], "unknown": null, "workflows": [], "steps": []});
        for (who, mut row) in rows {
            if let (Some(row), Value::Object(name)) =
                (row.as_object_mut(), self.track_name(c, org, &who)?)
            {
                row.extend(name);
            }
            let list = match who {
                Subject::Agent { .. } => "agents",
                Subject::Login(_) => "logins",
                Subject::Workflow(_) => "workflows",
                Subject::Step { .. } => "steps",
                Subject::Unknown => {
                    out["unknown"] = row;
                    continue;
                }
            };
            out[list]
                .as_array_mut()
                .into_iter()
                .for_each(|l| l.push(row.clone()));
        }
        Ok(out)
    }

    fn track_name(&self, c: &Connection, org: &str, who: &Subject) -> Result<Value, String> {
        Ok(match who {
            Subject::Agent { id, life } => {
                let all = track::versions(c, org, id)?;
                let last = all.iter().rev().find(|v| v.life == *life);
                let now = all.last().filter(|v| v.life == *life && !v.ended());
                let ended = last.filter(|v| v.ended()).map(|v| v.ts);
                let name = last
                    .or(all.first())
                    .map(|v| v.name.as_str())
                    .filter(|n| !n.is_empty())
                    .unwrap_or(id);
                json!({"agent": id, "life": life, "name": name, "current": now.is_some(), "ended_ts": ended})
            }
            Subject::Login(id) => {
                let agents = self.agents();
                // What a login is called is not told where it may not be used, as on the Accounts page.
                let only = agents.account_orgs.get(id);
                if only.is_some_and(|orgs| !orgs.is_empty() && !orgs.iter().any(|o| o == org)) {
                    return Ok(json!({"login": id, "name": id}));
                }
                let name = agents
                    .account(id)
                    .map(|a| a.name())
                    .or_else(|| AgentKind::of_default_login(id).map(|k| k.name().to_string()));
                json!({"login": id, "name": name.unwrap_or_else(|| id.clone())})
            }
            Subject::Unknown => json!({"unknown": true}),
            Subject::Workflow(w) => json!({"workflow": w}),
            Subject::Step { workflow, step } => json!({"workflow": workflow, "step": step}),
        })
    }
}
