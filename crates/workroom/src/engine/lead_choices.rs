//! What a project's coordinator (`leads.rs`) may choose for a task, as a person chooses it in New task: the named
//! agent it runs as, the workflow it is on, the goal it is in, and the tasks of the project whose summaries are handed
//! on to it, whole, as `@` hands one on (`referred.rs`).
//!
//! `project_status` lists the agents, workflows and goals there are, a line each. One that cannot be used now is not
//! offered: its line says why. What the coordinator chose is checked when it calls `start_task` ([`Engine::lead_chosen`])
//! and put into the task as it is made ([`Engine::with_chosen`]): at once, or, for a proposal, at the person's Start.

use super::agents_page::named_agent;
use super::for_project::Put;
use super::goals::goal_for_task;
use super::*;
use crate::agent_files::NamedAgent;
use crate::workflows::Listed;

/// How much of what an agent, a workflow or a goal says it is for `project_status` gives, in bytes.
const MAX_ABOUT: usize = 160;
/// How many tasks' summaries one task is given.
pub(super) const MAX_HANDED: usize = 5;

/// One line of a list: what it is called by, its name and what it is for, or why it cannot be used now.
fn line(id: &str, name: &str, about: &str, problem: Option<&str>) -> String {
    let mut out = format!("- {id}");
    if !name.is_empty() && name != id {
        out.push_str(&format!(" \u{201c}{name}\u{201d}"));
    }
    let first = |s: &str| s.trim().lines().next().unwrap_or("").to_string();
    match problem {
        Some(why) => out.push_str(&format!(": cannot be used now: {}", clip(&first(why), 300))),
        None if about.trim().is_empty() => {}
        None => out.push_str(&format!(": {}", clip(&first(about), MAX_ABOUT))),
    }
    out.push('\n');
    out
}

/// A part of a summary, from a byte on (moved back to a character's start), at most `most` bytes, with where to read on
/// when that is not all of it.
pub(super) fn part(text: &str, from: usize, most: usize) -> R<String> {
    if from > 0 && from >= text.len() {
        return Err(no(
            400,
            format!("from: the summary ends at byte {}", text.len()),
        ));
    }
    let at = |mut i: usize| {
        while !text.is_char_boundary(i) {
            i -= 1;
        }
        i
    };
    let start = at(from);
    let end = at((start + most).min(text.len()));
    if start == 0 && end == text.len() {
        return Ok(text.to_string());
    }
    let next = if end < text.len() {
        format!("to read on, call task_summary with \"from\": {end}")
    } else {
        "this is its end".to_string()
    };
    Ok(format!(
        "{}\n\n[Bytes {start} to {end} of {}: {next}.]",
        &text[start..end],
        text.len()
    ))
}

impl Engine {
    /// Why a task on the project in `dir` cannot run as a named agent, as the settings are now.
    fn agent_problem(&self, dir: &str, a: &NamedAgent) -> Option<String> {
        if let Err(why) = a.check_here(&self.agents()) {
            return Some(why);
        }
        let Some(entry) = self.agent_of_kind(dir, a.runs_as()) else {
            return Some(format!(
                "it runs {}, which this project's tasks cannot run (agent.kinds names what they can)",
                a.runs_as()
            ));
        };
        if !entry.program_found() {
            return Some("its agent program is not on this machine".into());
        }
        if a.mode == "accept-edits" && entry.rules.edits == agent::rules::Answer::Deny {
            return Some(
                "it allows file edits, and the person's rules let no agent change files".into(),
            );
        }
        self.may_have_tools_in(self.agents().org_of(dir), &a.tools)
            .and_then(|()| self.with_tools(entry, &a.tools))
            .err()
            .map(|r| r.text)
    }

    /// Until when a named agent's account rests after its usage limit, when no account of `agent.fallback` takes over.
    fn agent_rests(&self, dir: &str, a: &NamedAgent) -> Option<String> {
        let id = self.agent_of_kind(dir, a.runs_as())?.id;
        let (until, _) = self.resting(&id)?;
        let order = self.agents().fallback.clone();
        let taken_over = order.contains(&id)
            && order
                .iter()
                .any(|o| *o != id && self.can_run(o) && self.agent_of_kind(dir, o).is_some());
        (!taken_over).then(|| {
            format!(
                "its account has reached its usage limit, until {}",
                rest::when(until)
            )
        })
    }

    /// Why no task on the project in `dir` can go through a workflow now: its file, or an agent one of its steps names.
    fn workflow_problem(&self, dir: &str, org: &str, l: &Listed) -> Option<String> {
        let w = match l.usable() {
            Ok(w) => w,
            Err(why) => return Some(why),
        };
        w.steps
            .iter()
            .filter(|s| !s.agent.is_empty())
            .find_map(|s| {
                let why = match named_agent(org, &s.agent) {
                    Ok(a) => self.agent_problem(dir, &a)?,
                    Err(r) => r.text,
                };
                Some(format!("its step {:?} runs as {:?}: {why}", s.id, s.agent))
            })
    }

    /// The named agents, workflows and goals a task of the project may be given, a line each, for `project_status`.
    pub(super) fn lead_choices(&self, project: &Value) -> String {
        let org = self.org_of_project(project);
        let dir = project.folder();
        let list = |view: R<Value>, key: &str| -> Vec<Value> {
            view.ok()
                .and_then(|v| v[key].as_array().cloned())
                .unwrap_or_default()
        };
        let word = |v: &Value, key: &str| v[key].as_str().unwrap_or("").to_string();
        let mut out = String::new();
        let mut section = |head: &str, lines: Vec<String>| {
            out.push_str(&format!("\n{head}:"));
            if lines.is_empty() {
                out.push_str(" none.\n");
            } else {
                out.push('\n');
                out.push_str(&lines.concat());
            }
        };
        // Only what may be used for this project (`for_project.rs`).
        let agents = list(self.named_agents_for(project), "agents");
        let left_out = match self.agent_of_new_tasks(project) {
            Ok(gets) if gets.id.is_empty() => "the project's own agent".to_string(),
            Ok(gets) => format!(
                "{}, which its workspace says; no_named_agent: the project's own agent",
                gets.id
            ),
            Err(why) => format!(
                "refused now: {}; no_named_agent: the project's own agent",
                clip(&why, 300)
            ),
        };
        section(
            &format!("Named agents, for start_task's agent (left out: {left_out})"),
            agents
                .iter()
                .map(|v| {
                    let id = word(v, "id");
                    let problem = match named_agent(&org, &id) {
                        Ok(a) => self
                            .agent_problem(dir, &a)
                            .or_else(|| self.agent_rests(dir, &a)),
                        Err(r) => Some(r.text),
                    };
                    line(&id, &word(v, "name"), &word(v, "about"), problem.as_deref())
                })
                .collect(),
        );
        let (_, default) = self.project_workflow_view(project);
        section(
            &format!("Workflows, for start_task's workflow (left out: {default})"),
            list(self.workflows_view(&org), "workflows")
                .iter()
                .filter_map(|v| {
                    let id = word(v, "id");
                    let l = self.load_workflow(&org, &id)?;
                    let here = |w| self.may_be_used(&Put::workflow(w), project).is_ok();
                    if !l.usable().map_or(true, here) {
                        return None;
                    }
                    let mut about = word(v, "about");
                    if let (true, Ok(w)) = (about.trim().is_empty(), l.usable()) {
                        let steps: Vec<&str> = w.steps.iter().map(|s| s.name.as_str()).collect();
                        about = format!("steps {}", steps.join(", "));
                    }
                    let problem = self.workflow_problem(dir, &org, &l);
                    Some(line(&id, &word(v, "name"), &about, problem.as_deref()))
                })
                .collect(),
        );
        section(
            "Goals, for start_task's goal",
            list(self.goals_view(&org), "goals")
                .iter()
                .filter(|v| v["status"] != "done")
                .map(|v| {
                    let problem = match v["status"].as_str() {
                        _ if v["ok"] != json!(true) => Some(word(v, "problem")),
                        Some("active") => None,
                        other => Some(format!("it is {}", other.unwrap_or("not active"))),
                    };
                    line(
                        &word(v, "id"),
                        &word(v, "name"),
                        &word(v, "about"),
                        problem.as_deref(),
                    )
                })
                .collect(),
        );
        out
    }

    /// A task of the project the coordinator coordinates, by its number; another project's is not there for it, nor
    /// is a side question or a task's part.
    pub(super) fn lead_task(&self, project_id: i64, id: i64) -> R<Value> {
        self.row("tasks", id)
            .ok()
            .filter(|t| {
                t["project_id"].as_i64() == Some(project_id)
                    && t["side_of"] == 0
                    && t["part_of"] == 0
            })
            .ok_or_else(|| no(404, format!("there is no task {id} in the project")))
    }

    /// [`Engine::lead_task`], for one whose work is read: attempts at one piece of work are not there for a coordinator
    /// until the person has chosen.
    pub(super) fn lead_reads(&self, project_id: i64, id: i64) -> R<Value> {
        if self.open_attempts()?.contains(&id) {
            return Err(no(404, format!("there is no task {id} in the project")));
        }
        self.lead_task(project_id, id)
    }

    /// What a call of `start_task` chose, checked as things are now: `agent`, `workflow` and `goal` by their ids, each
    /// with its name (`agent_name`, ...) for the person's card, `summaries`, the tasks whose summaries go with it,
    /// `after`, those it is to start after, and `changes`, what it is expected to change.
    /// Only what was chosen is in it.
    pub(super) fn lead_chosen(&self, project: &Value, args: &Value) -> R<Value> {
        let org = self.org_of_project(project);
        let dir = project.folder();
        let text = |k: &str| Some(args[k].as_str()?.trim()).filter(|s| !s.is_empty());
        let mut chosen = json!({});
        if let Some(id) = text("agent") {
            let a = self.agent_for_project(project, id)?;
            if let Some(why) = self
                .agent_problem(dir, &a)
                .or_else(|| self.agent_rests(dir, &a))
            {
                return Err(no(
                    400,
                    format!("the named agent {id:?} cannot be used: {why}"),
                ));
            }
            chosen["agent"] = json!(id);
            chosen["agent_name"] = json!(a.name);
        }
        if args["no_named_agent"] == json!(true) {
            if chosen["agent"].is_string() {
                return Err(no(400, "agent and no_named_agent: say one of them"));
            }
            chosen["no_named_agent"] = json!(true);
        }
        if let Some(id) = text("workflow") {
            let l = Some(id)
                .filter(|id| crate::workflows::word_ok(id))
                .and_then(|id| self.load_workflow(&org, id))
                .ok_or_else(|| {
                    no(
                        400,
                        format!("there is no workflow {id:?}: project_status lists them"),
                    )
                })?;
            if let Some(why) = self.workflow_problem(dir, &org, &l) {
                return Err(no(
                    400,
                    format!("the workflow {id:?} cannot be used: {why}"),
                ));
            }
            if let Ok(w) = l.usable() {
                self.may_be_used(&Put::workflow(w), project)?;
            }
            chosen["workflow"] = json!(id);
            chosen["workflow_name"] = json!(l.usable().map(|w| w.name.clone()).unwrap_or_default());
        }
        if let Some(id) = text("goal") {
            chosen["goal_name"] = json!(goal_for_task(&org, id)?.name);
            chosen["goal"] = json!(id);
        }
        let wrong = || {
            no(
                400,
                format!("summaries: a list of at most {MAX_HANDED} task numbers of this project"),
            )
        };
        let mut handed: Vec<i64> = Vec::new();
        if !args["summaries"].is_null() {
            for n in args["summaries"].as_array().ok_or_else(wrong)? {
                let n = n.as_i64().ok_or_else(wrong)?;
                let task = self.lead_reads(project["id"].as_i64().unwrap_or(0), n)?;
                if let Some(said) = self.not_shown_yet(&task) {
                    return Err(no(409, said));
                }
                if !handed.contains(&n) {
                    handed.push(n);
                }
            }
        }
        if handed.len() > MAX_HANDED {
            return Err(wrong());
        }
        if !handed.is_empty() {
            chosen["summaries"] = json!(handed);
        }
        let after = self.after_of_new_task(project["id"].as_i64().unwrap_or(0), &args["after"])?;
        if !after.is_empty() {
            chosen["after"] = json!(after);
        }
        let changes = named_files::expected(&args["changes"])?;
        if !changes.is_empty() {
            chosen["changes"] = json!(changes);
        }
        Ok(chosen)
    }

    /// The body a task is made from, with what the coordinator chose for it put in, and the tasks whose summaries go
    /// with it, for `note_referred`. The summaries are built here, as the task is made.
    pub(super) fn with_chosen(
        &self,
        mut body: Value,
        chosen: &Value,
    ) -> R<(Value, Vec<(i64, String)>)> {
        for key in ["agent", "workflow", "goal"] {
            if let Some(id) = chosen[key].as_str() {
                body[key] = json!(id);
            }
        }
        if chosen["no_named_agent"] == json!(true) {
            body["no_named_agent"] = json!(true);
        }
        for key in ["after", "changes"] {
            if chosen[key].is_array() {
                body[key] = chosen[key].clone();
            }
        }
        if let Some(tasks) = chosen["summaries"].as_array() {
            body["attachments"] = tasks.iter().map(|n| json!({ "task": n })).collect();
        }
        self.with_referred(0, &body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_summary_can_be_read_on_to_its_end() {
        assert_eq!(part("short", 0, 100).ok().unwrap(), "short");
        let text = "é".repeat(50);
        let (mut from, mut read) = (0, String::new());
        loop {
            let p = part(&text, from, 33).ok().unwrap();
            let (said, rest) = p.split_once("\n\n[Bytes ").unwrap();
            read.push_str(said);
            match rest.split_once("\"from\": ") {
                Some((_, n)) => from = n.trim_end_matches(".]").parse().unwrap(),
                None => break,
            }
        }
        assert_eq!(read, text);
        assert!(part(&text, 100, 33).is_err());
    }

    #[test]
    fn a_choice_is_one_line_and_one_that_cannot_be_used_says_why() {
        assert_eq!(
            line("builder", "Code builder", "Builds.\nMore of it.", None),
            "- builder \u{201c}Code builder\u{201d}: Builds.\n"
        );
        assert_eq!(line("ship", "ship", "", None), "- ship\n");
        assert_eq!(
            line("ship", "Ship", "Ships.", Some("line 3: no step\nmore")),
            "- ship \u{201c}Ship\u{201d}: cannot be used now: line 3: no step\n"
        );
    }
}
