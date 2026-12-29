//! How much of its plan a login of Claude Code, Copilot CLI or Antigravity CLI has used, asked of the program itself,
//! for `usage` in `GET /api/accounts`.
//!
//! - `claude.rs`, `copilot.rs`, `antigravity.rs`: how each is asked and its answer read. No prompt is sent and no
//!   model is called.
//! - `kept.rs`: how often it is asked, and the last good numbers when it cannot be.
//! - `from_turn.rs`: what a running turn's messages say of it, beside those and never in their place.
//!
//! The program runs as it does in the person's own terminal: outside any sandbox, in the system's temporary folder,
//! with the account's own folder. It reads its own sign-in and asks its maker's server; like any other session of the
//! person it may renew the sign-in, which a running turn is shown (`agent.sign_in_renewed`). Workroom reads no sign-in
//! for it. Only quota numbers, reset times and short names are kept. The shapes are from the programs' own
//! descriptions of them and from signed-out answers; anything else is "unknown".
//!
//! Each file says for its limits whose turns draw on them ([`only_for`]). One thing acts on the answer: the part of a
//! plan the person keeps for themselves (`kept_for_me.rs`). No task is moved to another account because one is used up.

mod antigravity;
mod claude;
mod copilot;
pub(super) mod from_turn;
mod kept;

use super::*;
use kept::{Look, Plan, Told, SHELF};

/// Whether `kind` can say how much of its plan is used.
fn has_plan(kind: AgentKind) -> bool {
    matches!(
        kind,
        AgentKind::Claude | AgentKind::Copilot | AgentKind::Antigravity
    )
}

/// Key shared by [`usage`] and a turn's end, which has no program path or sign-in file stamp.
fn who(kind: AgentKind, env: &[(&str, String)]) -> String {
    format!("{} {:?}", kind.word(), env)
}

/// How long a program is given to start, ask its maker's server and answer.
const ASK_TIME: Duration = Duration::from_secs(15);
/// The name a question is asked under, where its program answers by name.
const ASKED: &str = "workroom-plan-usage";

/// A login to ask about.
pub(super) struct Login<'a> {
    pub kind: AgentKind,
    pub program: &'a Path,
    /// What its program said of its version.
    pub version: Option<&'a str>,
    /// The variable that names the account's own folder; empty for the kind's own login.
    pub env: &'a [(&'static str, String)],
    pub login_file: Option<&'a Path>,
}

/// The login's `usage`: how much of its plan is used, and for Claude Code also what it said of its sign-in
/// (`status`). A program known to be signed out is not asked.
pub(super) fn usage(login: &Login, status: &Value, afresh: Afresh) -> Value {
    let signed_in = status["signed_in"].as_bool();
    let (source, ask): (&str, Box<dyn FnOnce() -> Plan + Send>) = {
        let (program, env) = (login.program.to_path_buf(), login.env.to_vec());
        match login.kind {
            AgentKind::Claude if signed_in == Some(true) => {
                ("get_usage", Box::new(move || claude::ask(&program, &env)))
            }
            AgentKind::Copilot if signed_in == Some(true) => (
                "account.getQuota",
                Box::new(move || copilot::ask(&program, &env)),
            ),
            AgentKind::Antigravity if signed_in != Some(false) => {
                let version = login.version.map(String::from);
                (
                    "agy usage --json",
                    Box::new(move || antigravity::ask(&program, version.as_deref())),
                )
            }
            AgentKind::Claude => return claude::sign_in(status),
            AgentKind::Copilot | AgentKind::Antigravity => {
                let why = status["why"]
                    .as_str()
                    .unwrap_or("it is not signed in, so its plan is not asked about");
                return json!({"known": false, "why": why});
            }
            kind => {
                return json!({
                    "known": false,
                    "why": format!("{} has no command that says its usage", kind.name()),
                })
            }
        }
    };
    // A new version or a new sign-in is a new key: neither is shown the numbers of the one before.
    let key = format!(
        "{} {} {} {:?} {:?} {}",
        login.kind.word(),
        login.program.display(),
        said::stamp(Some(login.program)),
        login.version,
        login.env,
        said::stamp(login.login_file)
    );
    let now = crate::clock::clock();
    let look = match afresh {
        Afresh::Nothing => Look::List,
        Afresh::Due if SHELF.due(&key, now) => Look::Fresh,
        Afresh::Due => Look::DueOnly,
        Afresh::Programs | Afresh::Everything => Look::Fresh,
    };
    let told = SHELF.told(&key, &who(login.kind, login.env), now, look, ask);
    let sign_in = (login.kind == AgentKind::Claude).then(|| claude::sign_in(status));
    in_json(source, told, sign_in)
}

impl Engine {
    /// A turn of `ctx`'s account ended: mark its plan out of date for the next read of the list, and tell any open
    /// Accounts page. No program is started here.
    pub(in crate::engine) fn plan_turn_ended(&self, ctx: &TurnCtx) {
        if ctx.own_server || !has_plan(ctx.kind) {
            return;
        }
        let agents = self.agents();
        let home = agents
            .every
            .user_home
            .clone()
            .or_else(crate::paths::user_home);
        let Some(row) = self
            .account_rows(&agents, home.as_deref())
            .into_iter()
            .find(|r| r.id == ctx.account && r.kind == ctx.kind && r.server.is_none())
        else {
            return;
        };
        SHELF.turn_ended(&who(row.kind, &row.env), crate::clock::clock());
        // Its own event kind (never `plan_numbers`, whose listener replaces `from_turn`), with `agent` so an
        // organization's page learns nothing of an account it may not use (`api/apart.rs`).
        self.emit_passing(0, "plan_turn_ended", json!({"agent": ctx.account}));
    }
}

/// Lets every kept answer go: a program was signed in, updated or installed from the page.
pub(super) fn forget() {
    SHELF.forget();
}

/// What is told of a plan as an account's `usage`. Beside what is known of the sign-in, `plan_why` says why there are
/// no quotas, or none newer than `as_of`; alone, a plan that is not known makes the usage not known, with `why`.
fn in_json(source: &str, told: Told, sign_in: Option<Value>) -> Value {
    let alone = sign_in.is_none();
    let mut usage = sign_in.unwrap_or_else(|| json!({"known": true, "source": source}));
    if told.quotas.is_empty() {
        if alone {
            usage = json!({"known": false, "why": told.why});
        } else {
            usage["plan_why"] = json!(told.why);
        }
    } else {
        usage["quotas"] = json!(told.quotas);
        usage["given"] = json!(told.given);
        if let Some(at) = told.as_of {
            usage["as_of"] = json!(at);
        }
        if let Some(why) = told.why {
            usage["plan_why"] = json!(why);
        }
    }
    if told.asking {
        usage["asking"] = json!(true);
    }
    if told.none {
        usage["no_limits"] = json!(true);
    }
    usage
}

/// Ask a program that answers on its standard output what it is sent on its standard input.
fn in_words(
    program: &Path,
    args: &[&str],
    env: &[(&str, String)],
    say: &str,
    read: impl Fn(&[u8]) -> Option<Plan>,
) -> Plan {
    let dir = std::env::temp_dir();
    crate::ask::ask_in_words(program, args, ASK_TIME, env, &dir, say, read).unwrap_or_else(|why| {
        Plan::Failed(format!(
            "it could not be asked how much of its plan is used: {why}"
        ))
    })
}

/// The quotas, or a failure saying `why` when there are none.
fn quotas_or(quotas: Vec<Value>, why: &str) -> Plan {
    if quotas.is_empty() {
        Plan::Failed(why.into())
    } else {
        Plan::Quotas(quotas)
    }
}

/// A field's name with its case and its `_` and `-` taken out, so `resetTime`, `reset_time` and `RESET-TIME` are one.
fn plain(key: &str) -> String {
    key.chars()
        .filter(|c| *c != '_' && *c != '-')
        .flat_map(char::to_lowercase)
        .collect()
}

/// The field of an object whose [`plain`] name is `name`; null when there is none.
fn field<'a>(v: &'a Value, name: &str) -> &'a Value {
    v.as_object()
        .and_then(|map| map.iter().find(|(key, _)| plain(key) == name))
        .map_or(&Value::Null, |(_, v)| v)
}

/// A number a plan may have: 0 or more.
fn amount(v: &Value) -> Option<f64> {
    v.as_f64().filter(|n| n.is_finite() && *n >= 0.0)
}

/// How much of a quota is used.
enum Used {
    Percent(f64),
    Unlimited,
}

/// A quota under its name, with how much of it is used (to a tenth of a percent) and, where it is a date and time,
/// when it starts again.
fn quota(name: &str, used: Used, resets: &Value) -> Value {
    let mut row = match used {
        Used::Percent(p) => json!({"used_percent": (p * 10.0).round() / 10.0}),
        Used::Unlimited => json!({"unlimited": true}),
    };
    row["name"] = json!(name);
    let when = resets
        .as_str()
        .filter(|t| t.len() <= 40 && t.parse::<jiff::Timestamp>().is_ok());
    if let Some(when) = when {
        row["resets"] = json!(when);
    }
    row
}

/// A quota that not every turn of an agent draws on, which says so in `for`: only the turns on this model (as its maker
/// calls it, or a group of models), or none, where it is for something else or nobody said for what.
fn only_for(mut quota: Value, model: Option<&str>) -> Value {
    quota["for"] = model.map_or(json!("none"), |m| json!({ "model": m }));
    quota
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_login_is_asked_with_its_own_folder_and_only_when_signed_in() {
        let dir = testdir::TestDir::new("workroom-plan-usage", "ask");
        let program = dir.join("prog");
        let framed = format!(
            r#"{{"jsonrpc":"2.0","id":"{ASKED}","result":{{"quotaSnapshots":{{"chat":{{"remainingPercentage":90}}}}}}}}"#
        );
        // Each answers only a question that came to it, in its account's folder, and ends when its input does.
        crate::test_script::script(
            &program,
            &format!(
                r#"[ "$LOGIN" = /srv/work ] || exit 1
case "$*" in
  *stream-json*) read q; case "$q" in *get_usage*) echo '{}';; esac;;
  *--headless*) read length; printf 'Content-Length: {}\r\n\r\n%s' '{framed}';;
esac
cat >/dev/null"#,
                claude::tests::says(json!({"rate_limits": {"five_hour": {"utilization": 4}}})),
                framed.len()
            ),
        );
        let work = [("LOGIN", "/srv/work".to_string())];
        let login = |kind, env| Login {
            kind,
            program: &program,
            version: None,
            env,
            login_file: None,
        };
        let yes = json!({"known": true, "signed_in": true, "method": "claude.ai", "until": null});
        let before = crate::clock::clock();
        let usage = |login: &Login, status: &Value, afresh| {
            let mut told = usage(login, status, afresh);
            // The numbers say when they are from, whichever second that was.
            if let Some(given) = told.as_object_mut().unwrap().remove("given") {
                assert!(given.as_i64().unwrap() >= before && told.get("quotas").is_some());
            }
            told
        };
        assert_eq!(
            usage(&login(AgentKind::Claude, &work), &yes, Afresh::Nothing),
            json!({"known": true, "source": "claude auth status", "signed_in": true, "method": "claude.ai",
                   "expires": null, "quotas": [{"name": "5-hour limit", "used_percent": 4.0}]})
        );
        assert_eq!(
            usage(&login(AgentKind::Copilot, &work), &yes, Afresh::Nothing),
            json!({"known": true, "source": "account.getQuota", "quotas": [{"name": "Chat", "used_percent": 10.0}]})
        );
        // Another folder is another login, whose program fails here: its sign-in is still told.
        let other = usage(&login(AgentKind::Claude, &[]), &yes, Afresh::Nothing);
        assert!(
            other["known"] == true
                && other.get("quotas").is_none()
                && other["plan_why"]
                    .as_str()
                    .unwrap()
                    .contains("without an answer"),
            "{other}"
        );
        // Signed out, no program is run.
        let no = json!({"known": true, "signed_in": false});
        for kind in [
            AgentKind::Claude,
            AgentKind::Copilot,
            AgentKind::Antigravity,
        ] {
            let gone = Login {
                program: Path::new("/nonexistent"),
                ..login(kind, &work)
            };
            let said = usage(&gone, &no, Afresh::Everything);
            assert!(
                said.get("quotas").is_none() && said.get("plan_why").is_none(),
                "{said}"
            );
        }
    }

    #[test]
    fn only_a_plan_account_marks_its_turn_end_and_tells_open_pages() {
        let dir = testdir::TestDir::new("workroom-plan-usage", "turn-end");
        let e = crate::engine::tests::engine_in(&dir, "");
        let page = e.subscribe();
        // A model server or key account, or a program without plan usage, changes nothing.
        for ctx in [
            TurnCtx {
                own_server: true,
                ..TurnCtx::for_tests()
            },
            TurnCtx {
                kind: AgentKind::Pi,
                account: "pi".into(),
                ..TurnCtx::for_tests()
            },
        ] {
            e.plan_turn_ended(&ctx);
        }
        assert!(page.try_recv().is_err());
        // A plan account emits `plan_turn_ended` (not `plan_numbers`) under `agent`, unstored.
        e.plan_turn_ended(&TurnCtx::for_tests());
        let (id, line) = page.try_recv().expect("the open page is told");
        let event: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(
            (id, event["kind"].as_str(), event["data"]["agent"].as_str()),
            (0, Some("plan_turn_ended"), Some("claude"))
        );
    }

    #[test]
    fn numbers_that_are_not_new_say_from_when_and_why() {
        let quotas = vec![json!({"name": "Chat"})];
        let old = Told {
            quotas: quotas.clone(),
            given: Some(7),
            as_of: Some(7),
            why: Some("no network".into()),
            asking: true,
            none: false,
        };
        assert_eq!(
            in_json("x", old, None),
            json!({"known": true, "source": "x", "quotas": quotas, "given": 7, "as_of": 7, "plan_why": "no network", "asking": true})
        );
        let none = Told {
            why: Some("no".into()),
            ..Told::default()
        };
        assert_eq!(
            in_json("x", none, None),
            json!({"known": false, "why": "no"})
        );
    }
}
