//! Organizations, from the page's side: listed from their files, made, changed and removed; which one a project
//! and a task belong to; and the organization each record entry is written with.
//!
//! The files are the organization (`crate::orgs`). The engine keeps nothing of them but what a task was made
//! with: the task's row holds the organization's id, name and standing notes as they were then, so what a task's
//! author is told, and where its record entries are counted, cannot change under it.

use serde_json::{json, Value};

use super::agents_page::SAVING_ORG_FILES;
use super::*;
use crate::agent_files;
use crate::orgs::{self, Org, DEFAULT};
use crate::workspaces;

/// The settings folder, where the organizations are.
pub(super) fn root() -> R<PathBuf> {
    orgs::root().ok_or_else(|| {
        no(
            409,
            "no place for organizations: set HOME or WORKROOM_CONFIG",
        )
    })
}

/// An organization that can be used, as its files say it now. One that is not there is not found; one whose
/// `org.md` is wrong is refused with the reason.
pub(super) fn usable(id: &str) -> R<Org> {
    let root = match orgs::root() {
        Some(root) => root,
        // With no settings folder there is the built-in organization, with nothing written for it.
        None if id == DEFAULT => return Ok(Org::builtin()),
        None => return Err(root().unwrap_err()),
    };
    match orgs::read(&root, id) {
        Ok(Some(org)) => Ok(org),
        Ok(None) => Err(not_found("organization", id)),
        Err(why) => Err(conflict(orgs::cannot_use(id, &why))),
    }
}

use super::org_files::{cannot_remove, inside, FileEntry};

/// The limits of `what` ("an organization") as a request changes them: `{"rules.commands": "ask", "sessions.reach": ""}`,
/// each key one of `keys`, an empty word or null taking that limit away, and a key left out staying as `was` has it.
pub(super) fn limits_of(
    body: &Value,
    was: &[(String, String)],
    keys: &[&str],
    what: &str,
) -> R<Vec<(String, String)>> {
    let mut out: Vec<(String, String)> = was.to_vec();
    let Some(asked) = body.as_object() else {
        return match body {
            Value::Null => Ok(out),
            _ => Err(no(400, "limits is an object of a limit's key and its word")),
        };
    };
    for (key, word) in asked {
        if !keys.contains(&key.as_str()) {
            return Err(no(
                400,
                format!(
                    "{key} is not a limit {what} has (it has {})",
                    keys.join(", ")
                ),
            ));
        }
        let word = match word {
            Value::Null => "",
            Value::String(w) => w.trim(),
            _ => return Err(no(400, format!("{key} is a word"))),
        };
        out.retain(|(k, _)| k != key);
        if !word.is_empty() {
            out.push((key.clone(), word.to_string()));
        }
    }
    out.sort_by_key(|(k, _)| orgs::LIMIT_KEYS.iter().position(|l| l == k));
    Ok(out)
}

/// Which of an organization's `limits` are the same for everyone in it, as a request changes that:
/// `{"rules.commands": true}`. A key left out stays as `was` has it, also when the limit's word changes, and one whose limit
/// is gone goes with it.
fn only_of(body: &Value, was: &[String], limits: &[(String, String)]) -> R<Vec<String>> {
    let mut out: Vec<String> = was.to_vec();
    let limited = |key: &str| limits.iter().any(|(k, _)| k == key);
    let none = serde_json::Map::new();
    let asked = match body {
        Value::Null => &none,
        Value::Object(asked) => asked,
        _ => {
            return Err(bad_input(
                "only is an object of a limit's key and true or false",
            ))
        }
    };
    for (key, same) in asked {
        // `sandbox.off`, which a workspace has not, holds for this whole computer already.
        if !workspaces::LIMIT_KEYS.contains(&key.as_str()) {
            return Err(bad_input(format!(
                "{key} is not a limit that can be the same for everyone ({} can)",
                workspaces::LIMIT_KEYS.join(", ")
            )));
        }
        let Some(same) = same.as_bool() else {
            return Err(bad_input(format!("only: {key} is true or false")));
        };
        out.retain(|k| k != key);
        if same {
            if !limited(key) {
                return Err(bad_input(format!(
                    "{key} has no limit to be the same for everyone: set one with it"
                )));
            }
            out.push(key.clone());
        }
    }
    out.retain(|key| limited(key));
    out.sort_by_key(|k| orgs::LIMIT_KEYS.iter().position(|l| l == k));
    Ok(out)
}

/// The accounts a new organization may use, as asked: none said is every one, as before there was a choice.
fn picked_accounts(asked: &Value) -> R<Option<Vec<String>>> {
    if asked.is_null() {
        return Ok(None);
    }
    let ids = asked.as_array().and_then(|list| {
        let id = |v: &Value| v.as_str().map(str::to_string);
        list.iter().map(id).collect::<Option<Vec<_>>>()
    });
    match ids {
        Some(ids) => Ok(Some(ids)),
        None => Err(no(400, "accounts is a list of account ids")),
    }
}

impl Engine {
    /// A reach of the settings (`messages.reach`, `sessions.reach`) as what holds a task lets its agent have it
    /// ([`Engine::holds_task`]). None at all where that cannot be read.
    pub(super) fn reach_of_task(&self, task_id: i64, key: &str, settings: &str) -> String {
        let holds = self.task(task_id).and_then(|task| self.holds_task(&task));
        holds.map_or_else(|_| "off".to_string(), |holds| holds.reach(key, settings))
    }

    /// `messages.reach` for the agent at work on a task, as its organization and its workspace let it have it.
    pub(super) fn messages_reach_of(&self, task_id: i64) -> String {
        let settings = self.agents().messages_reach;
        self.reach_of_task(task_id, crate::settings::MESSAGES_REACH, settings)
    }

    /// `sessions.reach` for the agent at work on a task, as its organization and its workspace let it have it.
    pub(super) fn sessions_reach_of(&self, task_id: i64) -> String {
        let settings = self.agents().sessions_reach;
        self.reach_of_task(task_id, crate::settings::SESSIONS_REACH, settings)
    }

    /// The organization a task was made in. A task from before there were organizations was made in the built-in
    /// one.
    pub(super) fn org_of_task(&self, task_id: i64) -> String {
        self.task(task_id)
            .ok()
            .map(|t| t.org)
            .filter(|org| !org.is_empty())
            .unwrap_or_else(|| DEFAULT.into())
    }

    /// The organization an entry of the record belongs to, by what it is about: a task (its subject, or the task
    /// a decision names) or a project. An entry about the machine (its settings, its accounts, "Before you
    /// start") belongs to none.
    pub(super) fn org_of_subject(&self, subject: &str, detail: &LMap) -> Option<String> {
        let number = |text: &str| text.parse::<i64>().ok();
        if let Some(task) = subject.strip_prefix("task/").and_then(number) {
            return Some(self.org_of_task(task));
        }
        if let Some(project) = subject.strip_prefix("project/").and_then(number) {
            return self
                .row("projects", project)
                .ok()
                .map(|p| self.org_of_project(&p));
        }
        match detail.get("task") {
            Some(LValue::Int(task)) => number(task).map(|t| self.org_of_task(t)),
            _ => None,
        }
    }

    /// The named agents a task on a project can be started as: those of the project's organization that may be used for it.
    pub fn named_agents_of_project(&self, project_id: i64) -> R<Value> {
        self.named_agents_for(&self.row("projects", project_id)?)
    }

    /// The same for a project's row. A file that cannot be read at all stays in it, with what is wrong, as in the list of
    /// its organization, unless it says that it is for another workspace.
    pub(super) fn named_agents_for(&self, project: &Value) -> R<Value> {
        let org = self.org_of_project(project);
        let mut view = self.named_agents(&org)?;
        // Quick chats are in no project, and may have any.
        if project["kind"] == chats::CHATS {
            return Ok(view);
        }
        let all = self.agents();
        let here = all.workspaces.get(project.folder());
        let mut others = 0;
        if let Some(agents) = view["agents"].as_array_mut() {
            agents.retain(|v| {
                let its = v["workspace"].as_str().unwrap_or("");
                let id = v["id"].as_str().unwrap_or("");
                let ours = here.is_some_and(|w| w == its);
                let may = its.is_empty()
                    || self.agent_for_project(project, id).is_ok()
                    || (ours && super::agents_page::named_agent(&org, id).is_err());
                // One that cannot be used, as where its workspace is wrong or gone, is not left out for being another's.
                others += usize::from(!may && !ours && v["ok"] == json!(true));
                may
            });
        }
        // How many of the organization's are for other workspaces, so that a list without them can say so.
        view["for_others"] = json!(others);
        Ok(view)
    }

    /// The person's projects that are in an organization, by their ids.
    pub(super) fn projects_in(&self, org: &str) -> R<Vec<Value>> {
        let all = self.db(project_folder::all)?;
        Ok(all
            .into_iter()
            .filter(|p| p["kind"] != chats::CHATS && self.org_of_project(p) == org)
            .collect())
    }

    /// Every organization as its files are now: what its `org.md` says, its named agents, the projects in it, and
    /// each file that is not used with what is wrong with it.
    pub fn orgs_view(&self) -> R<Value> {
        let root = root()?;
        let here = self.agents();
        let mut out = Vec::new();
        for l in orgs::list(&root) {
            let mut problems: Vec<Value> = Vec::new();
            let mut v = match &l.org {
                Ok(org) => {
                    let mut v = org.json();
                    v["ok"] = json!(true);
                    // Which of setup's answers to "how much do agents decide on their own" its notes hold.
                    v["initiative"] = json!(super::guidance::initiative_of(&org.notes));
                    v
                }
                Err(why) => {
                    problems.push(
                        json!({"file": inside(&root, &l.folder.join("org.md")), "problem": why}),
                    );
                    json!({"id": l.id, "ok": false, "problem": why})
                }
            };
            let agents: Vec<Value> = l
                .agents
                .into_iter()
                .map(|a| {
                    let its = a.workspace();
                    let usable = a.agent.and_then(|x| {
                        x.check_here(&here)?;
                        super::agents_page::cannot_be_for(&x, &l.id).map_or(Ok(x), Err)
                    });
                    match usable {
                        Ok(x) => {
                            let mut v = x.json();
                            v["ok"] = json!(true);
                            v
                        }
                        Err(why) => {
                            problems.push(json!({"file": inside(&root, &a.file), "problem": why}));
                            json!({"id": a.id, "ok": false, "problem": why, "workspace": its})
                        }
                    }
                })
                .collect();
            // `orgs/default` is not the built-in organization: that one's workspaces are not shown a second time.
            let builtin = l.id == DEFAULT && l.folder == root;
            let workspaces = match l.id == DEFAULT && !builtin {
                true => Vec::new(),
                false => workspaces::list(&root, &l.id),
            };
            let projects = self.projects_in(&l.id)?;
            let word = |p: &Value| here.workspaces.get(p.folder()).map(String::as_str);
            for w in &workspaces {
                let wrong = match &w.workspace {
                    Err(why) => vec![why.clone()],
                    Ok(it) => for_project::wrong_words(&root, &l.id, it),
                };
                for why in wrong {
                    problems.push(json!({"file": inside(&root, &w.file), "problem": why}));
                }
            }
            v["workspaces"] = json!(workspaces
                .iter()
                .map(|w| {
                    let its = projects.iter().filter(|p| word(p) == Some(&w.id));
                    let mut v = w.json(&its.map(|p| p["id"].clone()).collect::<Vec<_>>());
                    // Which of its two words for new tasks cannot be used any more, and why: `agent_problem`.
                    for word in for_project::WORDS {
                        let wrong = w
                            .workspace
                            .as_ref()
                            .ok()
                            .and_then(|it| for_project::wrong_word(&root, &l.id, it, word));
                        if let Some(why) = wrong {
                            v[format!("{word}_problem")] = json!(why);
                        }
                    }
                    v
                })
                .collect::<Vec<_>>());
            v["builtin"] = json!(builtin);
            v["folder"] = json!(l.folder.display().to_string());
            v["agents"] = json!(agents);
            v["problems"] = json!(problems);
            v["projects"] = json!(projects.iter().map(|p| p["id"].clone()).collect::<Vec<_>>());
            out.push(v);
        }
        Ok(json!({"folder": root.join("orgs").display().to_string(), "orgs": out}))
    }

    /// A new organization: a folder with an `org.md`, and the places for its agents and workflows. Its id is
    /// given, or made from its name. A folder of that name with no `org.md` (what a removal leaves when other
    /// files are kept there) becomes the organization, with what it holds.
    pub fn add_org(&self, body: &Value) -> R<Value> {
        let root = root()?;
        let text = |k: &str| body[k].as_str().unwrap_or("").trim().to_string();
        let id = match text("id") {
            id if id.is_empty() => agent_files::id_from(&text("name")),
            id => id,
        };
        let limits = limits_of(&body["limits"], &[], &orgs::LIMIT_KEYS, "an organization")?;
        let org = Org {
            id: id.clone(),
            name: text("name"),
            about: text("about"),
            notes: text("notes").replace("\r\n", "\n"),
            only: only_of(&body["only"], &[], &limits)?,
            limits,
        };
        org.check().map_err(|why| no(400, why))?;
        let picked = picked_accounts(&body["accounts"])?;
        let _one = lock(&SAVING_ORG_FILES);
        let dir = orgs::folder_of(&root, &id);
        // A folder with an org.md is an organization. One without is what a removal leaves when the person keeps
        // other files there (or a folder made by hand): the new organization is made in it, with those files.
        if id == DEFAULT || dir.join("org.md").symlink_metadata().is_ok() {
            return Err(no(409, format!("there is an organization {id:?} already")));
        }
        // Only a real folder in the settings folder's orgs/ is taken over: a link would make a folder elsewhere (its
        // workflows, their commands) this organization's own, and a file is no folder to make one in.
        let reused = match dir.symlink_metadata() {
            Err(_) => false,
            Ok(m) if m.is_dir() => true,
            Ok(m) => {
                return Err(no(
                    409,
                    format!(
                        "{} is there already and is {}, not a folder: move it away, or give the organization another id",
                        dir.display(),
                        if m.file_type().is_symlink() { "a link" } else { "a file" }
                    ),
                ))
            }
        };
        // Before the organization is there: one that could use every account for a moment is not made. Should it not
        // be made after this, each account is still for all the organizations it was for.
        self.accounts_of_new_org(&root, &id, picked.as_deref())?;
        let file = orgs::save(&root, &org).map_err(|why| no(500, why))?;
        let mut detail = org.json();
        detail["org"] = json!(id);
        detail["file"] = json!(inside(&root, &file));
        detail["reused"] = json!(reused);
        let entry = FileEntry {
            action: "org.add",
            subject: &format!("org/{id}"),
            detail,
        };
        if let Err(refused) = self.record_written(&file, None, entry) {
            for d in ["agents", "workflows", ""] {
                let _ = std::fs::remove_dir(dir.join(d));
            }
            return Err(refused);
        }
        Ok(json!({
            "ok": true,
            "org": org.json(),
            "reused": reused,
            "said": if reused {
                format!("{} was there already, with files of its own; they are this organization's now.", dir.display())
            } else {
                String::new()
            },
        }))
    }

    /// The new organization `id` may use the accounts `picked` and no other of the settings file's: an account that
    /// every organization may use, and is not picked, is for the ones there are now. One that is picked and is for
    /// some only is for the new one too. The computer's own logins are in no table and stay everyone's. With none said
    /// each account stays everyone's or some's; only one that is still for one of this name that was removed is not this
    /// one's.
    fn accounts_of_new_org(&self, root: &Path, id: &str, picked: Option<&[String]>) -> R<()> {
        let _one = lock(&settings_page::SAVING_SETTINGS);
        let before = crate::settings::Settings::load().map_err(unusable)?;
        let there = before.account_ids();
        let said = picked.is_some();
        let picked = picked.unwrap_or_default();
        if let Some(gone) = picked.iter().find(|a| !there.contains(a)) {
            return Err(no(400, format!("there is no account {gone:?}")));
        }
        let mut others = orgs::folders(root);
        others.retain(|o| o != id && o != DEFAULT);
        others.insert(0, DEFAULT.to_string());
        let mut after = before.clone();
        let mut changed = Vec::new();
        for account in there {
            let Some(mut text) = before.account_text(&account) else {
                continue;
            };
            let mut only = text.org_ids();
            match (picked.contains(&account), only.is_empty()) {
                (false, true) if said => only.clone_from(&others),
                (true, false) if !only.iter().any(|o| o == id) => only.push(id.to_string()),
                // Still for one of this name that was removed.
                (false, false) if only.iter().any(|o| o == id) => {
                    only.retain(|o| o != id);
                    // A list with none in it would be every organization's.
                    if only.is_empty() {
                        return Err(no(
                            409,
                            format!(
                                "the account {} is only for an organization {id:?} that was removed: pick it for \
                                 this one, say on Accounts who may use it, or give this one another id",
                                self.account_name(&account)
                            ),
                        ));
                    }
                }
                _ => continue,
            }
            text.orgs = only.join(",");
            after.put_account(&account, Some(&text));
            changed.push(account);
        }
        if !changed.is_empty() {
            let accounts = if said { picked } else { &changed };
            let action = match said {
                true => "org.accounts",
                false => "org.accounts_not_its",
            };
            self.save_settings(
                &before,
                &after,
                settings_page::SettingsChange {
                    check_key: None,
                    action,
                    subject: &format!("org/{id}"),
                    detail: json!({"org": id, "accounts": accounts}),
                },
            )?;
        }
        Ok(())
    }

    /// An organization's name, one line about it, or standing notes changed: its `org.md` is written again. A key
    /// left out stays as it is. The built-in organization gets its `org.md` the first time.
    pub fn change_org(&self, id: &str, body: &Value) -> R<Value> {
        let root = root()?;
        let _one = lock(&SAVING_ORG_FILES);
        let was = usable(id)?;
        let pick = |k: &str, was: &str| match body.get(k) {
            Some(v) => v.as_str().unwrap_or("").trim().replace("\r\n", "\n"),
            None => was.to_string(),
        };
        let limits = limits_of(
            &body["limits"],
            &was.limits,
            &orgs::LIMIT_KEYS,
            "an organization",
        )?;
        let org = Org {
            id: id.to_string(),
            name: pick("name", &was.name),
            about: pick("about", &was.about),
            notes: pick("notes", &was.notes),
            only: only_of(&body["only"], &was.only, &limits)?,
            limits,
        };
        org.check().map_err(|why| no(400, why))?;
        if org == was {
            return Ok(json!({"ok": true, "org": org.json(), "same": true}));
        }
        let file = orgs::folder_of(&root, id).join("org.md");
        let before = std::fs::read_to_string(&file).ok();
        orgs::save(&root, &org).map_err(|why| no(500, why))?;
        let mut detail = org.json();
        // Said also when there is none now, so that the entry which took the last one out shows it.
        detail["only"] = json!(org.only);
        detail["org"] = json!(id);
        detail["file"] = json!(inside(&root, &file));
        self.record_written(
            &file,
            before.as_deref(),
            FileEntry {
                action: "org.change",
                subject: &format!("org/{id}"),
                detail,
            },
        )?;
        Ok(json!({"ok": true, "org": org.json()}))
    }

    /// An organization taken away: its `org.md`, its named agents' files and its workspaces' are removed, and the record
    /// keeps what each said. Refused while a project is in it. Anything else a person keeps in the folder (workflows,
    /// notes of their own, a `.git`, a link) is left, and the answer says so; the folder goes only when it is empty.
    /// The tools' keys that were for it: `services/key.rs`, which calls this.
    pub(super) fn remove_org_files(&self, id: &str) -> R<Value> {
        let root = root()?;
        if id == DEFAULT {
            return Err(no(
                409,
                "the built-in organization is the settings folder itself, and is not removed",
            ));
        }
        if !orgs::id_ok(id) {
            return Err(not_found("organization", id));
        }
        let _one = lock(&SAVING_ORG_FILES);
        let dir = orgs::folder_of(&root, id);
        // One whose org.md is wrong can still be removed: only a folder that is not there is not found.
        if !dir.is_dir() {
            return Err(not_found("organization", id));
        }
        let using = self.projects_in(id)?;
        if !using.is_empty() {
            let names: Vec<&str> = using
                .iter()
                .map(|p| p["name"].as_str().unwrap_or(""))
                .collect();
            return Err(no(
                409,
                format!(
                    "the organization {id:?} still has {}: {}. Put each in another organization first",
                    if names.len() == 1 { "a project" } else { "projects" },
                    names.join(", ")
                ),
            ));
        }
        // What waits for a paused agent would never start: nobody could start that agent again.
        let paused: Vec<String> = self
            .agents_paused()
            .into_iter()
            .filter(|p| p.org == id)
            .map(|p| p.name)
            .collect();
        if !paused.is_empty() {
            return Err(no(
                409,
                format!(
                    "the organization {id:?} has {} you paused: {}. Start {} again on the Agents page first",
                    if paused.len() == 1 { "an agent" } else { "agents" },
                    paused.join(", "),
                    if paused.len() == 1 { "it" } else { "them" }
                ),
            ));
        }
        let agents_dir = orgs::agents_of(&root, id);
        let agents = agent_files::list(&agents_dir);
        let mut files = vec![dir.join("org.md")];
        files.extend(agents.iter().map(|a| a.file.clone()));
        let of_workspaces = workspaces::own_folders(&root, id);
        files.extend(of_workspaces.iter().map(|d| d.join(workspaces::FILE)));
        let mut kept: Vec<(PathBuf, String)> = files
            .into_iter()
            .filter_map(|f| std::fs::read_to_string(&f).ok().map(|text| (f, text)))
            .collect();
        // And what each agent had learned.
        for a in &agents {
            kept.extend(agent_files::learned::kept(&agents_dir, &a.id));
        }
        let detail = json!({
            "org": id,
            "files": kept.iter().map(|(f, text)| json!({"file": inside(&root, f), "text": text})).collect::<Vec<_>>(),
        });
        let files: Vec<&PathBuf> = kept.iter().map(|(f, _)| f).collect();
        self.remove_recorded(
            &files,
            FileEntry {
                action: "org.remove",
                subject: &format!("org/{id}"),
                detail,
            },
            cannot_remove,
        )?;
        for d in &of_workspaces {
            let _ = std::fs::remove_dir(d);
        }
        for a in &agents {
            agent_files::learned::remove_folders(&agents_dir, &a.id);
        }
        self.org_was_removed(id);
        // What was suggested for its agents waits for nobody any more.
        self.emit(0, 0, "state", json!({"org": id}));
        for d in ["agents", "workflows", "workspaces", ""] {
            let _ = std::fs::remove_dir(dir.join(d));
        }
        let left = dir.exists();
        Ok(json!({
            "ok": true,
            "left": left,
            "said": if left {
                format!("Its org.md, its named agents and its workspaces are removed. {} holds other files, which are left as they are; an organization added again with the id {id:?} has them.", dir.display())
            } else {
                String::new()
            },
        }))
    }

    /// Whether a folder can be put in an organization, and in one of its workspaces or none, as a project: the organization
    /// can be used, and what the settings file names for that folder could be used there.
    /// [`Engine::set_project_org`] and [`Engine::set_project_workspace`] ask the same as they save.
    pub(super) fn may_be_in(&self, dir: &str, org: &str, workspace: Option<&str>) -> R<()> {
        usable(org).map_err(named_in_body)?;
        if let Some(id) = workspace {
            super::workspaces::usable_in(org, id)?;
        }
        let settings = crate::settings::Settings::load().map_err(unusable)?;
        self.may_move(&settings, dir, (org, workspace))
    }

    /// Whether a project could be put there now, and why not, for a page that shows a refused move: the refusal goes when its
    /// cause is put right. `to`: an organization, or none for its own; `workflow`: the one it would name there (empty: none),
    /// where the move says so. It changes nothing.
    pub fn may_move_now(
        &self,
        project_id: i64,
        to: Option<&str>,
        workspace: Option<&str>,
        workflow: Option<&str>,
    ) -> R<Value> {
        let project = self.project(project_id)?;
        let dir = project.folder();
        let mut settings = crate::settings::Settings::load().map_err(unusable)?;
        let org = to.map_or_else(|| settings.project_org(dir), String::from);
        if let Some(id) = workflow {
            settings.put_project_workflow(dir, Some(id).filter(|id| !id.is_empty()));
        }
        let workspace = workspace.filter(|id| !id.is_empty());
        let there = match workspace {
            Some(id) => super::workspaces::usable_in(&org, id).map(drop),
            None => usable(&org).map(drop),
        };
        // The settings as the move would leave them must pass what every save asks, in the order the move does it.
        let saved = || {
            let mut after = settings.clone();
            after.put_project_org(dir, Some(org.as_str()).filter(|o| *o != DEFAULT));
            after.put_project_workspace(dir, workspace);
            // In the words of `save_settings`.
            crate::settings::check_all(&after, None)
                .map_err(|why| no(400, format!("not saved: {why}")))
        };
        let may = there
            .and_then(|()| self.may_move(&settings, dir, (&org, workspace)))
            .and_then(|()| saved());
        Ok(match may {
            Ok(()) => json!({"may": true}),
            Err(refusal) => {
                let change = refusal.api.map(|api| api["change"].clone());
                json!({"may": false, "why": refusal.text, "change": change})
            }
        })
    }

    /// Whether what the project in `dir` names for itself could be used in this organization and workspace, its coordinator's
    /// agent with it (`for_project::may_move`).
    pub(super) fn may_move(
        &self,
        settings: &crate::settings::Settings,
        dir: &str,
        to: (&str, Option<&str>),
    ) -> R<()> {
        let project = self.db(|c| project_folder::at(c, dir))?;
        let lead = for_project::lead_of(project.as_ref());
        for_project::may_move(orgs::root().as_deref(), settings, dir, to, &lead).map_err(|stands| {
            Refusal {
                api: stands.change.map(|change| json!({"change": change})),
                ..conflict(stands.text)
            }
        })
    }

    /// Put a project in an organization (`org = "ID"` in the project's table of the settings file), or back in
    /// the built-in one. Tasks made before keep the organization they were made in. With `workflow` the project names that
    /// one for its new tasks from then on (empty: none), in the same save: refused, it has not moved and keeps its own.
    pub fn set_project_org(
        self: &Arc<Self>,
        project_id: i64,
        org: &str,
        workflow: Option<&str>,
    ) -> R<Value> {
        self.put_in_org(project_id, (org, None), workflow)
    }

    /// The same, and in one of that organization's workspaces or none in the same save: what the project names for itself is
    /// held against where it ends up.
    pub(super) fn put_in_org(
        self: &Arc<Self>,
        project_id: i64,
        (org, workspace): (&str, Option<&str>),
        workflow: Option<&str>,
    ) -> R<Value> {
        let project = self.project(project_id)?;
        if project.is_chats() {
            return Err(no(400, "quick chats are not a project of an organization"));
        }
        let dir = project.folder().to_string();
        let org = if org.trim().is_empty() {
            DEFAULT
        } else {
            org.trim()
        };
        // The organization's files first, then the settings file, as every change that needs both takes them: the
        // organization is not removed between the look below and the save.
        let files = lock(&SAVING_ORG_FILES);
        usable(org).map_err(named_in_body)?;
        let one = lock(&settings_page::SAVING_SETTINGS);
        let before = crate::settings::Settings::load().map_err(unusable)?;
        if before.project_org(&dir) == org {
            drop((one, files));
            if workflow.is_some() {
                return Err(conflict(format!(
                    "the project is in the organization {org:?} already, and nothing was changed. Set its workflow by itself"
                )));
            }
            return self.project_settings_view(project_id);
        }
        let mut detail = json!({"project": dir, "org": org, "was": before.project_org(&dir)});
        let mut after = before.clone();
        if let Some(id) = workflow {
            let new = Some(id.trim()).filter(|id| !id.is_empty());
            after.put_project_workflow(&dir, new);
            detail["workflow"] = json!(new);
            detail["workflow_was"] = json!(before.project_workflow(&dir));
        }
        // What it names for itself goes with it, or no task of it could be made there.
        self.may_move(&after, &dir, (org, workspace))?;
        after.put_project_org(&dir, Some(org).filter(|o| *o != DEFAULT));
        if let Some(id) = workspace {
            let into = super::workspaces::usable_in(org, id)?;
            after.put_project_workspace(&dir, workspace);
            detail["workspace"] = json!(id);
            detail["name"] = json!(into.name);
        }
        // Written as the organization the project is in from now on, and with the one it left.
        self.save_settings(
            &before,
            &after,
            settings_page::SettingsChange {
                check_key: None,
                action: "project.org",
                subject: &format!("project/{project_id}"),
                detail,
            },
        )?;
        drop((one, files));
        // Read again here: that is where what it leaves behind is taken back ([`Engine::projects_moved`]).
        self.agents();
        self.emit(0, 0, "state", json!({"project": project_id}));
        let mut view = self.project_settings_view(project_id)?;
        view["said"] = json!(format!(
            "This project is in the organization {org:?} from its next task. Tasks made before keep the one they were made in. \
             What you always allowed in it is asked again, and folders are no longer shared between it and projects of \
             another organization."
        ));
        view["still_shown"] = json!(self.still_shown(&dir));
        // It left its workspace in the same save.
        let left = before.project_org(&dir);
        let from = before.project_workspaces().remove(&dir);
        let from = from.as_deref().map(|id| (left.as_str(), id));
        let to = workspace.map(|id| (org, id));
        view["budgets"] = json!(self.use_goes_along(from, to, true));
        Ok(view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A limit stays the same for everyone, or not, until a request says otherwise, also when its word changes.
    #[test]
    fn which_limits_are_the_same_for_everyone_changes_only_where_it_is_said() {
        const COMMANDS: &str = "rules.commands";
        const EDITS: &str = "rules.edits";
        let limits = [(EDITS, "ask"), (COMMANDS, "deny")].map(|(k, w)| (k.to_string(), w.into()));
        let was = [COMMANDS.to_string()];
        let after = |body: Value| only_of(&body, &was, &limits).map_err(|no| no.status);
        for (body, only) in [
            (Value::Null, vec![COMMANDS]),
            (json!({}), vec![COMMANDS]),
            (json!({EDITS: true}), vec![EDITS, COMMANDS]),
            (json!({EDITS: false, COMMANDS: true}), vec![COMMANDS]),
            (json!({COMMANDS: false}), vec![]),
        ] {
            let only = only.iter().map(|k| k.to_string()).collect();
            assert_eq!(after(body.clone()), Ok(only), "{body}");
        }
        for wrong in [
            json!([EDITS]),
            json!({EDITS: "yes"}),
            json!({"sandbox.off": true}),
            json!({"rules.network": true}),
            // It has no limit.
            json!({"rules.other_tools": true}),
        ] {
            assert_eq!(after(wrong.clone()), Err(400), "{wrong}");
        }
        // It goes with its limit.
        assert_eq!(only_of(&Value::Null, &was, &limits[..1]).ok(), Some(vec![]));
    }
}
