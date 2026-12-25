//! Running an account's program from the page: its sign-in, its update, or its install. What may run is decided here;
//! the terminal it runs in is `program_runs.rs`, and the accounts themselves are in `accounts.rs`.

use super::agents_page::from_home;
use super::*;
use crate::keys_cli;
use crate::paths::user_home;

impl Engine {
    /// Starts an account's program signing in, updating, or (for a kind's own login whose program is not on this
    /// machine) installing, in a terminal of Workroom's own (`program_runs.rs`), and gives the run. A run of the same
    /// account and work that is running already is given instead of a second. Only the kind's fixed words run.
    pub fn start_program_run(self: &Arc<Self>, id: &str, body: &Value) -> R<Value> {
        use super::program_runs::{self as runs, What};
        let what = body["what"]
            .as_str()
            .and_then(What::parse)
            .ok_or_else(|| no(400, "say what to run: what is sign_in, update or install"))?;
        let now = self.agents();
        let home = now.every.user_home.clone().or_else(user_home);
        let row = self
            .account_rows(&now, home.as_deref())
            .into_iter()
            .find(|r| r.id == id)
            .ok_or_else(|| no(404, format!("there is no account {id}")))?;
        if let Some(run) = runs::running(&row.id, what) {
            return Ok(run.view());
        }
        let kind = row.kind;
        let refuse = |why: String| no(409, why);
        let (program, args, command): (PathBuf, Vec<String>, String) = match what {
            What::SignIn | What::Update => {
                if row.server.is_some() {
                    return Err(refuse(format!(
                        "{} runs on a model server of yours: it has no sign-in and no program of its own to update",
                        row.label
                    )));
                }
                let words = match what {
                    What::SignIn => kind.sign_in_args(),
                    _ => kind.update_args(),
                }
                .ok_or_else(|| {
                    refuse(format!(
                        "{} has no command for this that Workroom knows",
                        kind.name()
                    ))
                })?;
                let program = row.program.clone().ok_or_else(|| {
                    refuse(format!("{} is not installed on this machine", kind.name()))
                })?;
                let shown = row
                    .env
                    .iter()
                    .map(|(k, v)| format!("{k}={} ", from_home(Path::new(v), home.as_deref())))
                    .chain(std::iter::once(
                        kind.program().unwrap_or("program").to_string(),
                    ))
                    .chain(words.iter().map(|w| format!(" {w}")))
                    .collect::<String>();
                (
                    program,
                    words.iter().map(|w| w.to_string()).collect(),
                    shown,
                )
            }
            What::Install => {
                if !row.default {
                    return Err(refuse(format!(
                        "an account runs the program of its kind: install {} from its own login's row",
                        kind.name()
                    )));
                }
                if row.program.is_some() {
                    return Err(refuse(format!(
                        "{} is installed already: update it instead",
                        kind.name()
                    )));
                }
                let line = kind.install_line().ok_or_else(|| {
                    refuse(format!(
                        "{} has no one-line installer: install it from {}",
                        kind.name(),
                        kind.docs_url().unwrap_or("its maker's page")
                    ))
                })?;
                (
                    PathBuf::from("/bin/sh"),
                    vec!["-c".into(), line.into()],
                    line.into(),
                )
            }
        };
        self.rec(
            "person",
            "account.program_run",
            keys_cli::SUBJECT,
            json!({"account": row.id, "what": what.word(), "command": command}),
        )
        .map_err(|e| no(500, e))?;
        let me = Arc::clone(self);
        let run = runs::start(runs::Start {
            program,
            args,
            env: row
                .env
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect(),
            command,
            account: row.id.clone(),
            kind: kind.word().into(),
            what,
            on_end: Box::new(move |run, code| {
                // What the program says of itself may have changed: every kept answer is asked again.
                said::forget();
                plan_usage::forget();
                // A new sign-in may be another plan: what the one before had used holds nothing any more.
                if run.what == What::SignIn && code == Some(0) {
                    me.plan_void(&run.account);
                }
                let detail =
                    json!({"account": run.account, "what": run.what.word(), "exit_code": code});
                me.happened(
                    "workroom",
                    "account.program_run_end",
                    keys_cli::SUBJECT,
                    detail,
                );
            }),
        })
        .map_err(|e| no(500, e))?;
        Ok(run.view())
    }

    /// The program runs kept (`program_runs.rs`), newest first.
    pub fn program_runs_view(&self) -> R<Value> {
        let runs: Vec<Value> = super::program_runs::all()
            .iter()
            .map(|r| r.view())
            .collect();
        Ok(json!({"runs": runs}))
    }

    pub fn program_run_view(&self, id: u64) -> R<Value> {
        super::program_runs::get(id)
            .map(|r| r.view())
            .ok_or_else(|| {
                no(
                    404,
                    "that run is not kept: it ended over an hour ago, or Workroom started since",
                )
            })
    }

    /// Types a line into a run's terminal: the answer to the program's question, or a code to paste.
    pub fn program_run_input(&self, id: u64, body: &Value) -> R<Value> {
        let run = super::program_runs::get(id).ok_or_else(|| no(404, "that run is not kept"))?;
        let text = body["text"].as_str().unwrap_or("");
        run.type_line(text).map_err(|e| no(409, e))?;
        Ok(run.view())
    }

    pub fn program_run_stop(&self, id: u64) -> R<Value> {
        let run = super::program_runs::get(id).ok_or_else(|| no(404, "that run is not kept"))?;
        run.stop("stopped on the page");
        Ok(run.view())
    }
}
