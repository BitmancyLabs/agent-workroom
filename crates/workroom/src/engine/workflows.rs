//! Workflows, from the page's side: an organization's workflow files listed, read, written and removed; which
//! workflow a task is on and which step it is in; a person's move of a task; and a project's board.
//!
//! The files are the workflows (`crate::workflows`). The engine keeps of them only what a task was made with:
//! the task's row holds the workflow's id and the SHA-256 of its file as it was then, and `workflow_versions`
//! holds that file's text and parsed form under the hash. A task follows that version to its end, so a file that
//! is changed, broken or deleted afterwards changes nothing for it.
//!
//! Nothing here runs a workflow: `actions/` does. A task's step changes in three ways: by a person's move
//! (`move_task`), which is written to the record as `task.move`; by an action of its workflow (`actions.rs`),
//! which is written as `task.move` by the workflow; and, for a task on the built-in workflow, by following the
//! task's state (`follow_builtin`), which is what a person did with the task and is in the record as that.

use serde_json::{json, Value};

use super::agents_page::SAVING_ORG_FILES;
use super::for_project::{At, Gets, Put, SaidBy};
use super::given::{Giving, What};
use super::orgs::{root, usable};
use super::pull_stands::IN_STEP_SINCE;
use super::task_facts::step_of;
use super::*;
use crate::agent_files;
use crate::workflows::{self, Listed, Said, BUILTIN, CHECK_NOT_RUN};

/// A workflow's file and the text it gets.
struct NewText {
    id: String,
    file: PathBuf,
    before: String,
    text: String,
}

impl NewText {
    fn of(root: &Path, org: &str, id: &str, before: &str, text: &str) -> NewText {
        NewText {
            id: id.into(),
            file: workflows::file_of(root, org, id),
            before: before.into(),
            text: text.into(),
        }
    }
}

fn said_json(said: &[Said]) -> Value {
    said.iter().map(Said::json).collect()
}

/// A refusal that says everything that is wrong with a text, each with its line.
fn refused(said: &[Said]) -> Refusal {
    let lines: Vec<String> = said.iter().take(10).map(Said::line_text).collect();
    no(400, format!("not saved: {}", lines.join("; ")))
}

/// Whether a save would take the workflow, by what it needs of its organization.
fn may_be_saved(root: &Path, org: &str, w: &workflows::Workflow) -> R<()> {
    match workflows::check_in(root, org, w).0 {
        wrong if wrong.is_empty() => Ok(()),
        wrong => Err(refused(&wrong)),
    }
}

use super::org_files::{cannot_remove, inside, FileEntry};

fn subject_of(org: &str, id: &str) -> String {
    format!("workflow/{org}/{id}")
}

/// A workflow's id as a request names it. One that cannot be an id is not found, whatever it would lead to as
/// a path.
fn workflow_id(id: &str) -> R<&str> {
    if workflows::word_ok(id) {
        Ok(id)
    } else {
        Err(not_found("workflow", id))
    }
}

/// One workflow for a list: what it says, or what is wrong with it.
fn listed_json(l: &Listed) -> Value {
    let mut v = json!({
        "id": l.id,
        "builtin": l.builtin(),
        "file": l.file.as_ref().map(|f| f.display().to_string()),
        "sha": l.sha,
    });
    match &l.read {
        Ok(p) => {
            v["ok"] = json!(true);
            v["name"] = json!(p.workflow.name);
            v["about"] = json!(p.workflow.about);
            v["workspace"] = json!(p.workflow.workspace);
            v["start"] = json!(p.workflow.start);
            v["steps"] = json!(p.workflow.steps.len());
            v["warnings"] = said_json(&p.warnings);
        }
        Err(wrong) => {
            v["ok"] = json!(false);
            // What its text says, also where the rest of it is wrong.
            v["workspace"] = json!(agent_files::said_workspace(&l.text).unwrap_or_default());
            v["problem"] = json!(workflows::first(wrong));
            v["problems"] = said_json(wrong);
        }
    }
    v
}

/// The steps of a stored version as a board has them: by category in the fixed order, then in the file's order.
pub(super) fn board_steps(parsed: &Value) -> Vec<Value> {
    let mut steps: Vec<Value> = parsed["steps"].as_array().cloned().unwrap_or_default();
    steps.sort_by_key(|s| workflows::category_rank(s["category"].as_str().unwrap_or("")));
    steps
}

/// The limits a workflow's text sets on how much is under way: its own, and each step's that has one.
fn limits_of(text: &str, id: &str) -> Option<(i64, Vec<(String, i64)>)> {
    let w = workflows::parse(id, text).ok()?.workflow;
    let steps = w.steps.iter().filter(|s| s.max_items > 0);
    let steps = steps.map(|s| (s.id.clone(), s.max_items)).collect();
    Some((w.stop_new_when_waiting, steps))
}

/// A task's count of visits to each step, from its row.
pub(super) fn visits_of(task: &Value) -> Value {
    task["visits"]
        .as_str()
        .and_then(|t| serde_json::from_str::<Value>(t).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

/// Keep a task on the built-in workflow in the step its state gives it. Called with every change of a task's
/// state; a task on a workflow of the person's own is left where it is.
pub(super) fn follow_builtin(c: &Connection, task_id: i64, state: TaskState) -> Result<(), String> {
    let Some(task) = db::one(
        c,
        "SELECT workflow, step, visits FROM tasks WHERE id = ?1",
        params![task_id],
    )?
    else {
        return Ok(());
    };
    let to = state.step();
    if task["workflow"] != BUILTIN || task["step"] == to {
        return Ok(());
    }
    let mut visits = visits_of(&task);
    visits[to] = json!(visits[to].as_i64().unwrap_or(0) + 1);
    db::exec(
        c,
        &format!(
            "UPDATE tasks SET step_ts = {IN_STEP_SINCE}, step = ?1, visits = ?2 WHERE id = ?3"
        ),
        params![to, visits.to_string(), task_id],
    )
    .map(|_| ())
}

/// The step an item of a workflow of the person's own goes back to when a message reopens it from the final step
/// `from`: where that step's `reopen` word leads, when the file gives it one (as `simple` does); else the last step
/// the item was in where work is done, an `active` step whose agent may change the work (`been` is the steps it
/// came to, oldest first), so not one that acts by itself as an item comes in and starts no agent (a command, the
/// tests): a message there would reach nobody whose work goes on from it; else the first such step in the file. None where the workflow has no such step. A
/// review or a check is never assumed: the item goes where its own workflow does its work, and on from there.
pub(super) fn reopen_step(parsed: &Value, from: &str, been: &[String]) -> Option<String> {
    let has_agent = |s: &Value| {
        let lists = |on: &str| s["on"][on].as_array().into_iter().flatten();
        s["agent"].as_str().is_some_and(|a| !a.is_empty())
            || lists("enter").next().is_none()
            || lists("enter")
                .chain(lists("comment"))
                .any(|a| a == "start_agent")
    };
    let works = |s: &Value| {
        s["category"] == "active"
            && has_agent(s)
            && s["access"] != workflows::ACCESS_READ
            && s["final"] != json!(true)
    };
    let said = step_of(parsed, from)
        .and_then(|s| s["outcomes"]["reopen"].as_str())
        .and_then(|to| step_of(parsed, to))
        .filter(|s| s["final"] != json!(true));
    said.or_else(|| {
        been.iter()
            .rev()
            .filter_map(|id| step_of(parsed, id))
            .find(|s| works(s))
    })
    .or_else(|| parsed["steps"].as_array()?.iter().find(|s| works(s)))
    .and_then(|s| s["id"].as_str())
    .map(str::to_string)
}

/// What a new task is put on.
pub(super) struct Placed {
    pub id: String,
    pub sha: String,
    pub step: String,
    pub visits: String,
}

impl Engine {
    /// The workflow a project names for its new tasks, when it names one.
    fn workflow_named_by(&self, project: &Value) -> Option<String> {
        self.agents().workflows.get(project.folder()).cloned()
    }

    /// The workflow a new task of a project gets where the task names none (`for_project.rs`), for what is shown. Where
    /// its workspace cannot be used and names one, or cannot be read, new tasks are refused, and this is the organization's.
    fn default_workflow(&self, project: &Value, org: &str) -> String {
        self.workflow_of_new_task(project, None)
            .map(|gets| gets.id)
            .unwrap_or_else(|_| {
                crate::orgs::root()
                    .map_or(BUILTIN, |root| workflows::default_of(&root, org))
                    .to_string()
            })
    }

    /// One workflow of an organization as its file is now. The built-in one needs no settings folder.
    pub(super) fn load_workflow(&self, org: &str, id: &str) -> Option<Listed> {
        match crate::orgs::root() {
            Some(root) => {
                let l = workflows::load(&root, org, id);
                if let Some(l) = &l {
                    self.file_seen(&root, org, l);
                }
                l
            }
            None => workflows::load(Path::new(""), org, BUILTIN).filter(|_| id == BUILTIN),
        }
    }

    /// The version of a workflow file that Workroom wrote itself, or wrote to the record: a later look at the
    /// same file finds nothing new. None: the file is gone.
    fn file_kept(&self, org: &str, id: &str, sha: Option<&str>) {
        let _ = self.db(|c| match sha {
            Some(sha) => db::exec(
                c,
                "INSERT INTO workflow_files (org, id, sha, seen_ts) VALUES (?1, ?2, ?3, ?4) \
                 ON CONFLICT (org, id) DO UPDATE SET sha = ?3, seen_ts = ?4",
                params![org, id, sha, now()],
            ),
            None => db::exec(
                c,
                "DELETE FROM workflow_files WHERE org = ?1 AND id = ?2",
                params![org, id],
            ),
        });
    }

    /// A workflow file was read. When it is not the version Workroom last saw (someone changed it in an editor,
    /// or put it there), its text is written to the record as `workflow.change` by `file`, once: every version a
    /// task can be made on is in the record, whoever wrote it. No watcher looks for changes: this is asked where
    /// a file is read anyway (a list, a view, a new task, a schedule's look at the clock).
    pub(super) fn file_seen(&self, root: &Path, org: &str, l: &Listed) {
        let Some(file) = &l.file else {
            return;
        };
        let known = |c: &Connection| {
            db::one(
                c,
                "SELECT sha FROM workflow_files WHERE org = ?1 AND id = ?2",
                params![org, l.id],
            )
        };
        // Most looks find nothing new, and take no lock.
        let same = |row: &Option<Value>| row.as_ref().is_some_and(|r| r["sha"] == l.sha.as_str());
        if self.db(known).is_ok_and(|row| same(&row)) {
            return;
        }
        // The lock a change through the API is written under: its file is not taken for a hand's work between
        // the write and the record.
        let _one = lock(&SAVING_ORG_FILES);
        let Ok(row) = self.db(known) else {
            return;
        };
        // Read again under the lock: the look that brought us here may be older than a change through the API.
        let now_sha = std::fs::read_to_string(file).map(|t| ledger::hex::sha256_hex(&t));
        if same(&row) || now_sha.as_deref().ok() != Some(l.sha.as_str()) {
            return;
        }
        let mut detail = json!({
            "org": org, "id": l.id, "file": inside(root, file), "sha": l.sha, "text": l.text,
            "usable": l.read.is_ok(), "principal": "file",
            "was": row.as_ref().map(|r| r["sha"].clone()),
        });
        if let Err(wrong) = &l.read {
            detail["problem"] = json!(workflows::first(wrong));
        }
        // Kept only once it is in the record: a record that could not be written is tried again at the next look.
        if self
            .rec("file", "workflow.change", &subject_of(org, &l.id), detail)
            .is_ok()
        {
            self.file_kept(org, &l.id, Some(&l.sha));
        }
    }

    /// Keep a version of a workflow under its hash, when it is not kept already.
    fn keep_version(&self, l: &Listed) -> R<()> {
        let parsed = l.usable().map_err(|why| no(409, why))?.json().to_string();
        self.db(|c| {
            db::exec(
                c,
                "INSERT OR IGNORE INTO workflow_versions (sha, workflow, text, parsed, created_ts) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![l.sha, l.id, l.text, parsed, now()],
            )
        })?;
        Ok(())
    }

    /// Where a new task starts: on the workflow it names, else the one its project's new tasks get, as the file is now. A
    /// workflow that is not there, cannot be used or is not for this project refuses the task; it is never made on another
    /// one. A quick chat is on the built-in workflow.
    pub(super) fn place_new_task(
        &self,
        project: &Value,
        org: &str,
        named: Option<&str>,
        chat: bool,
        step: Option<&str>,
    ) -> R<Placed> {
        let Gets { id, by } = self
            .workflow_of_new_task(project, if chat { Some(BUILTIN) } else { named })
            .map_err(|why| {
                conflict(format!(
                    "{why}. So which workflow this project's new tasks get is not known: mend its workspace.md, or name a workflow for the task"
                ))
            })?;
        let how = match by {
            SaidBy::Task => "name another, or none",
            SaidBy::Project => "this project names it: mend the file, or name another (workroom config project DIR set workflow ID)",
            SaidBy::Workspace => "this project's workspace names it: mend the file or the workspace's workspace.md, or name another workflow for the task",
            SaidBy::Organization | SaidBy::BuiltIn => "it is this organization's default.yaml: mend the file, or name another workflow for the task",
        };
        let l = self
            .load_workflow(org, &id)
            .filter(|_| workflows::word_ok(&id))
            .ok_or_else(|| {
                no(
                    400,
                    format!("the organization {org:?} has no workflow {id:?}: {how}"),
                )
            })?;
        let w = l.usable().map_err(|why| {
            no(
                400,
                format!("the workflow {id:?} cannot be used: {why}. {how}"),
            )
        })?;
        if !chat {
            self.may_be_used(&Put::workflow(w), project)
                .map_err(|r| conflict(format!("{}: {how}", r.text)))?;
        }
        // The step it is made in: the workflow's start, or one the maker names that an item may be moved into.
        let step = match step {
            None => w.start.clone(),
            Some(to) => match w.steps.iter().find(|s| s.id == to) {
                Some(s) if s.manual && !s.is_final() => to.to_string(),
                Some(_) => {
                    return Err(no(
                        400,
                        format!("an item cannot be made in the step {to:?} of {id:?}: it ends the work or only the workflow's own moves lead to it"),
                    ))
                }
                None => {
                    return Err(no(
                        400,
                        format!("the workflow {id:?} has no step {to:?}"),
                    ))
                }
            },
        };
        self.keep_version(&l)?;
        Ok(Placed {
            id,
            sha: l.sha,
            visits: json!({ step.as_str(): 1 }).to_string(),
            step,
        })
    }

    /// The named agent of the step that the project's new tasks begin in, as the workflow's file is now. None where the
    /// step names none, so that a task's own agent begins.
    pub(super) fn first_steps_agent(&self, project: &Value, org: &str) -> Option<String> {
        let listed = self.load_workflow(org, &self.default_workflow(project, org))?;
        let workflow = listed.usable().ok()?;
        let first = workflow.steps.iter().find(|s| s.id == workflow.start)?;
        Some(first.agent.clone()).filter(|a| !a.is_empty())
    }

    /// The person's projects of an organization that name a workflow, by their ids.
    fn projects_naming(&self, org: &str, id: &str) -> R<Vec<Value>> {
        let all = self.db(project_folder::all)?;
        Ok(all
            .into_iter()
            .filter(|p| {
                p["kind"] != chats::CHATS
                    && self.org_of_project(p) == org
                    && self.workflow_named_by(p).as_deref() == Some(id)
            })
            .collect())
    }

    /// The steps of a workflow that wait for the project's check or its quick check, for each project whose new tasks
    /// get it and that has none: an item there waits for the person, or goes where the step leads it without one. The
    /// person is told where they look at the workflow.
    fn no_check_said(&self, org: &str, id: &str, w: &workflows::Workflow) -> Vec<Said> {
        let full = w.steps.iter().filter(|s| s.runs_check()).collect();
        let quick = w.steps.iter().filter(|s| s.runs_quick_check()).collect();
        let waits = || "so an item there waits for you here".to_string();
        let leads = |s: &workflows::Step| {
            let to = s.outcomes.iter().find(|(word, _)| word == CHECK_NOT_RUN);
            to.map_or_else(waits, |(_, to)| {
                format!("so its word there is {CHECK_NOT_RUN:?}, which leads to {to:?}")
            })
        };
        // Beside an agent the project's check is not left out: the agent does not start without it.
        let alone = |s: &workflows::Step| match s.beside.is_empty() {
            true => leads(s),
            false => waits(),
        };
        let mut said = self.lacks_said((org, id), full, "check_command", alone);
        said.extend(self.lacks_said((org, id), quick, "quick_check", leads));
        said
    }

    /// What is said of `steps`, which wait for the check that a project keeps in `column`. `then`: what an item in the
    /// step does in a project without one.
    fn lacks_said(
        &self,
        (org, id): (&str, &str),
        steps: Vec<&workflows::Step>,
        column: &str,
        then: impl Fn(&workflows::Step) -> String,
    ) -> Vec<Said> {
        if steps.is_empty() {
            return Vec::new();
        }
        let without: Vec<String> = self
            .db(project_folder::all)
            .unwrap_or_default()
            .iter()
            .filter(|p| {
                p["kind"] != chats::CHATS
                    && p[column].as_str().unwrap_or("").is_empty()
                    && self.org_of_project(p) == org
                    && self.default_workflow(p, org) == id
            })
            .filter_map(|p| p["name"].as_str().map(str::to_string))
            .collect();
        if without.is_empty() {
            return Vec::new();
        }
        let (named, more) = (without.len().min(3), without.len().saturating_sub(3));
        let who = format!(
            "{}{}",
            without[..named].join(", "),
            if more > 0 {
                format!(" and {more} more")
            } else {
                String::new()
            }
        );
        let one = without.len() == 1;
        steps
            .into_iter()
            .map(|s| Said {
                line: 0,
                step: s.id.clone(),
                text: format!(
                    "this step waits for the {}, and {who} {} none, {}: set one in the project's settings",
                    if column == "quick_check" { "project's quick check" } else { "project's check" },
                    if one { "has" } else { "have" },
                    then(s)
                ),
            })
            .collect()
    }

    /// One workflow for a list, with what its projects lack for it.
    fn listed_here(&self, org: &str, l: &Listed) -> Value {
        let mut v = listed_json(l);
        if let Ok(p) = &l.read {
            let mut said = p.warnings.clone();
            said.extend(self.no_check_said(org, &l.id, &p.workflow));
            v["warnings"] = said_json(&said);
        }
        v
    }

    /// Every workflow of an organization as its files are now, the built-in one first.
    pub fn workflows_view(&self, org: &str) -> R<Value> {
        let root = root()?;
        usable(org)?;
        let default = workflows::default_of(&root, org);
        let all = workflows::list(&root, org);
        for l in &all {
            self.file_seen(&root, org, l);
        }
        let listed: Vec<Value> = all
            .iter()
            .map(|l| {
                let mut v = self.listed_here(org, l);
                // The built-in one is never the file of its name.
                v["default"] = json!(l.id == default && (l.builtin() || l.id != BUILTIN));
                v
            })
            .collect();
        Ok(json!({
            "org": org,
            "folder": workflows::folder_of(&root, org).display().to_string(),
            "default": default,
            "categories": workflows::CATEGORIES,
            "workflows": listed,
        }))
    }

    /// The workflows a project may use: of its organization's, or with `to` of the one it would go to, where it is in no
    /// workspace at first. One whose file is wrong is none.
    pub fn workflows_for_project(&self, project_id: i64, to: Option<&str>) -> R<Value> {
        let project = self.row("projects", project_id)?;
        let org = to.map_or_else(|| self.org_of_project(&project), String::from);
        let mut view = self.workflows_view(&org)?;
        let root = root()?;
        let may = |id: &str| {
            let l = self.load_workflow(&org, id)?;
            let put = Put::workflow(l.usable().ok()?);
            match to {
                None => self.may_be_used(&put, &project).ok(),
                Some(_) => {
                    let at = At::project(project["name"].as_str().unwrap_or(""), &org, None);
                    for_project::may_be_used(Some(&root), &put, &at).ok()
                }
            }
        };
        let mut others = 0;
        if let Some(all) = view["workflows"].as_array_mut() {
            all.retain(|v| {
                let may = may(v["id"].as_str().unwrap_or("")).is_some();
                // One that is wrong is left out as well, and is no other workspace's for that.
                others += usize::from(!may && v["ok"] == json!(true));
                may
            });
        }
        view["for_others"] = json!(others);
        Ok(view)
    }

    /// One workflow: its text as it is, what it says, its arrows and its layout. One whose file is wrong is shown
    /// with its text and what is wrong, so it can be mended here.
    pub fn workflow_view(&self, org: &str, id: &str) -> R<Value> {
        let root = root()?;
        usable(org)?;
        let id = workflow_id(id)?;
        let l = workflows::load(&root, org, id).ok_or_else(|| not_found("workflow", id))?;
        self.file_seen(&root, org, &l);
        let mut v = self.listed_here(org, &l);
        v["org"] = json!(org);
        v["text"] = json!(l.text);
        v["default"] = json!(workflows::default_of(&root, org) == id);
        v["projects"] = json!(self
            .projects_naming(org, id)?
            .iter()
            .map(|p| p["id"].clone())
            .collect::<Vec<_>>());
        match &l.read {
            Ok(p) => {
                let (positions, problem) = workflows::read_layout(&root, org, &p.workflow);
                v["workflow"] = p.workflow.shown();
                v["edges"] = p.workflow.edges_json();
                v["layout"] = json!({"schema": 1, "positions": workflows::positions_json(&positions), "problem": problem});
            }
            Err(_) => {
                v["workflow"] = Value::Null;
                v["edges"] = json!([]);
                v["layout"] = json!({"schema": 1, "positions": {}, "problem": null});
            }
        }
        Ok(v)
    }

    /// A new workflow from its text. Its id is the `id` the text has (or the one given, which the text must
    /// then have). With `"check": true` the text is read and nothing is written: the answer says what a file
    /// with it would be.
    pub fn add_workflow(&self, org: &str, body: &Value) -> R<Value> {
        let root = root()?;
        usable(org)?;
        let text = body["text"]
            .as_str()
            .ok_or_else(|| no(400, "send the workflow's text as {\"text\": \"...\"}"))?;
        let id = match body["id"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => id.to_string(),
            None => text
                .lines()
                .find_map(|l| l.strip_prefix("id:"))
                .map(|rest| {
                    let rest = rest.split(" #").next().unwrap_or("").trim();
                    rest.trim_matches(|c| c == '"' || c == '\'').to_string()
                })
                .unwrap_or_default(),
        };
        if body["check"] == json!(true) {
            let read = workflows::parse(&id, text).and_then(|mut p| {
                let (wrong, warn) = workflows::check_in(&root, org, &p.workflow);
                if wrong.is_empty() {
                    p.warnings.extend(warn);
                    let lacks = self.no_check_said(org, &id, &p.workflow);
                    p.warnings.extend(lacks);
                    Ok(p)
                } else {
                    Err(wrong)
                }
            });
            return Ok(match read {
                Ok(p) => json!({
                    "ok": true, "written": false, "id": id, "sha": ledger::hex::sha256_hex(text),
                    "workflow": p.workflow.shown(), "edges": p.workflow.edges_json(), "warnings": said_json(&p.warnings),
                }),
                Err(wrong) => json!({
                    "ok": false, "written": false, "id": id,
                    "problem": workflows::first(&wrong), "problems": said_json(&wrong),
                }),
            });
        }
        if id.is_empty() {
            // The text says what is wrong with it, the missing id included.
            return Err(match workflows::parse("", text) {
                Err(wrong) => refused(&wrong),
                Ok(_) => no(400, "not saved: the text has no id"),
            });
        }
        let _one = lock(&SAVING_ORG_FILES);
        // Looked at again under the lock an organization is removed under.
        usable(org)?;
        if id != BUILTIN && workflows::word_ok(&id) && workflows::file_of(&root, org, &id).exists()
        {
            return Err(no(
                409,
                format!(
                    "there is a workflow {id:?} already: change it, or give this one another id"
                ),
            ));
        }
        let (file, parsed) = workflows::save(&root, org, &id, text).map_err(|w| refused(&w))?;
        let sha = ledger::hex::sha256_hex(text);
        let detail = json!({"org": org, "id": id, "name": parsed.workflow.name, "file": inside(&root, &file), "sha": sha, "text": text});
        self.record_written(
            &file,
            None,
            FileEntry {
                action: "workflow.add",
                subject: &subject_of(org, &id),
                detail,
            },
        )?;
        self.file_kept(org, &id, Some(&sha));
        self.emit(0, 0, "state", json!({"workflow": id, "org": org}));
        Ok(
            json!({"ok": true, "id": id, "sha": sha, "workflow": parsed.workflow.shown(), "edges": parsed.workflow.edges_json(),
                "warnings": said_json(&parsed.warnings)}),
        )
    }

    /// A workflow's text replaced. The new text is read first, and written exactly as it was sent. Tasks made
    /// before keep the version they were made with. With `base_sha`, refused when the file is another version
    /// by now: someone changed it meanwhile.
    pub fn change_workflow(&self, org: &str, id: &str, body: &Value) -> R<Value> {
        let root = root()?;
        usable(org)?;
        let id = workflow_id(id)?;
        if id == BUILTIN {
            return Err(no(
                409,
                "simple is the built-in workflow and is not changed: make one of your own (default.yaml is what new tasks get)",
            ));
        }
        let text = body["text"]
            .as_str()
            .ok_or_else(|| no(400, "send the workflow's text as {\"text\": \"...\"}"))?;
        let _one = lock(&SAVING_ORG_FILES);
        self.workflow_text_now((&root, org, id), text, body)
    }

    /// The workspace a workflow is for changed, or taken away with an empty one, and nothing else of its text: the one line
    /// that says it. The same checks, and the same answer, as of a whole text.
    pub fn set_workflow_workspace(&self, org: &str, id: &str, body: &Value) -> R<Value> {
        let root = root()?;
        usable(org)?;
        let id = workflow_id(id)?;
        if id == BUILTIN {
            return Err(conflict(
                "simple is the built-in workflow, which every project may use: make a copy for the workspace",
            ));
        }
        let to = given::word_of(body, "workspace")?.ok_or_else(|| {
            bad_input(
                "send the workspace as {\"workspace\": \"ID\"}, empty for the whole organization",
            )
        })?;
        let _one = lock(&SAVING_ORG_FILES);
        let before = std::fs::read_to_string(workflows::file_of(&root, org, id))
            .map_err(|_| not_found("workflow", id))?;
        workflows::parse(id, &before).map_err(|wrong| refused(&wrong))?;
        if !to.is_empty() {
            crate::workspaces::load(&root, org, &to).map_err(bad_input)?;
        }
        if id == workflows::ORG_DEFAULT && !to.is_empty() {
            return Err(conflict(
                "this workflow is what every project of the organization gets, so it is for the whole organization: make a \
                 copy for the workspace",
            ));
        }
        let text = given::text_for(id, &before, &to).ok_or_else(|| {
            conflict("the workflow's text says its workspace in a way that is not changed here: change it in its text")
        })?;
        self.workflow_text_now((&root, org, id), &text, body)
    }

    /// Writes a workflow's text in place of what its file says; the caller holds [`SAVING_ORG_FILES`].
    fn workflow_text_now(
        &self,
        (root, org, id): (&Path, &str, &str),
        text: &str,
        body: &Value,
    ) -> R<Value> {
        // Looked at again under the lock an organization is removed under.
        usable(org)?;
        let file = workflows::file_of(root, org, id);
        let before = std::fs::read_to_string(&file).map_err(|_| not_found("workflow", id))?;
        let was = ledger::hex::sha256_hex(&before);
        if body["base_sha"].as_str().is_some_and(|base| base != was) {
            return Err(no(
                409,
                "not saved: the file was changed since you read it. Read it again, then change it.",
            ));
        }
        let sha = ledger::hex::sha256_hex(text);
        if before == text {
            return Ok(json!({"ok": true, "id": id, "sha": sha, "same": true}));
        }
        let read = workflows::parse(id, text)
            .map_err(|w| refused(&w))?
            .workflow;
        let was_for = workflows::parse(id, &before).map_or_else(
            |_| crate::agent_files::said_workspace(&before).unwrap_or_default(),
            |p| p.workflow.workspace,
        );
        let with = given::word_of(body, "with")?.unwrap_or_default();
        let giving = Giving {
            org,
            what: What::Workflow(&read.schedules),
            id,
            name: &read.name,
            was: &was_for,
            to: &read.workspace,
            with: &with,
        };
        self.may_be_given(&giving)
            .map_err(|no| self.or_together(root, &read, &giving, no))?;
        let mut on_elsewhere = self.goes_on_elsewhere(&giving)?;
        let mut texts = vec![NewText::of(root, org, id, &before, text)];
        if !with.is_empty() {
            let (other, its) = self.goes_too(root, &read, &giving)?;
            on_elsewhere = format!("{on_elsewhere} {its}").trim().into();
            texts.push(other);
        }
        let parsed = self.workflows_written(root, org, &texts)?;
        // Its limits count from now on for the items it has already, too (`actions/room.rs`).
        self.room_soon();
        // A text that could not be read had none that counted.
        let was = limits_of(&before, id).unwrap_or_default();
        let said = if limits_of(text, id).unwrap_or_default() != was {
            "Its limits count from now on, for every task on it. All else is for new tasks: those made before keep the version they were made with."
        } else {
            "New tasks get this version. Tasks made before keep the one they were made with."
        };
        let said = format!("{said} {on_elsewhere}");
        let said = said.trim_end();
        Ok(
            json!({"ok": true, "id": id, "sha": sha, "workflow": parsed.workflow.shown(), "edges": parsed.workflow.edges_json(),
                "warnings": said_json(&parsed.warnings), "said": said}),
        )
    }

    /// The refusal to give a workflow away, and where only another one is in the way that makes tasks on it as it does on that
    /// one, that both can go at once: `with` in its `api` is the other's id, which the same request may name. Where the
    /// other one cannot go, it says why instead.
    fn or_together(
        &self,
        root: &Path,
        read: &workflows::Workflow,
        giving: &Giving,
        refusal: Refusal,
    ) -> Refusal {
        if !giving.with.is_empty() || may_be_saved(root, giving.org, read).is_err() {
            return refusal;
        }
        let others = given::make_each_other(root, giving.org, read);
        let with = |id| Giving {
            with: id,
            ..*giving
        };
        let mut alone = others
            .iter()
            .filter(|o| self.may_be_given(&with(&o.id)).is_ok());
        let Some(other) = alone.next() else {
            return refusal;
        };
        let (then, api) = match self.goes_too(root, read, &with(&other.id)) {
            Ok(_) => (
                ": give both to that workspace together".to_string(),
                Some(json!({"with": other.id})),
            ),
            Err(no) => (format!(", and {}", no.text), refusal.api),
        };
        Refusal {
            text: format!(
                "{}. {:?} and {:?} make tasks on each other, so neither can go first{then}",
                refusal.text, giving.name, other.name
            ),
            api,
            ..refusal
        }
    }

    /// The new text of the workflow `giving.with`, which goes to the same workspace, and how many open tasks go on with it
    /// elsewhere. Only one that makes tasks on this one, as this one does on it, goes along.
    fn goes_too(
        &self,
        root: &Path,
        read: &workflows::Workflow,
        giving: &Giving,
    ) -> R<(NewText, String)> {
        let org = giving.org;
        let other = given::make_each_other(root, org, read)
            .into_iter()
            .find(|other| other.id == giving.with)
            .ok_or_else(|| {
                bad_input(format!(
                    "with: the workflow {:?} and {:?} do not make tasks on each other: give each by itself",
                    giving.with, giving.name
                ))
            })?;
        let its = Giving {
            org,
            what: What::Workflow(&other.schedules),
            id: &other.id,
            name: &other.name,
            was: &other.workspace,
            to: giving.to,
            with: giving.id,
        };
        self.may_be_given(&its)?;
        let on_elsewhere = match self.goes_on_elsewhere(&its)? {
            said if said.is_empty() => said,
            said => format!("Of {:?}: {said}", other.name),
        };
        let before = std::fs::read_to_string(workflows::file_of(root, org, &other.id))
            .map_err(|_| not_found("workflow", &other.id))?;
        let text = given::text_for(&other.id, &before, giving.to).ok_or_else(|| {
            conflict(format!(
                "the text of {:?} says its workspace in a way that is not changed here: change it in its text",
                other.name
            ))
        })?;
        workflows::parse(&other.id, &text)
            .map_err(|wrong| refused(&wrong))
            .and_then(|p| may_be_saved(root, org, &p.workflow))
            .map_err(|no| Refusal {
                text: format!("{:?}, which goes along, is {}", other.name, no.text),
                ..no
            })?;
        Ok((
            NewText::of(root, org, &other.id, &before, &text),
            on_elsewhere,
        ))
    }

    /// Writes these texts, all of them or none, each with an entry in the record: the files first, one right after the
    /// other, as another workflow may name what changes in the first. Gives the first one's reading.
    fn workflows_written(&self, root: &Path, org: &str, texts: &[NewText]) -> R<workflows::Parsed> {
        let put_back = |written: &[NewText]| {
            for t in written {
                super::org_files::put_back(&t.file, &t.before);
            }
        };
        let mut read = Vec::new();
        for (n, t) in texts.iter().enumerate() {
            match workflows::save(root, org, &t.id, &t.text) {
                Ok((_, parsed)) => read.push(parsed),
                Err(wrong) => {
                    put_back(&texts[..n]);
                    return Err(refused(&wrong));
                }
            }
        }
        for (t, parsed) in texts.iter().zip(&read) {
            let sha = ledger::hex::sha256_hex(&t.text);
            let detail = json!({"org": org, "id": t.id, "name": parsed.workflow.name, "file": inside(root, &t.file), "sha": sha,
                "was": ledger::hex::sha256_hex(&t.before), "text": t.text});
            let entry = FileEntry {
                action: "workflow.change",
                subject: &subject_of(org, &t.id),
                detail,
            };
            self.record_written(&t.file, Some(&t.before), entry)
                .inspect_err(|_| put_back(texts))?;
            self.file_kept(org, &t.id, Some(&sha));
            self.emit(0, 0, "state", json!({"workflow": t.id, "org": org}));
        }
        Ok(read.swap_remove(0))
    }

    /// Where the person put the boxes: written to the side file, whole. It changes nothing but the drawing.
    pub fn set_workflow_layout(&self, org: &str, id: &str, body: &Value) -> R<Value> {
        let root = root()?;
        usable(org)?;
        let id = workflow_id(id)?;
        let l = workflows::load(&root, org, id).ok_or_else(|| not_found("workflow", id))?;
        let w = l.usable().map_err(|why| {
            no(
                409,
                format!("the workflow {id:?} cannot be used, so it has no boxes to place: {why}"),
            )
        })?;
        let positions =
            workflows::positions_of(w, &body["positions"]).map_err(|why| no(400, why))?;
        let _one = lock(&SAVING_ORG_FILES);
        // Looked at again under the lock an organization is removed under.
        usable(org)?;
        let file = workflows::layout_file(&root, org, id);
        let before = std::fs::read_to_string(&file).ok();
        workflows::write_layout(&root, org, id, &positions).map_err(|why| no(500, why))?;
        let detail = json!({"org": org, "id": id, "file": inside(&root, &file), "positions": workflows::positions_json(&positions)});
        self.record_written(
            &file,
            before.as_deref(),
            FileEntry {
                action: "workflow.layout",
                subject: &subject_of(org, id),
                detail,
            },
        )?;
        Ok(
            json!({"ok": true, "layout": {"schema": 1, "positions": workflows::positions_json(&positions), "problem": null}}),
        )
    }

    /// A workflow taken away: its file and its layout are removed, and the record keeps the file's text. Refused
    /// while a project names it. Tasks that are on it keep their version and go on.
    pub fn remove_workflow(&self, org: &str, id: &str) -> R<Value> {
        let root = root()?;
        usable(org)?;
        let id = workflow_id(id)?;
        if id == BUILTIN {
            return Err(no(
                409,
                "simple is the built-in workflow and is not removed",
            ));
        }
        let _one = lock(&SAVING_ORG_FILES);
        // Looked at again under the lock an organization is removed under.
        usable(org)?;
        let file = workflows::file_of(&root, org, id);
        // One whose text is wrong can still be removed: only a file that is not there is not found.
        let text = std::fs::read_to_string(&file).map_err(|_| not_found("workflow", id))?;
        let using = self.projects_naming(org, id)?;
        if !using.is_empty() {
            let names: Vec<&str> = using
                .iter()
                .map(|p| p["name"].as_str().unwrap_or(""))
                .collect();
            return Err(no(
                409,
                format!(
                    "the workflow {id:?} is what new tasks of {} get: {}. Name another for each first (workroom config project DIR set workflow ID, or unset workflow)",
                    if names.len() == 1 { "a project" } else { "projects" },
                    names.join(", ")
                ),
            ));
        }
        let named = for_project::workspaces_naming(&root, org, id, |w| &w.workflow);
        if !named.is_empty() {
            return Err(conflict(format!(
                "the workflow {id:?} is what new tasks get in the workspace{} {}. Choose another there, or none, first (in the workspace, under Organizations)",
                if named.len() == 1 { "" } else { "s" },
                named.join(", ")
            )));
        }
        let layout = workflows::layout_file(&root, org, id);
        let detail = json!({
            "org": org, "id": id, "file": inside(&root, &file), "sha": ledger::hex::sha256_hex(&text), "text": text,
            "layout": std::fs::read_to_string(&layout).ok(),
        });
        self.remove_recorded(
            &[&file],
            FileEntry {
                action: "workflow.remove",
                subject: &subject_of(org, id),
                detail,
            },
            cannot_remove,
        )?;
        self.file_kept(org, id, None);
        let _ = std::fs::remove_file(&layout);
        let _ = std::fs::remove_dir(layout.parent().unwrap_or(&layout));
        self.emit(0, 0, "state", json!({"workflow": id, "org": org}));
        let on_it = self.db(|c| {
            db::one(
                c,
                "SELECT COUNT(*) AS n FROM seen_tasks WHERE workflow = ?1 AND (org = ?2 OR (?2 = 'default' AND org = '')) \
                 AND state NOT IN ('merged', 'done', 'discarded')",
                params![id, org],
            )
        })?;
        let n = on_it.map_or(0, |r| r["n"].as_i64().unwrap_or(0));
        Ok(json!({
            "ok": true,
            "said": if n == 0 { String::new() } else {
                format!("{n} task{} made on it keep{} the version they were made with.", if n == 1 { "" } else { "s" }, if n == 1 { "s" } else { "" })
            },
        }))
    }

    /// Name the workflow a project's new tasks get (`workflow = "ID"` in the project's table of the settings
    /// file), or none, for its organization's default. Tasks made before keep theirs.
    pub fn set_project_workflow(self: &Arc<Self>, project_id: i64, workflow: &str) -> R<Value> {
        let project = self.row("projects", project_id)?;
        if project["kind"] == chats::CHATS {
            return Err(no(400, "quick chats are on the built-in workflow"));
        }
        let dir = project.folder().to_string();
        let org = self.org_of_project(&project);
        let new = Some(workflow.trim()).filter(|w| !w.is_empty());
        if let Some(id) = new {
            usable(&org)?;
            let l = self
                .load_workflow(&org, id)
                .filter(|_| workflows::word_ok(id))
                .ok_or_else(|| {
                    bad_input(format!("the organization {org:?} has no workflow {id:?}"))
                })?;
            l.usable()
                .map_err(|why| no(409, format!("the workflow {id:?} cannot be used: {why}")))?;
        }
        // The organization's files first, then the settings file, as every change that needs both takes them: the
        // workflow is not removed, nor the project moved to another organization, between the look and the save.
        // Looked at again under them.
        let files = lock(&SAVING_ORG_FILES);
        let one = lock(&settings_page::SAVING_SETTINGS);
        let before = crate::settings::Settings::load().map_err(unusable)?;
        let org = before.project_org(&dir);
        if let Some(id) = new {
            usable(&org)?;
            let w = workflows::named_usable(&root()?, &org, id).map_err(|why| no(409, why))?;
            self.may_be_used(&Put::workflow(&w), &project)?;
        }
        let was = before.project_workflow(&dir);
        if was.as_deref() == new {
            drop((one, files));
            return self.project_settings_view(project_id);
        }
        let mut after = before.clone();
        after.put_project_workflow(&dir, new);
        self.save_settings(
            &before,
            &after,
            settings_page::SettingsChange {
                check_key: None,
                action: "project.workflow",
                subject: &format!("project/{project_id}"),
                detail: json!({"project": dir, "org": org, "workflow": new, "was": was}),
            },
        )?;
        drop((one, files));
        self.emit(0, 0, "state", json!({"project": project_id}));
        let mut view = self.project_settings_view(project_id)?;
        view["said"] = json!(format!(
            "New tasks of this project get the workflow {:?}. Tasks made before keep the one they were made with.",
            self.default_workflow(&project, &org)
        ));
        Ok(view)
    }

    /// What a project's settings view says of its workflow: the one it names, and the one its new tasks get.
    pub(super) fn project_workflow_view(&self, project: &Value) -> (Option<String>, String) {
        let org = self.org_of_project(project);
        (
            self.workflow_named_by(project),
            self.default_workflow(project, &org),
        )
    }

    /// A person moves a task to a step of its workflow, as its version of the workflow has it. The step's
    /// `enter` actions then run (`actions.rs`). Refused while the workflow is acting on the task. With
    /// `"again": true` the step is the one the task is in, and it is entered again: how a person runs a step
    /// once more whose agent could not start or whose command failed, with the step's own prompt and actions,
    /// which a message to the item does not set off.
    pub fn move_task(&self, task_id: i64, body: &Value) -> R<Value> {
        self.move_task_with(self.flow_claim(task_id)?, task_id, body)
    }

    /// The same by who holds the task already, and not the gate its turns start through: that is taken here.
    pub(super) fn move_task_with(
        &self,
        claim: actions::Claim,
        task_id: i64,
        body: &Value,
    ) -> R<Value> {
        let waited = self.message_that_waits(&self.row("tasks", task_id)?);
        let moved = self.move_task_claimed(task_id, body, waited);
        match &moved {
            // The task has come into a step: what that step says happens then, happens.
            Ok(v) if v["same"] != json!(true) => {
                let how = if body["again"] == json!(true) {
                    "again"
                } else {
                    "move"
                };
                self.flow_put_by_hand(claim, how)
            }
            _ => drop(claim),
        }
        moved
    }

    fn move_task_claimed(
        &self,
        task_id: i64,
        body: &Value,
        waited: Option<actions::Comment>,
    ) -> R<Value> {
        let to = body["step"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| no(400, "say which step: {\"step\": \"ID\"}"))?
            .to_string();
        self.not_for_a_chat(task_id, "move on a board")?;
        // The same lock a turn starts under: no turn of this task starts while it is being moved.
        let _one_at_a_time = self.starting.of(task_id);
        let task = self.row("tasks", task_id)?;
        let text = |k: &str| task[k].as_str().unwrap_or("").to_string();
        let (workflow, sha, from, state) = (
            text("workflow"),
            text("workflow_sha"),
            text("step"),
            text("state"),
        );
        let parsed = self.version(&sha)?;
        let step = step_of(&parsed, &to).ok_or_else(|| {
            let have: Vec<&str> = parsed["steps"]
                .as_array()
                .map(|s| s.iter().filter_map(|s| s["id"].as_str()).collect())
                .unwrap_or_default();
            no(
                400,
                format!(
                    "the workflow {workflow:?}, as this task follows it, has no step {to:?} (it has {})",
                    have.join(", ")
                ),
            )
        })?;
        let again = match &body["again"] {
            Value::Null | Value::Bool(false) => false,
            Value::Bool(true) => true,
            _ => return Err(no(400, "again is true or false")),
        };
        // A note in the person's words, for the next agent started on the item: optional.
        let message = actions::person_message(
            body,
            "a move",
            "{\"step\": \"ID\", \"message\": \"a note for the agent\"}",
        )?;
        if again && from != to {
            return Err(no(
                400,
                format!("again runs the step the task is in ({from:?}) once more; to go to {to:?}, leave again out"),
            ));
        }
        if from == to && !again {
            // The note would reach nobody.
            if !message.is_empty() {
                let run_again = if workflow == BUILTIN {
                    ""
                } else {
                    "\"again\": true runs the step again, with your note, and "
                };
                return Err(no(
                    409,
                    format!("this task is in the step {to:?} already, so nothing was done: {run_again}a message to the task reaches its agent"),
                ));
            }
            return Ok(json!({"ok": true, "same": true, "step": to}));
        }
        // An item that came from outside and was not let in has not run its step: running it "again" would run
        // it for the first time, on a stranger's text, without the person's letting it in.
        if again && actions::Flow::of(&task).waiting_for_person() == "held" {
            return Err(no(
                409,
                "this item came from outside and waits to be let in: Let it in runs its step",
            ));
        }
        if workflow == BUILTIN {
            return Err(no(
                409,
                "this task is on the built-in workflow, whose steps follow the task: start it, merge it, discard it, or \
                 send a follow-up to reopen it. A workflow of your own has steps you move a task between by hand",
            ));
        }
        // A step that takes no task by hand is still run again where the task already is: it got there by itself.
        if step["manual"] == json!(false) && !again {
            return Err(no(
                409,
                format!(
                    "the step {to:?} takes no task moved by hand (manual: false in the workflow)"
                ),
            ));
        }
        if TaskState::is_closed(&task) {
            self.ended_moves(&task, !again && step["final"] == json!(true), &message)?;
        }
        if self.running_session(task_id)?.is_some() {
            return Err(no(
                409,
                "a turn is running in this task; wait for it or stop it first",
            ));
        }
        // A step that starts its agent on entering is refused before the task moves while "Before you start" waits
        // to be read, as a start by hand is: the page then shows it, and the task is not left flagged in a step whose
        // agent could not start.
        if actions::starts_on_enter(step) {
            self.require_consent()?;
        }
        let mut visits = visits_of(&task);
        // A person's move ends a wait and begins a round: the task is where they put it, with every step's tries.
        let flow = actions::Flow::of(&task)
            .rested()
            .entering(step)
            .fresh_round(&visits)
            .text();
        let count = visits[to.as_str()].as_i64().unwrap_or(0) + 1;
        visits[to.as_str()] = json!(count);
        let mut detail = json!({"from": from, "to": to, "again": again, "fresh_round": true, "workflow": workflow, "workflow_sha": sha,
            "visits": count, "category": step["category"], "head": super::actions::head_of_task(&task)});
        if !message.is_empty() {
            detail["message"] = json!(message);
        }
        // The record first: a move that is not in it does not happen.
        self.rec("person", "task.move", &subject(task_id), detail)
        .map_err(|e| {
            no(
                500,
                format!("the move could not be written to the record ({e}), so the task was not moved"),
            )
        })?;
        if from != to {
            self.turn_stays_behind(task_id, step)?;
        }
        self.db(|c| {
            db::exec(
                c,
                &format!("UPDATE tasks SET step_ts = {IN_STEP_SINCE}, step = ?1, visits = ?2, flow = ?3 WHERE id = ?4"),
                params![to, visits.to_string(), flow, task_id],
            )
        })?;
        // The same step, run again: a turn stopped in its last visit is over too.
        self.drop_left(task_id);
        let name = |id: &str| {
            step_of(&parsed, id)
                .and_then(|s| s["name"].as_str())
                .unwrap_or(id)
                .to_string()
        };
        // Kept with the item until an agent is started on it, as a chosen outcome's message is: that agent is told
        // where the person put the item and why, whichever step starts it. An older one that no agent was told stays.
        let how = words_kept::moved_how(again, &name(&from), &name(&to));
        self.choice_made(
            task_id,
            if message.is_empty() {
                Value::Null
            } else {
                json!({"moved": how, "message": message, "from": from, "to": to, "ts": now()})
            },
            waited,
        );
        let said = if again {
            format!("{} started again by a person", name(&to))
        } else {
            format!("Moved from {} to {} by a person", name(&from), name(&to))
        };
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": self.moved_goes_along(&task, step, if message.is_empty() { format!("{said}.") } else { format!("{said}: {message}") }),
                "moved": {"from": from, "to": to, "again": again, "message": message}}),
        );
        self.emit(
            task_id,
            0,
            "state",
            json!({"state": state, "note": self.row("tasks", task_id)?["note"], "step": to}),
        );
        self.messages_to_ended(task_id);
        Ok(
            json!({"ok": true, "step": to, "from": from, "again": again, "visits": count, "message": message,
                "task": self.row("tasks", task_id)?}),
        )
    }

    /// Nothing starts on an item that has ended, whatever step it stands in, and no agent would be told a note. So it is only
    /// tidied away without one: into a `last` step, where nothing starts either. In the words of the card's own form
    /// (`CardPanel.tsx`).
    fn ended_moves(&self, task: &Value, last: bool, note: &str) -> R<()> {
        if last && note.is_empty() {
            return Ok(());
        }
        let why = match self.never_ran(task)? {
            _ if last => "it has ended, and no agent would be told the note: move it without one",
            true => super::tasks::NEVER_RAN,
            false => "it has ended: message it first, which opens it again",
        };
        Err(no(409, why))
    }

    /// The person moves an item by hand into another step, `to`: the turn its agent waited in line for (`turn_line.rs`)
    /// is of the step it leaves, and does not start any more. Where `to` starts its agent first of all, that turn takes the
    /// place over instead. What Workroom itself asks for stays, and so does a
    /// message: one of the person's that waited behind the turn has its place now, or else one of another agent's that
    /// starts the item's agent, and goes to the agent the item has then. The caller holds `starting`.
    pub(super) fn turn_stays_behind(&self, task_id: i64, to: &Value) -> R<()> {
        let under_way = self.behind_stays_behind(task_id, to);
        if to["on"]["enter"][0] == "start_agent" && !under_way {
            return Ok(());
        }
        self.turn_gives_place(task_id, to)
    }

    /// The turn of its agent that the item waits in line for does not start any more, and the item is in the step `to`: what
    /// waits with that turn has its place.
    pub(super) fn turn_gives_place(&self, task_id: i64, to: &Value) -> R<()> {
        let sql = "SELECT how, extra, step, by, again, stopped, (SELECT id FROM queued WHERE task_id = ?1 AND held = 0 \
                   ORDER BY now DESC, pos, id LIMIT 1) AS message FROM turn_line WHERE task_id = ?1 AND how = 'turn'";
        let Some(row) = self.db(|c| db::one(c, sql, params![task_id]))? else {
            return Ok(());
        };
        let text = |key: &str| row[key].as_str().unwrap_or("");
        if !turn_behind::is_of_step(&row, to) {
            return Ok(());
        }
        let on_enter = to["on"]["enter"].as_array();
        let waits_for_person =
            on_enter.is_some_and(|does| does.contains(&json!("wait_for_person")));
        let how = if row["message"].is_i64() {
            "message"
        } else if to["final"] != json!(true) && !waits_for_person && self.message_wakes(task_id) {
            // An ended item takes none, and one that waits for the person is given it once they have chosen: with a place
            // in the line it would not be among what needs them.
            "wake"
        } else {
            ""
        };
        // Not where a turn of another step has the place by now.
        let gives = |c: &Connection| {
            if how.is_empty() {
                let sql = "DELETE FROM turn_line WHERE task_id = ?1 AND how = 'turn' AND step = ?2";
                return db::exec(c, sql, params![task_id, text("step")]);
            }
            // Workroom's from here on; and that the person let the old turn go is not said of another agent's message.
            db::exec(
                c,
                "UPDATE turn_line SET how = ?2, prompt = '', extra = '', queued = ?3, preface = '', request = '', again = '', \
                 by = 'workroom', principal = '', stopped = 0, step = '', now = CASE ?2 WHEN 'wake' THEN 0 ELSE now END \
                 WHERE task_id = ?1 AND how = 'turn' AND step = ?4",
                params![task_id, how, row["message"].as_i64().unwrap_or(0), text("step")],
            )
        };
        self.db(|c| {
            let tx = db::write_tx(c)?;
            if gives(&tx)? > 0 {
                actions::said_goes_back(&tx, task_id, &row)?;
            }
            tx.commit().map_err(|e| format!("database: {e}"))
        })?;
        self.does_not_go_on(task_id);
        self.line_changed();
        Ok(())
    }

    /// The moves an item made, oldest first, as its conversation says each: `from`, `to` and `by`.
    pub(super) fn moves_of(&self, task_id: i64) -> Vec<Value> {
        self.db(|c| {
            db::rows(
                c,
                "SELECT data FROM events WHERE task_id = ?1 AND kind = 'note' AND data LIKE '%\"moved\"%' ORDER BY id",
                params![task_id],
            )
        })
        .unwrap_or_default()
        .iter()
        .filter_map(|r| serde_json::from_str::<Value>(r["data"].as_str()?).ok())
        .map(|d| d["moved"].clone())
        .filter(Value::is_object)
        .collect()
    }

    /// The steps an item came to, oldest first, as its conversation says each move.
    fn steps_been(&self, task_id: i64) -> Vec<String> {
        self.moves_of(task_id)
            .iter()
            .filter_map(|m| m["to"].as_str().map(str::to_string))
            .collect()
    }

    /// Whether a closed item stands in a step of its own workflow that is not final (merged or discarded where it was):
    /// a message that reopens it leaves it in that step, and begins a round there.
    pub(super) fn reopens_in_place(&self, task: &Value) -> bool {
        Self::on_own_workflow(task)
            && self
                .version(task["workflow_sha"].as_str().unwrap_or(""))
                .is_ok_and(|p| {
                    step_of(&p, task["step"].as_str().unwrap_or(""))
                        .is_none_or(|s| s["final"] != json!(true))
                })
    }

    /// A message reopens an item that stands in a final step of a workflow of the person's own: it goes back to the
    /// step where its work is done (`reopen_step`), by the person's hand, as a move like any other in the record
    /// (`task.move`, `"by": "reopen"`). The step's `enter` list does not run: the message is the work, and goes to
    /// that step as a message does. Either way every step has its full number of tries again (`actions/limits.rs`).
    /// Gives the step's name when the item moved. The caller holds `starting`.
    pub(super) fn reopen_in_workflow(&self, task_id: i64) -> R<Option<String>> {
        let task = self.row("tasks", task_id)?;
        if !Self::on_own_workflow(&task) {
            return Ok(None);
        }
        // Words kept from the round that ended ("The person chose approve: ...") are not about the new work. They went when
        // the item was closed, but for one that an older Workroom closed.
        self.db(|c| words_kept::drop_said(c, task_id))?;
        let text = |k: &str| task[k].as_str().unwrap_or("").to_string();
        let (workflow, sha, from) = (text("workflow"), text("workflow_sha"), text("step"));
        let parsed = self.version(&sha)?;
        let Some(left) = step_of(&parsed, &from).filter(|s| s["final"] == json!(true)) else {
            // Merged or discarded where it stood: it goes on from that step, whose present visit is the round's first.
            let mut before = visits_of(&task);
            before[from.as_str()] = json!((before[from.as_str()].as_i64().unwrap_or(0) - 1).max(0));
            let flow = actions::Flow::of(&task).fresh_round(&before).text();
            self.db(|c| {
                db::exec(
                    c,
                    "UPDATE tasks SET flow = ?1 WHERE id = ?2",
                    params![flow, task_id],
                )
            })?;
            return Ok(None);
        };
        let name = |s: &Value| {
            s["name"]
                .as_str()
                .filter(|n| !n.is_empty())
                .or(s["id"].as_str())
                .unwrap_or("")
                .to_string()
        };
        let Some(to) = reopen_step(&parsed, &from, &self.steps_been(task_id)) else {
            self.emit(
                task_id,
                0,
                "note",
                json!({"text": format!("It stays in {}: its workflow has no step where work is done to go back to.", name(left))}),
            );
            return Ok(None);
        };
        let step = step_of(&parsed, &to).cloned().unwrap_or(Value::Null);
        let mut visits = visits_of(&task);
        let flow = actions::Flow::of(&task)
            .rested()
            .fresh_round(&visits)
            .text();
        let count = visits[to.as_str()].as_i64().unwrap_or(0) + 1;
        visits[to.as_str()] = json!(count);
        // The record first: a move that is not in it does not happen.
        self.rec(
            "person",
            "task.move",
            &subject(task_id),
            json!({"from": from, "to": to, "by": "reopen", "fresh_round": true, "workflow": workflow, "workflow_sha": sha,
                "visits": count, "category": step["category"], "head": actions::head_of_task(&task)}),
        )
        .map_err(|e| {
            no(
                500,
                format!("the move could not be written to the record ({e}), so the item stays in {}", name(left)),
            )
        })?;
        self.db(|c| {
            db::exec(
                c,
                &format!("UPDATE tasks SET step_ts = {IN_STEP_SINCE}, step = ?1, visits = ?2, flow = ?3 WHERE id = ?4"),
                params![to, visits.to_string(), flow, task_id],
            )
        })?;
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": format!("Moved from {} back to {}, where its work is done: your message reopened it.", name(left), name(&step)),
                "moved": {"from": from, "to": to, "by": "reopen"}}),
        );
        Ok(Some(name(&step)))
    }

    /// A reopened item whose turn changed nothing is finished still (`nothing_since_merge`): it goes back to the final
    /// step its reopening took it from, as a move in the record (`"by": "unchanged"`), so that its step says what its
    /// state does. Nothing when its last move was not that reopening, or when that step is not a final one.
    pub(super) fn back_to_final(&self, task_id: i64) -> R<()> {
        let task = self.row("tasks", task_id)?;
        if !Self::on_own_workflow(&task) {
            return Ok(());
        }
        let Some(last) = self.moves_of(task_id).pop() else {
            return Ok(());
        };
        let text = |k: &str| task[k].as_str().unwrap_or("").to_string();
        let (workflow, sha, now) = (text("workflow"), text("workflow_sha"), text("step"));
        let to = last["from"].as_str().unwrap_or("").to_string();
        if last["by"] != "reopen" || last["to"] != now.as_str() {
            return Ok(());
        }
        let parsed = self.version(&sha)?;
        let Some(step) = step_of(&parsed, &to).filter(|s| s["final"] == json!(true)) else {
            return Ok(());
        };
        let name = |s: Option<&Value>| {
            s.and_then(|s| {
                s["name"]
                    .as_str()
                    .filter(|n| !n.is_empty())
                    .or(s["id"].as_str())
            })
            .unwrap_or("")
            .to_string()
        };
        let mut visits = visits_of(&task);
        let count = visits[to.as_str()].as_i64().unwrap_or(0) + 1;
        visits[to.as_str()] = json!(count);
        self.rec(
            "person",
            "task.move",
            &subject(task_id),
            json!({"from": now, "to": to, "by": "unchanged", "workflow": workflow, "workflow_sha": sha,
                "visits": count, "category": step["category"], "head": actions::head_of_task(&task)}),
        )
        .map_err(|e| no(500, format!("the move could not be written to the record ({e})")))?;
        self.db(|c| {
            db::exec(
                c,
                &format!("UPDATE tasks SET step_ts = {IN_STEP_SINCE}, step = ?1, visits = ?2 WHERE id = ?3"),
                params![to, visits.to_string(), task_id],
            )
        })?;
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": format!("Back in {} from {}: nothing changed since it was finished.", name(Some(step)), name(step_of(&parsed, &now))),
                "moved": {"from": now, "to": to, "by": "unchanged"}}),
        );
        Ok(())
    }

    /// A project's board: the steps of one workflow in the board's order, each with the project's tasks that are
    /// in it. The workflow is the one new tasks of the project get, or the one asked for; it is shown as its file
    /// is now, and when the file cannot be used, as the newest version a task of the project follows.
    pub fn board(&self, project_id: i64, workflow: Option<&str>) -> R<Value> {
        let project = self.row("projects", project_id)?;
        if project["kind"] == chats::CHATS {
            return Err(no(400, "quick chats have no board"));
        }
        let org = self.org_of_project(&project);
        let default = self.default_workflow(&project, &org);
        let id = match workflow.map(str::trim).filter(|w| !w.is_empty()) {
            Some(id) => workflow_id(id)?.to_string(),
            None => default.clone(),
        };
        // The cards and which of them a workflow is acting on, as one moment (`with_acted_on`).
        let (tasks, acted_on) = self.with_acted_on(|| {
            self.db(|c| {
                db::rows(
                    c,
                    &format!(
                        "SELECT id, title, state, note, org, workflow, workflow_sha, step, visits, named_agent, agent_name, created_ts, \
                         step_ts, flow, parent_id, own_agent, {} AS counts FROM seen_tasks WHERE project_id = ?1 ORDER BY id",
                        attempts::counts_as_work("id")
                    ),
                    params![project_id],
                )
            })
        })?;
        crate::test_hooks::wait(test_hook!("WORKROOM_TEST_VIEW_HOLD"));
        // A task from before organizations has none written, and is in the built-in one.
        let org_of = |t: &Value| match t["org"].as_str() {
            Some("") | None => crate::orgs::DEFAULT.to_string(),
            Some(o) => o.to_string(),
        };
        let here = |t: &Value| t["workflow"] == id.as_str() && org_of(t) == org;
        let now = self.load_workflow(&org, &id);
        let (sha, parsed, problem) = match now.as_ref().map(|l| (l, l.usable())) {
            Some((l, Ok(w))) => (l.sha.clone(), w.json(), None),
            other => {
                let why = match other {
                    Some((_, Err(ref why))) => format!("the workflow {id:?} cannot be used: {why}"),
                    _ => format!("the organization {org:?} has no workflow {id:?} any more"),
                };
                // The board of the tasks that are still on it, as the newest of them follows it.
                let Some(last) = tasks.iter().rev().find(|t| here(t)) else {
                    return Err(no(if other.is_some() { 409 } else { 404 }, why));
                };
                let sha = last["workflow_sha"].as_str().unwrap_or("").to_string();
                (sha.clone(), self.version(&sha)?, Some(why))
            }
        };
        let mut columns: Vec<Value> = board_steps(&parsed)
            .into_iter()
            .map(|s| {
                json!({"id": s["id"], "name": s["name"], "category": s["category"], "final": s["final"],
                    "manual": s["manual"], "agent": s["agent"], "about": s["about"], "next_move": s["next_move"],
                    "stall_after": s["stall_after"], "on_stall": s["on_stall"], "tasks": []})
            })
            .collect();
        // A step with a limit says how many are in it, as the limit counts them (`actions/room.rs`).
        let limit = |c: &Value| {
            step_of(&parsed, c["id"].as_str().unwrap_or("")).map(|s| s["max_items"].clone())
        };
        if columns.iter().any(|c| limit(c).is_some_and(|m| m.is_i64())) {
            let inside = self.in_steps(project_id, &org, &id);
            for c in &mut columns {
                if let Some(max) = limit(c).filter(Value::is_i64) {
                    let n = inside.get(c["id"].as_str().unwrap_or("")).copied();
                    (c["max_items"], c["in_step"]) = (max, json!(n.unwrap_or(0)));
                }
            }
        }
        let mut strays = Vec::new();
        let mut elsewhere: BTreeMap<(String, String), i64> = BTreeMap::new();
        for t in &tasks {
            if !here(t) {
                if t["counts"] == json!(0) {
                    continue;
                }
                *elsewhere
                    .entry((org_of(t), t["workflow"].as_str().unwrap_or("").to_string()))
                    .or_default() += 1;
                continue;
            }
            // The attempts at one piece of work are made into one card after this (`attempts_row.rs`).
            let mut card = t.clone();
            card["visits"] = visits_of(t);
            card["current"] = json!(t["workflow_sha"] == sha.as_str());
            // Since when it is in its step: a task from before the column was kept counts from when it was made.
            if t["step_ts"].as_i64().unwrap_or(0) <= 0 {
                card["step_ts"] = t["created_ts"].clone();
            }
            // Whether it waits for the person and why, the words offered, and what the workflow does on it now.
            card["status"] = self.flow_status(t, acted_on.has(t));
            // The card names the item's own agent; the one a step put on it is `agent_on`.
            actions::show_own_agent(&mut card);
            if let Some(o) = card.as_object_mut() {
                o.remove("flow");
                o.remove("own_agent");
                o.remove("counts");
            }
            match columns.iter_mut().find(|c| c["id"] == t["step"]) {
                Some(column) => {
                    if let Some(list) = column["tasks"].as_array_mut() {
                        list.push(card);
                    }
                }
                None => {
                    // Its step is not in this version: named as its own version has it.
                    let own = self.version(t["workflow_sha"].as_str().unwrap_or(""));
                    card["step_name"] = own
                        .ok()
                        .and_then(|v| {
                            step_of(&v, t["step"].as_str().unwrap_or("")).map(|s| s["name"].clone())
                        })
                        .unwrap_or(Value::Null);
                    strays.push(card);
                }
            }
        }
        Ok(json!({
            "project": project_id,
            "org": org,
            "workflow": {"id": id, "name": parsed["name"], "about": parsed["about"], "sha": sha, "start": parsed["start"],
                "builtin": id == BUILTIN, "default": id == default},
            "default": default,
            "problem": problem,
            "categories": workflows::CATEGORIES,
            "steps": columns,
            "strays": strays,
            "elsewhere": elsewhere.into_iter().map(|((org, workflow), tasks)| json!({"org": org, "workflow": workflow, "tasks": tasks})).collect::<Vec<_>>(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The example with a step that runs a command between its build and its review.
    fn with_check_of(text: &str) -> String {
        let out = text.replace(
            "  - id: review\n",
            "  - id: check\n    name: Checking\n    category: active\n    on:\n      enter:\n        - run_command: { run: [\"make\", \"test\"] }\n    outcomes:\n      ok: review\n      failed: build\n\n  - id: review\n",
        );
        assert_ne!(out, text);
        out
    }

    fn parsed(stem: &str, text: &str) -> Value {
        crate::workflows::parse(stem, text).unwrap().workflow.json()
    }

    #[test]
    fn a_reopened_item_goes_back_to_where_its_work_is_done_as_its_workflow_has_it() {
        let text = include_str!("../../../../docs/examples/workflows/build-and-review.yaml");
        let p = parsed("build-and-review", text);
        let been = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // The step it last worked in before it finished, not the reviewer's, which only reads, nor the person's wait.
        assert_eq!(
            reopen_step(
                &p,
                "finished",
                &been(&["build", "review", "approval", "finished"])
            ),
            Some("build".into())
        );
        // Nor a step whose agent tries things in a copy: a message there would reach nobody whose work is kept.
        let tries = text.replace("    access: read ", "    access: try ");
        assert_ne!(tries, text);
        assert_eq!(
            reopen_step(
                &parsed("build-and-review", &tries),
                "finished",
                &been(&["build", "review", "finished"])
            ),
            Some("build".into())
        );
        // Nor a step that only runs the tests, whether the item came through it last or it is all that is known.
        let tested = with_check_of(text);
        assert_eq!(
            reopen_step(
                &parsed("build-and-review", &tested),
                "finished",
                &been(&["build", "check", "review", "approval", "finished"])
            ),
            Some("build".into())
        );
        assert_eq!(
            reopen_step(
                &parsed("build-and-review", &tested),
                "finished",
                &been(&["check"])
            ),
            Some("build".into())
        );
        // With nothing known of its way, the first step where work is done.
        assert_eq!(reopen_step(&p, "finished", &[]), Some("build".into()));
        // A word of the final step's own says where it goes, as the built-in workflow's `reopen: doing` does.
        let said = text.replace(
            "      combined: review ",
            "      reopen: approval\n      combined: review ",
        );
        assert_ne!(said, text);
        assert_eq!(
            reopen_step(
                &parsed("build-and-review", &said),
                "finished",
                &been(&["build"])
            ),
            Some("approval".into())
        );
        let simple = parsed(BUILTIN, crate::workflows::BUILTIN_TEXT);
        assert_eq!(reopen_step(&simple, "done", &[]), Some("doing".into()));
        // A workflow with no step where work is done leaves it where it is.
        let waits = "schema: 1\nid: w\nname: W\nstart: a\nsteps:\n  - id: a\n    name: A\n    category: waiting\n    outcomes:\n      ok: b\n  - id: b\n    name: B\n    category: done\n";
        assert_eq!(
            reopen_step(&parsed("w", waits), "b", &been(&["a", "b"])),
            None
        );
    }

    /// Merged or discarded in a step that is not a last one, an item runs nothing any more: a move is refused there as in
    /// a last step, and not answered as done with the person's note dropped. Only to tidy it away it goes into a last step.
    #[test]
    fn an_item_that_has_ended_is_moved_only_into_a_last_step_and_without_a_note() {
        let p = crate::engine::finish_line::tests::place("closed-move", false);
        let t = p.task("a.txt", "two\n");
        let step = |id: &str, last: bool| json!({"id": id, "name": id, "category": "active", "max_visits": 3, "on": {}, "outcomes": {}, "final": last});
        let parsed =
            json!({"steps": [step("ask", false), step("review", false), step("end", true)]});
        p.e.db(|c| {
            db::exec(
                c,
                "INSERT INTO workflow_versions (sha, workflow, text, parsed, created_ts) VALUES ('w1', 'w', '', ?1, 1)",
                params![parsed.to_string()],
            )
        })
        .unwrap();
        p.set(
            "UPDATE tasks SET workflow = 'w', workflow_sha = 'w1', step = 'ask' WHERE id = ?1",
            t,
        );
        let to = |step: &str, again: bool| {
            let body = json!({"step": step, "message": "look at the blue part", "again": again});
            p.e.move_task(t, &body).map_err(|e| (e.status, e.text))
        };
        assert!(to("review", false).is_ok(), "one that is open goes");
        p.e.discard(t).unwrap();
        let (status, said) = to("ask", false).unwrap_err();
        assert!(
            status == 409 && said == crate::engine::tasks::NEVER_RAN,
            "{said}"
        );
        let turn = "INSERT INTO turns (session_id, prompt, state, started_ts) SELECT id, 'p', 'done', 1 FROM sessions WHERE task_id = ?1";
        p.set(turn, t);
        for state in ["discarded", "merged", "done"] {
            p.set(
                &format!("UPDATE tasks SET state = '{state}' WHERE id = ?1"),
                t,
            );
            for (step, again) in [("ask", false), ("end", false), ("review", true)] {
                let (status, said) = to(step, again).unwrap_err();
                assert_eq!(
                    (status, p.e.row("tasks", t).unwrap()["step"].as_str()),
                    (409, Some("review"))
                );
                let why = match step {
                    "end" => "move it without one",
                    _ => "message it first",
                };
                assert!(said.contains(why), "{state}: {said}");
            }
            let tidied = p.e.move_task(t, &json!({"step": "end"}));
            assert_eq!(tidied.map_err(|e| e.text).unwrap()["step"], "end");
            let now = p.e.row("tasks", t).unwrap();
            assert_eq!(
                (&now["step"], &now["state"]),
                (&json!("end"), &json!(state))
            );
            assert!(to("review", false).is_err(), "it does not go back");
            p.set("UPDATE tasks SET step = 'review' WHERE id = ?1", t);
        }
        let said = p.e.db(|c| {
            db::rows(
                c,
                "SELECT data FROM events WHERE task_id = ?1 AND data LIKE '%blue part%'",
                params![t],
            )
        });
        assert_eq!(
            said.unwrap().len(),
            1,
            "only the move that was made is said"
        );
    }
}
