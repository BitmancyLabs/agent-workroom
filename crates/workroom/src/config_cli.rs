//! `workroom config`: the command line that reads and changes the settings file, its projects, accounts, schedules,
//! hooks, workflows and organizations.

use std::path::Path;
use std::process::ExitCode;

use crate::engine::for_project::{self, At, Put};
use crate::keys::Owner;
use crate::settings::{
    accounts_of, check_all, env_of_key, home_folder, kept_places, mcp_of, setting, Setting,
    Settings, Source, ACCOUNTS, ACCOUNT_KEYS, CONTEXT_TOKENS, HOOK_KEYS, NOT_IN_THE_FILE,
    PROJECT_INTAKE, PROJECT_KEYS, PROJECT_ORG, PROJECT_WORKFLOW, PROJECT_WORKSPACE, RUNS_ON,
    SETTINGS, WANTS_PASSWORD,
};

fn usage() -> ExitCode {
    eprintln!("usage: workroom config path | list | get KEY | set KEY VALUE | unset KEY");
    eprintln!("       workroom config project DIR list | get KEY | set KEY VALUE | unset KEY");
    eprintln!("       workroom config project DIR get org | set org ID | unset org");
    eprintln!("       workroom config orgs");
    eprintln!(
        "       workroom config project DIR get workspace | set workspace ID | unset workspace"
    );
    eprintln!("       workroom config project DIR get workflow | set workflow ID | unset workflow");
    eprintln!("       workroom config workflows");
    eprintln!("       workroom config project DIR get intake | set intake WORD | unset intake");
    eprintln!("       workroom config schedules");
    eprintln!("       workroom config hooks");
    eprintln!("settings:");
    for Setting { key, var, what, .. } in SETTINGS {
        eprintln!("  {key:<18} {what}\n  {:<18} (environment: {var})", "");
    }
    eprintln!(
        "a project's own settings, used in place of these for its agents: {}",
        PROJECT_KEYS.join(", ")
    );
    eprintln!("       workroom config account ID list | get KEY | set KEY VALUE | unset KEY");
    eprintln!("       workroom config account ID key | key remove | key status   [--home DIR]");
    eprintln!("       workroom config mcp ID key | key remove | key status   [--home DIR]");
    eprintln!(
        "accounts are tables of the file, [accounts.ID] with {}: change one that is there with \
         `workroom config account ID set KEY VALUE`; make a new one from the page or in a text editor",
        ACCOUNT_KEYS.join(", ")
    );
    eprintln!(
        "webhooks are tables of the file, [hooks.ID] with {}: make them from the page's API (POST /api/hooks), which also makes each one's key",
        HOOK_KEYS.join(", ")
    );
    eprintln!(
        "the key of an account or a tool is never in the file: `workroom config account ID key` and `workroom config mcp ID key` read it from standard input"
    );
    eprintln!(
        "organizations are folders of files beside the settings file (orgs/ID/org.md, orgs/ID/agents/): `workroom config orgs` reads and checks them"
    );
    ExitCode::from(crate::cmdline::CALLED_WRONGLY)
}

fn shown(v: &str) -> String {
    if v.is_empty() {
        "(empty)".into()
    } else {
        v.to_string()
    }
}

/// `workroom config`.
pub fn main(args: &[String]) -> ExitCode {
    let mut settings = match Settings::load_to_change() {
        Ok(s) => s,
        Err(why) => return crate::cmdline::failed("config", why),
    };
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let known = |key: &str| env_of_key(key).is_some();
    match words.as_slice() {
        ["path"] => {
            match &settings.path {
                Some(p) => {
                    println!("{}", p.display());
                    ExitCode::SUCCESS
                }
                None => {
                    eprintln!("workroom config: no place for the settings file: set HOME or WORKROOM_CONFIG");
                    ExitCode::FAILURE
                }
            }
        }
        ["list"] => {
            for Setting { key, var, .. } in SETTINGS {
                match settings.get(key) {
                    Some((v, Source::Environment)) => {
                        println!("{key} = {}   (from {var})", shown(&v))
                    }
                    Some((v, Source::File)) => println!("{key} = {}", shown(&v)),
                    None => println!("{key}   (not set: the default)"),
                }
            }
            ExitCode::SUCCESS
        }
        ["get", key] if known(key) => match settings.get(key) {
            Some((v, _)) => {
                println!("{v}");
                ExitCode::SUCCESS
            }
            None => ExitCode::from(1),
        },
        ["orgs"] => orgs_main(&settings),
        ["workflows"] => workflows_main(),
        ["schedules"] => schedules_main(&settings),
        ["hooks"] => hooks_main(&settings),
        ["project", dir, rest @ ..] => project_main(&mut settings, dir, rest),
        ["account", id, rest @ ..] => match account_field(&mut settings, id, rest) {
            Some(code) => code,
            None => match crate::keys_cli::main(&settings, Owner::Login(id), rest) {
                Some(code) => code,
                None => usage(),
            },
        },
        ["mcp", id, rest @ ..] => {
            crate::keys_cli::main(&settings, Owner::Tool(id), rest).unwrap_or_else(usage)
        }
        ["set", key, v] if known(key) => change(&mut settings, key, Some(v)),
        ["unset", key] if known(key) => change(&mut settings, key, None),
        [_, key, ..] if !known(key) => {
            eprintln!("workroom config: there is no setting {key}");
            usage()
        }
        _ => usage(),
    }
}

/// A project folder as the program keeps it: its real path, when it is there.
pub fn project_dir(dir: &str) -> Result<String, String> {
    let path = Path::new(dir);
    if !path.is_absolute() {
        return Err(format!(
            "a project is named by its absolute folder (got {dir})"
        ));
    }
    Ok(std::fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned())
}

/// `workroom config project DIR ...`.
fn project_main(settings: &mut Settings, dir: &str, words: &[&str]) -> ExitCode {
    let dir = match project_dir(dir) {
        Ok(d) => d,
        Err(why) => {
            eprintln!("workroom config: {why}");
            return ExitCode::from(crate::cmdline::CALLED_WRONGLY);
        }
    };
    let known = |key: &str| PROJECT_KEYS.contains(&key);
    match words {
        ["get", PROJECT_ORG] => {
            println!("{}", settings.project_org(&dir));
            ExitCode::SUCCESS
        }
        ["set", PROJECT_ORG, id] => change_project_org(settings, &dir, Some(id)),
        ["unset", PROJECT_ORG] => change_project_org(settings, &dir, None),
        ["get", PROJECT_WORKSPACE] => match settings.project_workspaces().get(&dir) {
            Some(id) => {
                println!("{id}");
                ExitCode::SUCCESS
            }
            None => ExitCode::from(1),
        },
        ["set", PROJECT_WORKSPACE, id] => change_project_workspace(settings, &dir, Some(id)),
        ["unset", PROJECT_WORKSPACE] => change_project_workspace(settings, &dir, None),
        ["get", PROJECT_WORKFLOW] => match settings.project_workflow(&dir) {
            Some(id) => {
                println!("{id}");
                ExitCode::SUCCESS
            }
            None => ExitCode::from(1),
        },
        ["set", PROJECT_WORKFLOW, id] => change_project_workflow(settings, &dir, Some(id)),
        ["unset", PROJECT_WORKFLOW] => change_project_workflow(settings, &dir, None),
        ["get", PROJECT_INTAKE] => match settings.project_intakes().get(&dir) {
            Some(word) => {
                println!("{word}");
                ExitCode::SUCCESS
            }
            None => ExitCode::from(1),
        },
        ["set", PROJECT_INTAKE, word] => change_project_intake(settings, &dir, Some(word)),
        ["unset", PROJECT_INTAKE] => change_project_intake(settings, &dir, None),
        ["list"] => {
            println!("{PROJECT_ORG} = {}", settings.project_org(&dir));
            if let Some(id) = settings.project_workspaces().get(&dir) {
                println!("{PROJECT_WORKSPACE} = {id}");
            }
            match settings.project_intakes().get(&dir) {
                Some(word) => println!("{PROJECT_INTAKE} = {word}"),
                None => println!("{PROJECT_INTAKE}   (not set: no schedule names this project)"),
            }
            match settings.project_workflow(&dir) {
                Some(id) => println!("{PROJECT_WORKFLOW} = {id}"),
                None => println!("{PROJECT_WORKFLOW}   (not set: its workspace's, or else its organization's default)"),
            }
            for key in PROJECT_KEYS {
                let everyone = for_everyone(settings, &dir, key);
                match settings.project_value(&dir, key) {
                    Some(v) if everyone.is_some() => println!(
                        "{key} = {}   ({}; unset takes this one out)",
                        shown(&v),
                        everyone.unwrap_or_default()
                    ),
                    Some(v) => println!("{key} = {}", shown(&v)),
                    None if everyone.is_some() => {
                        println!("{key}   (not set: {})", everyone.unwrap_or_default())
                    }
                    None => {
                        let every = settings.get(key).map(|(v, _)| shown(&v));
                        println!(
                            "{key}   (not set: as every project, {})",
                            every.unwrap_or_else(|| "the default".into())
                        )
                    }
                }
            }
            ExitCode::SUCCESS
        }
        ["get", key] if known(key) => match settings.project_value(&dir, key) {
            Some(v) => {
                println!("{v}");
                ExitCode::SUCCESS
            }
            None => ExitCode::from(1),
        },
        ["set", key, v] if known(key) => change_project(settings, &dir, key, Some(v)),
        ["unset", key] if known(key) => change_project(settings, &dir, key, None),
        [_, key, ..] if !known(key) => {
            eprintln!(
                "workroom config: {key} is not a setting a project can have ({})",
                PROJECT_KEYS.join(", ")
            );
            usage()
        }
        _ => usage(),
    }
}

/// What a running Workroom does with a saved change of what agents run with.
const LIVE_NOTE: &str = "A running Workroom uses it from the next turn of an agent, with no restart. If it lets agents \
                         do more than you accepted, \"Before you start\" will ask you again first.";

/// The project in `dir` as the database of the data folder the settings name has it; none where that one has no such project.
fn project_row(settings: &Settings, dir: &str) -> Result<Option<serde_json::Value>, String> {
    let file = home_folder(None, settings).map(|home| crate::paths::db_file(&home));
    let Some(file) = file.filter(|f| f.exists()) else {
        return Ok(None);
    };
    let conn = crate::db::open_to_read(&file).map_err(|t| crate::database::words(&t))?;
    crate::project_folder::at(&conn, dir)
}

/// Whether what the project in `dir` names for itself could be used in an organization, and in a workspace of it or none, as
/// a running Workroom asks it. Its coordinator's agent is read from the database of the data folder the settings name, where
/// there is one: of a Workroom started with another `--home` nothing is known here, and its coordinator goes on as it is.
fn may_move(settings: &Settings, dir: &str, to: (&str, Option<&str>)) -> Result<(), String> {
    let project = project_row(settings, dir)?;
    let lead = for_project::lead_of(project.as_ref());
    let moves = for_project::may_move(crate::orgs::root().as_deref(), settings, dir, to, &lead);
    moves.map_err(|stands| match stands.change {
        Some(change) if change["what"] == "workflow" => format!(
            "{} (workroom config project DIR set workflow ID, or unset workflow)",
            stands.text
        ),
        _ => stands.text,
    })
}

/// `workroom config project DIR set org ID`: the organization must be one whose files can be used, so a typing
/// mistake does not leave the project with no agents to offer.
fn change_project_org(settings: &mut Settings, dir: &str, new: Option<&str>) -> ExitCode {
    if let Some(id) = new {
        let found = crate::orgs::root()
            .ok_or_else(|| "no place for organizations: set HOME or WORKROOM_CONFIG".to_string())
            .and_then(|root| crate::orgs::load(&root, id));
        if let Err(why) = found {
            eprintln!("workroom config: not saved: {why}");
            return ExitCode::FAILURE;
        }
    }
    // What the project names for itself must be usable in the organization it goes to, or no task of it could be made. It
    // is in none of its workspaces at first. One that is in it already stays where it is.
    let to = new.unwrap_or(crate::orgs::DEFAULT);
    if settings.project_org(dir) != to {
        if let Err(why) = may_move(settings, dir, (to, None)) {
            eprintln!("workroom config: not saved: {why}");
            return ExitCode::FAILURE;
        }
    }
    // The built-in organization is the one a project is in without the key.
    settings.put_project_org(dir, new.filter(|id| *id != crate::orgs::DEFAULT));
    let saved = check_all(settings, None).and_then(|()| settings.save());
    match saved {
        Ok(path) => {
            println!(
                "the project {dir} is in the organization {}, in {}",
                settings.project_org(dir),
                path.display()
            );
            println!("A running Workroom uses it for the next task made on the project. Tasks made before keep the organization they were made in. What you always allowed in the project is asked again, and folders are no longer shared between it and projects of another organization.");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("workroom config: not saved: {why}");
            ExitCode::FAILURE
        }
    }
}

/// `workroom config project DIR set workspace ID`: one of the project's own organization that can be used, so a typing
/// mistake does not leave the project in none.
fn change_project_workspace(settings: &mut Settings, dir: &str, new: Option<&str>) -> ExitCode {
    let org = settings.project_org(dir);
    if let Some(id) = new {
        let found = crate::orgs::root()
            .ok_or_else(|| "no place for workspaces: set HOME or WORKROOM_CONFIG".to_string())
            .and_then(|root| {
                crate::orgs::load(&root, &org)?;
                crate::workspaces::load(&root, &org, id)
            });
        if let Err(why) = found {
            eprintln!("workroom config: not saved: {why}");
            return ExitCode::FAILURE;
        }
    }
    if let Err(why) = may_move(settings, dir, (&org, new)) {
        eprintln!("workroom config: not saved: {why}");
        return ExitCode::FAILURE;
    }
    settings.put_project_workspace(dir, new);
    match check_all(settings, None).and_then(|()| settings.save()) {
        Ok(path) => {
            match new {
                Some(id) => println!(
                    "the project {dir} is in the workspace {id} of the organization {org}, in {}",
                    path.display()
                ),
                None => println!(
                    "the project {dir} is in no workspace of the organization {org}, in {}",
                    path.display()
                ),
            }
            // What it does to the project's agents (`engine/holds.rs`).
            let agents = match new {
                Some(_) => "Limits and notes in the workspace's own file hold for the project's agents too.",
                None => "If it was in a workspace, that one's limits no longer hold for the project.",
            };
            println!("It changes where the page lists the project, and which agents and workflows are offered there. {agents}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("workroom config: not saved: {why}");
            ExitCode::FAILURE
        }
    }
}

/// Whether a workflow may be used for the project in `dir`: `engine/for_project.rs` answers it here too.
fn may_be_used(
    settings: &Settings,
    root: &Path,
    dir: &str,
    w: &crate::workflows::Workflow,
) -> Result<(), String> {
    let (org, workspaces) = (settings.project_org(dir), settings.project_workspaces());
    let at = At::project(dir, &org, workspaces.get(dir).map(String::as_str));
    for_project::may_be_used(Some(root), &Put::workflow(w), &at)
}

/// Whether a new task that names no agent can be made in the project in `dir`. Of a project that is not in the database read
/// here nothing is known, and nothing is said.
fn usual_agent_may_be_used(settings: &Settings, root: &Path, dir: &str) -> Result<(), String> {
    let project = project_row(settings, dir).unwrap_or_else(|why| {
        eprintln!("workroom config: which agent new tasks in {dir} get could not be read: {why}");
        None
    });
    let (org, workspaces) = (settings.project_org(dir), settings.project_workspaces());
    let at = (org.as_str(), workspaces.get(dir).map(String::as_str));
    match project.and_then(|p| for_project::usual_agent_refused(root, &p, at)) {
        Some(why) => Err(why),
        None => Ok(()),
    }
}

/// `workroom config project DIR set workflow ID`: the workflow must be one of the project's organization that
/// can be used for the project, so a typing mistake does not leave the project with no task that can be made.
fn change_project_workflow(settings: &mut Settings, dir: &str, new: Option<&str>) -> ExitCode {
    if let Some(id) = new {
        let org = settings.project_org(dir);
        let found = crate::orgs::root()
            .ok_or_else(|| "no place for workflows: set HOME or WORKROOM_CONFIG".to_string())
            .and_then(|root| {
                crate::orgs::load(&root, &org)?;
                match crate::workflows::load(&root, &org, id) {
                    None => Err(format!(
                        "the organization {org:?} has no workflow {id:?} ({} has no {id}.yaml)",
                        crate::workflows::folder_of(&root, &org).display()
                    )),
                    Some(l) => l
                        .usable()
                        .map_err(|why| format!("the workflow {id:?} cannot be used: {why}"))
                        .and_then(|w| may_be_used(settings, &root, dir, w)),
                }
            });
        if let Err(why) = found {
            eprintln!("workroom config: not saved: {why}");
            return ExitCode::FAILURE;
        }
    }
    settings.put_project_workflow(dir, new);
    let saved = check_all(settings, None).and_then(|()| settings.save());
    match saved {
        Ok(path) => {
            match settings.project_workflow(dir) {
                Some(id) => println!(
                    "new tasks of the project {dir} get the workflow {id}, in {}",
                    path.display()
                ),
                None => println!(
                    "new tasks of the project {dir} get the workflow its workspace names, or else their organization's default, in {}",
                    path.display()
                ),
            }
            println!("A running Workroom uses it for the next task made on the project. Tasks made before keep the workflow they were made with.");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("workroom config: not saved: {why}");
            ExitCode::FAILURE
        }
    }
}

/// `workroom config project DIR set intake WORD`: the word a workflow's schedule names this project by.
fn change_project_intake(settings: &mut Settings, dir: &str, new: Option<&str>) -> ExitCode {
    if let Some(word) = new.filter(|w| !crate::workflows::word_ok(w)) {
        eprintln!("workroom config: not saved: {word:?} is not a word: a lower-case letter, then lower-case letters, digits and dashes");
        return ExitCode::FAILURE;
    }
    settings.put_project_intake(dir, new);
    let saved = check_all(settings, None).and_then(|()| settings.save());
    match saved {
        Ok(path) => {
            match new {
                Some(word) => println!(
                    "a schedule of this project's organization that says `project: {word}` makes its items in {dir}, in {}",
                    path.display()
                ),
                None => println!("no schedule names the project {dir}, in {}", path.display()),
            }
            println!("Schedules fire only while intake.schedules is on. A running Workroom uses this at once.");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("workroom config: not saved: {why}");
            ExitCode::FAILURE
        }
    }
}

/// `workroom config schedules`: every schedule of every workflow as the files are now, with when it fires next
/// and the project it makes its items in on this machine. Ends with 1 when one would make nothing.
fn schedules_main(settings: &Settings) -> ExitCode {
    let Some(root) = crate::orgs::root() else {
        eprintln!("workroom config: no place for workflows: set HOME or WORKROOM_CONFIG");
        return ExitCode::FAILURE;
    };
    let on = settings.schedules_on();
    println!(
        "intake.schedules is {}",
        if on {
            "on: schedules fire while Workroom runs"
        } else {
            "off: no schedule fires (workroom config set intake.schedules on)"
        }
    );
    let now = ledger::record::now_ts() as i64;
    let intakes = settings.project_intakes();
    let mut wrong = 0;
    for org in crate::orgs::list(&root) {
        if org.org.is_err() {
            continue;
        }
        for l in crate::workflows::list(&root, &org.id) {
            let Ok(w) = l.usable() else {
                continue;
            };
            for s in &w.schedules {
                let dirs: Vec<&String> = intakes
                    .iter()
                    .filter(|(dir, word)| {
                        **word == s.project && settings.project_org(dir) == org.id
                    })
                    .map(|(dir, _)| dir)
                    .collect();
                let next = crate::cron::zone(&s.tz).and_then(|tz| {
                    crate::cron::Cron::parse(&s.cron)?
                        .next_after(now, &tz)
                        .map(crate::cron::utc_text)
                        .ok_or_else(|| "its cron line names no time".to_string())
                });
                let place = match dirs.as_slice() {
                    [dir] => may_be_used(settings, &root, dir, w)
                        .and_then(|()| match s.agent.is_empty() {
                            true => usual_agent_may_be_used(settings, &root, dir),
                            false => Ok(()),
                        })
                        .map(|()| dir.to_string()),
                    [] => Err(format!(
                        "no project of {} carries the word {:?} (workroom config project DIR set intake {})",
                        org.id, s.project, s.project
                    )),
                    more => Err(format!(
                        "{} projects carry the word {:?}: only one may",
                        more.len(),
                        s.project
                    )),
                };
                let tz = if s.tz.is_empty() { "UTC" } else { &s.tz };
                match (next, place) {
                    (Ok(next), Ok(dir)) => println!(
                        "{}/{}/{}   {} ({tz})   next {next}   in {dir}   overlap: {}",
                        org.id, l.id, s.id, s.cron, s.overlap
                    ),
                    (next, place) => {
                        wrong += 1;
                        println!(
                            "{}/{}/{}   {} ({tz})   MAKES NOTHING: {}",
                            org.id,
                            l.id,
                            s.id,
                            s.cron,
                            next.err().or(place.err()).unwrap_or_default()
                        );
                    }
                }
            }
        }
    }
    if wrong == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// `workroom config hooks`: every webhook of the settings file, and whether it has a key. Never the key.
fn hooks_main(settings: &Settings) -> ExitCode {
    let home = home_folder(None, settings);
    println!(
        "intake.hooks_start is {}",
        if settings.hooks_run() {
            "run: an item a hook makes runs its first step by itself"
        } else {
            "wait: an item a hook makes waits for you"
        }
    );
    let mut wrong = 0;
    for (id, hook) in settings.hooks() {
        let has_key = home
            .as_deref()
            .is_some_and(|home| crate::hooks::read_key(home, &id).is_some());
        if !has_key {
            wrong += 1;
        }
        println!(
            "{id}   POST /hooks/{id}   in {}{}{}   {}",
            hook.project,
            if hook.workflow.is_empty() {
                String::new()
            } else {
                format!("   workflow {}", hook.workflow)
            },
            if hook.title.is_empty() {
                String::new()
            } else {
                format!("   title {}", hook.title)
            },
            if has_key {
                "key: kept"
            } else {
                "TAKES NOTHING: no key yet (POST /api/hooks/ID/secret makes one)"
            }
        );
    }
    if wrong == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// `workroom config workflows`: every workflow of every organization as its files are now, with what is wrong
/// with any file. Ends with 1 when a file cannot be used, so a person who edits the files by hand can check them.
fn workflows_main() -> ExitCode {
    let Some(root) = crate::orgs::root() else {
        eprintln!("workroom config: no place for workflows: set HOME or WORKROOM_CONFIG");
        return ExitCode::FAILURE;
    };
    let mut wrong = 0;
    for org in crate::orgs::list(&root) {
        // `orgs/default` is not the built-in organization, and has no workflows of its own.
        if org.id == crate::orgs::DEFAULT && org.folder != root {
            continue;
        }
        let default = crate::workflows::default_of(&root, &org.id);
        println!(
            "{}   {}",
            org.id,
            crate::workflows::folder_of(&root, &org.id).display()
        );
        for l in crate::workflows::list(&root, &org.id) {
            let marks = format!(
                "{}{}",
                if l.builtin() { "   (built in)" } else { "" },
                if l.id == default && (l.builtin() || l.read.is_ok()) {
                    "   (new tasks get this one)"
                } else {
                    ""
                }
            );
            match &l.read {
                Ok(p) => {
                    println!(
                        "  workflow {}   {} ({} steps){}{marks}",
                        l.id,
                        p.workflow.name,
                        p.workflow.steps.len(),
                        offered_in(&p.workflow.workspace)
                    );
                    for w in &p.warnings {
                        println!("    note: {}", w.line_text());
                    }
                }
                Err(said) => {
                    wrong += 1;
                    println!("  workflow {}   NOT USED{marks}", l.id);
                    for s in said {
                        println!("    {}", s.line_text());
                    }
                }
            }
        }
    }
    if wrong == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// `workroom config orgs`: every organization as its files are now, with its named agents and what is wrong with
/// any file. Ends with 1 when a file cannot be used, so a person who edits the files by hand can check them.
fn orgs_main(settings: &Settings) -> ExitCode {
    let Some(root) = crate::orgs::root() else {
        eprintln!("workroom config: no place for organizations: set HOME or WORKROOM_CONFIG");
        return ExitCode::FAILURE;
    };
    let user_home = crate::paths::user_home();
    let accounts = home_folder(None, settings)
        .ok_or_else(|| "no data folder: set home".to_string())
        .and_then(|data| {
            let accounts = accounts_of(settings, user_home.as_deref(), &data, &[])?;
            let kept = kept_places(&accounts, &|name| settings.var(name));
            let tools = mcp_of(settings, user_home.as_deref(), &data, &kept)?;
            Ok((accounts, tools))
        });
    let (accounts, tools) = match accounts {
        Ok(a) => a,
        Err(why) => {
            eprintln!("workroom config: {why}");
            return ExitCode::FAILURE;
        }
    };
    let mut wrong = 0;
    for l in crate::orgs::list(&root) {
        match &l.org {
            Ok(org) => {
                println!("{}   {}   {}", l.id, org.name, l.folder.display());
                for (key, word) in &org.limits {
                    let how = match org.only.contains(key) {
                        true => "the same for everyone in it",
                        false => "no project of it goes further",
                    };
                    println!("  limit {key} = {word}   ({how})");
                }
            }
            Err(why) => {
                wrong += 1;
                println!("{}   NOT USED: {why}   {}", l.id, l.folder.display());
            }
        }
        // `orgs/default` is not the built-in organization, and has no workspaces of its own.
        if l.id != crate::orgs::DEFAULT || l.folder == root {
            wrong += workspaces_of(settings, &root, &l.id);
        }
        for a in &l.agents {
            let read = a
                .agent
                .clone()
                .and_then(|x| x.check_account(&accounts).map(|()| x))
                .and_then(|x| x.check_tools(&tools).map(|()| x))
                .and_then(|x| {
                    let named = (!x.workspace.is_empty()).then_some(&x.workspace);
                    let wrong =
                        named.and_then(|w| crate::workspaces::cannot_be_for(Some(&root), &l.id, w));
                    wrong.map_or(Ok(x), Err)
                });
            match &read {
                Ok(x) => println!("  agent {}   {} ({})", a.id, x.name, x.runs_as()),
                Err(why) => {
                    wrong += 1;
                    println!("  agent {}   NOT USED: {why}", a.id);
                }
            }
            if let Some(its) = read.ok().filter(|x| !x.workspace.is_empty()) {
                println!("    offered only in the workspace {}", its.workspace);
            }
        }
    }
    if wrong == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// The end of the line of a workflow that is for a workspace.
fn offered_in(workspace: &str) -> String {
    match workspace {
        "" => String::new(),
        id => format!("   offered only in the workspace {id}"),
    }
}

/// The lines of an organization's workspaces, and of the projects that name one it does not have; how many are wrong.
fn workspaces_of(settings: &Settings, root: &Path, org: &str) -> usize {
    let all = crate::workspaces::list(root, org);
    let mut wrong = 0;
    for w in &all {
        match &w.workspace {
            Ok(it) => {
                println!("  workspace {}   {}", it.id, it.name);
                for why in for_project::wrong_words(root, org, it) {
                    wrong += 1;
                    println!("    {why}");
                }
            }
            Err(why) => {
                wrong += 1;
                println!("  workspace {}   NOT USED: {why}", w.id);
            }
        }
    }
    for (dir, word) in settings.project_workspaces() {
        if settings.project_org(&dir) == org {
            if let Some(why) = crate::workspaces::missing(&all, &word) {
                wrong += 1;
                println!("  project {dir}   {why}");
            }
        }
    }
    wrong
}

/// Why the project in `dir` may not set `key`, where its organization sets it for everyone.
fn for_everyone(settings: &Settings, dir: &str, key: &str) -> Option<String> {
    let root = crate::orgs::root();
    crate::orgs::project_may_not_set(root.as_deref(), &settings.project_org(dir), key)
}

fn change_project(settings: &mut Settings, dir: &str, key: &str, new: Option<&str>) -> ExitCode {
    // One it has already is only taken out.
    if new.is_some() && settings.project_value(dir, key).as_deref() != new {
        if let Some(why) = for_everyone(settings, dir, key) {
            eprintln!("workroom config: not saved: {why}");
            return ExitCode::FAILURE;
        }
    }
    settings.put_project(dir, key, new);
    if let Err(why) = check_all(settings, None) {
        eprintln!("workroom config: not saved: {why}");
        return ExitCode::FAILURE;
    }
    match settings.save() {
        Ok(path) => {
            match new {
                Some(v) => println!(
                    "{key} = {} for the project {dir}, in {}",
                    shown(v),
                    path.display()
                ),
                None => println!("{key} of the project {dir} removed from {}", path.display()),
            }
            println!("{LIVE_NOTE}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("workroom config: {why}");
            ExitCode::FAILURE
        }
    }
}

fn change(settings: &mut Settings, key: &str, new: Option<&str>) -> ExitCode {
    settings.put(key, new);
    // Checked as `start` would check it, before anything is written: a typo is caught now, not at the next start.
    if let Err(why) = check_all(settings, Some(key)) {
        eprintln!("workroom config: not saved: {why}");
        return ExitCode::FAILURE;
    }
    let data = home_folder(None, settings).unwrap_or_default();
    if let Err(why) =
        crate::engine::searcher::check_search_setting(settings, key, &data, &|_, _| false)
    {
        eprintln!("workroom config: not saved: {why}");
        return ExitCode::FAILURE;
    }
    match settings.save() {
        Ok(path) => {
            match new {
                Some(v) => println!("{key} = {} in {}", shown(v), path.display()),
                None => println!("{key} removed from {}", path.display()),
            }
            if let Some(var) = env_of_key(key)
                .filter(|_| matches!(settings.get(key), Some((_, Source::Environment))))
            {
                println!("note: {var} is set in this environment, and it wins over the file");
            }
            if setting(key).is_some_and(|s| s.at_start) {
                println!("A running Workroom uses it from its next start.");
            } else {
                println!("{LIVE_NOTE}");
            }
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("workroom config: {why}");
            ExitCode::FAILURE
        }
    }
}

/// Why a key is refused in an account's table: it is not one of an account's, or it is a key, which is never
/// written in the file. None: it is one of the account's keys.
fn account_key_refused(id: &str, key: &str) -> Option<String> {
    if NOT_IN_THE_FILE.contains(&key.to_ascii_lowercase().as_str()) {
        return Some(format!(
            "{key} in [{ACCOUNTS}.{id}]: a key or a password is never written in the settings file. Give it to \
             `workroom config account {id} key`, which keeps it outside every sandbox"
        ));
    }
    if !ACCOUNT_KEYS.contains(&key) {
        return Some(format!(
            "{key} in [{ACCOUNTS}.{id}] is not something an account has ({})",
            ACCOUNT_KEYS.join(", ")
        ));
    }
    None
}

/// `workroom config account ID list | get KEY | set KEY VALUE | unset KEY`: the keys of an account's table in the
/// file, read and changed one at a time. The account must be in the file already (the page and the API make new
/// ones), and a change is saved only when the whole file passes the checks it is read with, as [`change`] does for
/// a setting: a value they refuse leaves the file as it was. None: the words are not one of these, and a `key`
/// command is [`crate::keys_cli`]'s. These touch the settings file only, so they take no `--home`.
fn account_field(settings: &mut Settings, id: &str, words: &[&str]) -> Option<ExitCode> {
    let text = || {
        let found = settings.account_text(id);
        if found.is_none() {
            eprintln!("workroom config: there is no account {id} in the settings file");
        }
        found
    };
    match words {
        ["list"] => {
            let Some(text) = text() else {
                return Some(ExitCode::FAILURE);
            };
            let set: Vec<_> = text
                .pairs()
                .into_iter()
                .filter(|(_, v)| !v.is_empty())
                .collect();
            if set.is_empty() {
                println!("the account {id} has nothing set");
            }
            for (key, v) in set {
                println!("{key} = {v}");
            }
            Some(ExitCode::SUCCESS)
        }
        ["get", key] => {
            if let Some(why) = account_key_refused(id, key) {
                eprintln!("workroom config: {why}");
                return Some(ExitCode::FAILURE);
            }
            let Some(text) = text() else {
                return Some(ExitCode::FAILURE);
            };
            // Not set: nothing said, and it ends with 1, as `workroom config get` does.
            let found = text
                .pairs()
                .into_iter()
                .find(|(k, v)| k == key && !v.is_empty())
                .map(|(_, v)| v.to_string());
            match found {
                Some(v) => {
                    println!("{v}");
                    Some(ExitCode::SUCCESS)
                }
                None => Some(ExitCode::from(1)),
            }
        }
        ["set", key, v] => Some(change_account(settings, id, key, Some(v))),
        ["unset", key] => Some(change_account(settings, id, key, None)),
        _ => None,
    }
}

/// `workroom config account ID set KEY VALUE` and `unset KEY`: one key of an account's table changed, the rest of
/// the account kept as it is, and the file written only when the checks pass. An empty value takes the key out, as
/// [`Settings::put_account`] reads it.
fn change_account(settings: &mut Settings, id: &str, key: &str, value: Option<&str>) -> ExitCode {
    if let Some(why) = account_key_refused(id, key) {
        eprintln!("workroom config: {why}");
        return ExitCode::FAILURE;
    }
    let Some(mut text) = settings.account_text(id) else {
        eprintln!("workroom config: there is no account {id} in the settings file");
        return ExitCode::FAILURE;
    };
    let had_password = !text.wants_password.is_empty();
    let v = value.unwrap_or("").to_string();
    match key {
        "kind" => text.kind = v,
        "label" => text.label = v,
        "login_dir" => text.login_dir = v,
        "program" => text.program = v,
        "base_url" => {
            let keyed = !text.key_header.is_empty() || !text.api.is_empty();
            text.base_url = match agent::server::address_in_full(&v, keyed, &text.base_url) {
                Ok(address) => {
                    if address != text.base_url {
                        text.key_elsewhere();
                    }
                    address
                }
                Err(why) => {
                    eprintln!("workroom config: not saved: {why}");
                    return ExitCode::FAILURE;
                }
            };
        }
        "model" => text.model = v,
        "api" => text.api = v,
        "key_header" => text.key_header = v,
        WANTS_PASSWORD if v == "false" => text.wants_password = String::new(),
        WANTS_PASSWORD => text.wants_password = v,
        CONTEXT_TOKENS => text.context_tokens = v,
        RUNS_ON => text.runs_on = v,
        _ => {
            eprintln!("workroom config: {key} cannot be changed here");
            return ExitCode::FAILURE;
        }
    }
    settings.put_account(id, Some(&text));
    let no_password_now = had_password && text.wants_password.is_empty();
    // Checked as `start` would check the file, before anything is written: a value the checks refuse leaves the
    // file as it was.
    if let Err(why) = check_all(settings, None) {
        eprintln!("workroom config: not saved: {why}");
        return ExitCode::FAILURE;
    }
    match settings.save() {
        Ok(path) => {
            match value {
                Some(v) => println!(
                    "[{ACCOUNTS}.{id}] {key} = {} in {}",
                    shown(v),
                    path.display()
                ),
                None => println!("[{ACCOUNTS}.{id}] {key} removed from {}", path.display()),
            }
            println!("{LIVE_NOTE}");
            let plain =
                agent::server::parse_base_url(&text.base_url).is_ok_and(|(how, host, _)| {
                    how == agent::server::Scheme::Http && !agent::server::this_computer(&host)
                });
            if key == WANTS_PASSWORD && value == Some(settings::UNENCRYPTED) && plain {
                println!(
                    "Its key now goes to {} with nothing encrypted: others on the same network could read the key, and what \
                     your agents send and get. Allow it only on a network you trust. To take it back: `workroom config \
                     account {id} set {WANTS_PASSWORD} false`, which removes the key",
                    text.base_url
                );
            }
            // A password goes with the wish for one, as on the page.
            if no_password_now {
                match crate::keys_cli::remove_left_over(settings, None, id) {
                    Ok(Some(said)) => println!("{said}"),
                    Ok(None) => {}
                    Err(why) => {
                        eprintln!(
                            "workroom config: its password could not be removed: {why}. Remove it with \
                             `workroom config account {id} key remove`"
                        );
                        return ExitCode::FAILURE;
                    }
                }
            }
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("workroom config: {why}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests;
