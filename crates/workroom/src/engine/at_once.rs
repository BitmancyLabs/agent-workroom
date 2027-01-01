//! What says where tasks stand and whose move they wait for, read for all of them in one go: the same few queries for
//! three hundred tasks as for one.
//!
//! `standing.rs` and `whose_move.rs` decide; this file only reads. The page asks for the state often, and of every open
//! task whose move it is, so nothing they need of a task at rest may be a query of its own: what they need of a new
//! table is read here ([`AtOnce::read`]). A test counts (`the_state_asks_no_more_for_more_tasks_at_rest`).
//!
//! All of it is of one moment: the rows in one call of `Engine::db`, whether a workflow is acting on a task together with
//! them ([`Engine::with_acted_on`]), and what goes on in memory just before them, for what ends meanwhile leaves its
//! mark in the rows.
//!
//! Area: Views.

use std::cell::RefCell;

use super::*;

static NONE: Value = Value::Null;

/// The rows of every task, or of one ([`Engine::at_once`]), by the task's id.
#[derive(Default)]
pub(super) struct AtOnce {
    /// Those with a turn, what follows one, a check, a quick check after a turn, or a workflow acting on them.
    busy: HashSet<i64>,
    /// No moment was found in which no workflow's run began or ended, so of one task all counts as busy, and of many
    /// each is to be read by itself.
    unsteady: bool,
    /// The projects whose coordinator's news waits a while for more.
    settling: HashSet<i64>,
    /// How many requests of each task wait for the person.
    pub(super) pending: HashMap<i64, i64>,
    /// The numbers of those requests, and of the folders a task asked for (`later.rs`).
    asks: HashMap<i64, Vec<String>>,
    /// Those that asked for a folder.
    pub(super) asked: HashSet<i64>,
    /// Their latest check: `state` and the commit it ran on (`head`).
    pub(super) checks: HashMap<i64, Value>,
    /// Their latest quick check after a turn, with what of its project says when the check of all the work comes.
    pub(super) quick: HashMap<i64, Value>,
    /// Their own agent's last turn, when that has ended.
    pub(super) ended: HashMap<i64, Value>,
    /// What starts by itself (`reading::to_start`).
    pub(super) to_start: HashMap<i64, Value>,
    /// Those that wait in line for room.
    pub(super) in_line: HashSet<i64>,
    /// Those with work of their agent's that is not on their branch yet.
    pub(super) unfetched: HashSet<i64>,
    /// Their place in the line of finished work.
    finish: HashMap<i64, Value>,
    /// Their pull request online, where their finished work went into one.
    pulls: HashMap<i64, Value>,
    /// Those with a turn kept to start by itself.
    kept: HashSet<i64>,
    /// When their last turn ended, or began when it still runs.
    last_ts: HashMap<i64, i64>,
    /// The open tasks, for what is asked of a maker: `state`, `flow`, `title`, `lead_of`.
    open: HashMap<i64, Value>,
    projects: HashMap<i64, Value>,
    drivers: HashMap<String, i64>,
    /// The news of each coordinator.
    news: HashMap<i64, News>,
    /// The attempts that have no row of their own (`attempts::tried_rows`).
    pub(super) tried: Vec<Value>,
    /// The workflow versions read so far.
    pub(super) versions: RefCell<HashMap<String, Option<Value>>>,
}

#[derive(Default)]
struct News {
    /// Some waits to be told, and is to start it.
    waits: bool,
    /// When news was last told whose turn has not begun.
    told_ts: Option<i64>,
    /// How often news started it in the last day.
    wakes: i64,
}

/// A project's coordinator, as far as it can still look at anything.
pub(super) struct Lead {
    pub(super) id: i64,
    /// News is about to start it, or has: what waits or settles while it may be started, or is told and its turn has
    /// not begun, no longer ago than `since`.
    pub(super) hears: bool,
}

fn ids(rows: Vec<Value>) -> HashSet<i64> {
    rows.iter().filter_map(|r| r["task_id"].as_i64()).collect()
}

pub(super) fn by_task(rows: Vec<Value>) -> HashMap<i64, Value> {
    rows.into_iter()
        .map(|r| (r["task_id"].as_i64().unwrap_or(0), r))
        .collect()
}

impl AtOnce {
    /// Every row, or those of the task `only` and of whoever may have made it.
    fn read(c: &Connection, only: Option<i64>) -> Result<AtOnce, String> {
        let of = |column: &str| match only {
            None => "1 = 1".to_string(),
            Some(id) => format!(
                "{column} IN (SELECT {id} UNION SELECT parent_id FROM tasks WHERE id = {id} \
                 UNION SELECT lead_task FROM projects)"
            ),
        };
        let rows = |sql: String| db::rows(c, &sql, []);
        let pending = rows(format!(
            "SELECT task_id, COUNT(*) AS n, group_concat('ask-' || id) AS asks FROM permissions \
             WHERE state = 'pending' AND {} GROUP BY task_id",
            of("task_id")
        ))?;
        let asked = rows(format!(
            "SELECT task_id, group_concat('folder-' || id) AS asks FROM shares WHERE state = 'asked' AND {} GROUP BY task_id",
            of("task_id")
        ))?;
        let checks = rows(format!(
            "SELECT id, task_id, state, head FROM checks \
             WHERE id IN (SELECT MAX(id) FROM checks WHERE {} GROUP BY task_id)",
            of("task_id")
        ))?;
        let quick = rows(format!(
            "SELECT q.id, q.task_id, q.state, q.head, p.check_when, p.check_command, p.quick_check, p.history \
             FROM quick_checks q JOIN tasks t ON t.id = q.task_id JOIN {} p ON p.id = t.project_id \
             WHERE t.state NOT IN ('merged', 'discarded') AND q.id IN (SELECT MAX(id) FROM quick_checks \
             WHERE state NOT IN ('dropped', 'cut') AND {} GROUP BY task_id)",
            project_folder::ROWS,
            of("task_id")
        ))?;
        let ended = rows(format!(
            "SELECT s.task_id, t.id, t.state, t.outcome, t.ended_ts, t.cut_why FROM turns t JOIN sessions s ON s.id = t.session_id \
             WHERE t.id IN (SELECT MAX(t2.id) FROM turns t2 JOIN sessions s2 ON s2.id = t2.session_id \
             WHERE s2.role = 'author' AND {} GROUP BY s2.task_id) AND t.state != 'running'",
            of("s2.task_id")
        ))?;
        let last = rows(format!(
            "SELECT s.task_id, COALESCE(t.ended_ts, t.started_ts) AS ts FROM turns t JOIN sessions s ON s.id = t.session_id \
             WHERE t.id IN (SELECT MAX(t2.id) FROM turns t2 JOIN sessions s2 ON s2.id = t2.session_id \
             WHERE {} GROUP BY s2.task_id)",
            of("s2.task_id")
        ))?;
        let in_line = rows(format!(
            "SELECT task_id FROM turn_line WHERE {}",
            of("task_id")
        ))?;
        let unfetched = rows(format!(
            "SELECT task_id FROM sessions WHERE work_pending != '' AND {}",
            of("task_id")
        ))?;
        let finish = rows(format!("SELECT * FROM finish_line WHERE {}", of("task_id")))?;
        let pulls = rows(pull_stands::rows_sql(&of("p.task_id")))?;
        let kept = rows(format!(
            "SELECT task_id FROM resume_after_limit WHERE {}",
            of("task_id")
        ))?;
        let open = rows(format!(
            "SELECT id AS task_id, id, state, flow, title, lead_of FROM seen_tasks \
             WHERE state NOT IN ('merged', 'done', 'discarded') AND {}",
            of("id")
        ))?;
        let projects = rows(format!(
            "SELECT id, kind, lead_on, lead_task, lead_wakes, archived_ts, paused_ts FROM {}",
            project_folder::ROWS
        ))?;
        let drivers = rows("SELECT name, seen_ts FROM drivers".into())?;
        let at = now();
        let told = db::rows(
            c,
            "SELECT to_task, from_actor, state, delivered_turn, delivered_ts FROM messages \
             WHERE to_task IN (SELECT lead_task FROM projects) AND from_actor IN (?1, ?2) \
             AND (state = 'waiting' OR (state = 'delivered' AND delivered_turn = 0))",
            params![leads::NEWS, leads::NEWS_WAITS],
        )?;
        let mut news: HashMap<i64, News> = HashMap::new();
        for m in told {
            let of = news.entry(m["to_task"].as_i64().unwrap_or(0)).or_default();
            if m["state"] == "waiting" {
                of.waits |= m["from_actor"] == leads::NEWS;
                continue;
            }
            let ts = m["delivered_ts"].as_i64().unwrap_or(0);
            of.told_ts = of.told_ts.max(Some(ts));
        }
        for (lead, wakes) in lead_wakes_in(c, None, at)? {
            news.entry(lead).or_default().wakes = wakes;
        }
        let mut asks: HashMap<i64, Vec<String>> = HashMap::new();
        for r in pending.iter().chain(&asked) {
            let named = r["asks"]
                .as_str()
                .unwrap_or("")
                .split(',')
                .map(String::from);
            asks.entry(r["task_id"].as_i64().unwrap_or(0))
                .or_default()
                .extend(named);
        }
        Ok(AtOnce {
            asks,
            pending: pending
                .iter()
                .filter_map(|r| Some((r["task_id"].as_i64()?, r["n"].as_i64()?)))
                .collect(),
            asked: ids(asked),
            checks: by_task(checks),
            quick: by_task(quick),
            ended: by_task(ended),
            to_start: by_task(reading::to_start(c, only.unwrap_or(0))?),
            in_line: ids(in_line),
            unfetched: ids(unfetched),
            finish: by_task(finish),
            pulls: by_task(pulls),
            kept: ids(kept),
            last_ts: last
                .iter()
                .filter_map(|r| Some((r["task_id"].as_i64()?, r["ts"].as_i64()?)))
                .collect(),
            open: by_task(open),
            projects: projects
                .into_iter()
                .filter_map(|p| Some((p["id"].as_i64()?, p)))
                .collect(),
            drivers: drivers
                .iter()
                .filter_map(|d| Some((d["name"].as_str()?.to_string(), d["seen_ts"].as_i64()?)))
                .collect(),
            news,
            tried: attempts::tried_rows(c, only.unwrap_or(0))?,
            ..AtOnce::default()
        })
    }

    /// Whether these rows can be told of many tasks; else each is read by itself.
    pub(super) fn steady(&self) -> bool {
        !self.unsteady
    }

    /// Whether something went on with the task as its rows were read.
    pub(super) fn is_busy(&self, task_id: i64) -> bool {
        self.unsteady || self.busy.contains(&task_id)
    }

    /// The task's row of `tried`: none for a task with a row of its own.
    pub(super) fn attempt(&self, task_id: i64) -> Option<&Value> {
        self.tried
            .iter()
            .find(|a| a["task_id"].as_i64() == Some(task_id))
    }

    /// The task's place in the line of finished work, or null.
    pub(super) fn finish(&self, task_id: i64) -> &Value {
        self.finish.get(&task_id).unwrap_or(&NONE)
    }

    /// What the task's agents ask the person, each request with a name of its own.
    pub(super) fn asks(&self, task_id: i64) -> &[String] {
        self.asks.get(&task_id).map_or(&[], Vec::as_slice)
    }

    /// The row of the task's pull request, or null.
    pub(super) fn pull(&self, task_id: i64) -> &Value {
        self.pulls.get(&task_id).unwrap_or(&NONE)
    }

    /// How the task's pull request stands.
    pub(super) fn online(&self, task_id: i64) -> pull_stands::Stands {
        pull_stands::stands(self.pull(task_id))
    }

    /// Whether its pull request was merged there, and its work is not in the project here yet.
    pub(super) fn merged_online(&self, task_id: i64) -> bool {
        self.pulls
            .get(&task_id)
            .is_some_and(|r| r["state"] == "merged" && !pull_stands::over(r))
    }

    /// Whether its work, merged there, began to go into the project here, and what follows that is still to be done: its
    /// row is kept until then.
    pub(super) fn lands_from_online(&self, task_id: i64) -> bool {
        let row = self.pull(task_id);
        row["state"] == "merged" && row["landed"].as_i64().unwrap_or(0) > 0
    }

    /// What the quick check said of the task's work, and whether of the work as it is now: only where the check of all
    /// the work waits for Finish and has not looked at that work (as `Engine::quick_standing` says it).
    pub(super) fn quick_of(&self, task: &Value) -> Option<(&Value, bool)> {
        let id = task["id"].as_i64()?;
        let current = |row: &Value| row["head"] != "" && row["head"] == task["head_sha"];
        let checked = self
            .checks
            .get(&id)
            .is_some_and(|c| current(c) && c["state"] != check::NOT_NEEDED);
        let quick = self.quick.get(&id)?;
        (!checked && check::check_when(quick) == check::AT_FINISH).then(|| (quick, current(quick)))
    }

    /// How its own agent's last turn ended, or null.
    pub(super) fn last_turn(&self, task_id: i64) -> &Value {
        self.ended.get(&task_id).unwrap_or(&NONE)
    }

    /// When the task's last turn ended, or began when it still runs; 0 when it had none.
    pub(super) fn last_turn_ts(&self, task_id: i64) -> i64 {
        self.last_ts.get(&task_id).copied().unwrap_or(0)
    }

    pub(super) fn is_chat(&self, task: &Value) -> bool {
        self.project_of(task)["kind"] == rows::CHATS
    }

    pub(super) fn is_paused(&self, task: &Value) -> bool {
        self.project_of(task)["paused_ts"].as_i64().unwrap_or(0) > 0
    }

    fn project_of(&self, task: &Value) -> &Value {
        task["project_id"]
            .as_i64()
            .and_then(|id| self.projects.get(&id))
            .unwrap_or(&NONE)
    }

    pub(super) fn driver_seen(&self, name: &str) -> i64 {
        self.drivers.get(name).copied().unwrap_or(0)
    }

    /// A maker's row while it is open, with whether it is at work: a turn of it runs, waits in line for room or starts
    /// again by itself, what follows a turn goes on, or its workflow is acting on it.
    pub(super) fn at_work(&self, task_id: i64) -> Option<(&Value, bool)> {
        let row = self.open.get(&task_id)?;
        let works = self.is_busy(task_id)
            || self.kept.contains(&task_id)
            || self.in_line.contains(&task_id)
            || row["state"] == TaskState::Working;
        Some((row, works))
    }

    /// The coordinator of the task's project: none when it is off, has ended, or its project is paused or archived.
    /// `since`: when the task came to rest.
    pub(super) fn lead_of(&self, task: &Value, since: i64) -> Option<Lead> {
        let project = self.project_of(task);
        let project_id = project["id"].as_i64()?;
        let at = |k: &str| project[k].as_i64().unwrap_or(0);
        let id = at("lead_task");
        let here = at("lead_on") == 1
            && at("paused_ts") == 0
            && at("archived_ts") == 0
            && self
                .open
                .get(&id)
                .is_some_and(|t| t["lead_of"].as_i64() == Some(project_id));
        if !here {
            return None;
        }
        let none = News::default();
        let news = self.news.get(&id).unwrap_or(&none);
        // News that waits only because it started the coordinator as often as it may in a day starts nobody, and
        // whoever cannot be started is not looking.
        let may_start = news.wakes < project["lead_wakes"].as_i64().unwrap_or(leads::LEAD_WAKES);
        let hears = may_start && (news.waits || self.settling.contains(&project_id))
            || news.told_ts.is_some_and(|ts| ts >= since);
        Some(Lead { id, hears })
    }
}

/// How often news started each coordinator (or only `lead`) in the last day: one per turn Workroom started for news
/// (not what the person or another agent started), or one being started now (`delivered_turn = 0`). A start more than a
/// day ahead is not counted (wrong clock). Lives here (`Views`) so both `AtOnce` and `leads.rs` (`Team`) share it.
pub(super) fn lead_wakes_in(
    c: &Connection,
    only: Option<i64>,
    at: i64,
) -> Result<HashMap<i64, i64>, String> {
    let target = if only.is_some() {
        "m.to_task = ?4"
    } else {
        "m.to_task IN (SELECT lead_task FROM projects)"
    };
    let sql = format!(
        "SELECT m.to_task, COUNT(DISTINCT m.delivered_turn) AS n FROM messages m \
         WHERE {target} AND m.from_actor = ?1 AND m.state = 'delivered' AND m.delivered_ts BETWEEN ?2 AND ?3 \
         AND (m.delivered_turn = 0 OR EXISTS ( \
             SELECT 1 FROM turns t JOIN messages p ON p.id = CAST(substr(t.principal, 9) AS INTEGER) \
             WHERE t.id = m.delivered_turn AND t.by = 'workroom' AND t.principal LIKE 'message:%' AND p.from_actor = ?1)) \
         GROUP BY m.to_task"
    );
    let (a, b) = (at - 86_400, at + 86_400);
    let rows = match only {
        Some(lead) => db::rows(c, &sql, params![leads::NEWS, a, b, lead])?,
        None => db::rows(c, &sql, params![leads::NEWS, a, b])?,
    };
    let n = |r: &Value, k: &str| r[k].as_i64().unwrap_or(0);
    Ok(rows.iter().map(|r| (n(r, "to_task"), n(r, "n"))).collect())
}

impl Engine {
    /// The rows of every task, or of the task `only`, with what `more` reads in the same go.
    pub(super) fn at_once<T>(
        &self,
        only: Option<i64>,
        more: impl Fn(&Connection) -> Result<T, String>,
    ) -> R<(T, AtOnce)> {
        // Asked before the rows are read: what goes on now and ends meanwhile leaves its mark in them. News settles,
        // waits as a message, and is taken by a turn: asked in this order, none of it is missed.
        let mut busy: HashSet<i64> = lock(&self.following).keys().copied().collect();
        busy.extend(lock(&self.checking).keys());
        busy.extend(lock(&self.quick_after).keys());
        let settling = lock(&self.lead_settling).clone();
        // A run of a workflow's actions writes the row more than once, so one that begins meanwhile leaves a row of its
        // middle, which reads as a task at rest: whether one holds a task is read with the rows, as one moment.
        let ((more, rows), acted_on) = self.with_acted_on(|| {
            if only.is_some() {
                // A test holds the reader of one task here, before its row.
                crate::test_hooks::wait(test_hook!("WORKROOM_TEST_STANDING_HOLD"));
            }
            self.db(|c| Ok((more(c)?, AtOnce::read(c, only)?)))
        })?;
        busy.extend(acted_on.on);
        let mut rows = rows;
        self.with_names(&mut rows.tried);
        let every = AtOnce {
            busy,
            unsteady: acted_on.unsteady,
            settling,
            ..rows
        };
        Ok((more, every))
    }
}
