//! Workroom's own tables in `HOME/workroom.db` (the record's anchor copy lives in the same file, through the crate `store`).
//! Rows are handed to the rest of the program as JSON objects, one key per column, or, for the tables read most
//! often (`tasks`, `turns`), as typed rows (`rows.rs`, [`typed_one`]) whose columns are named once.

use std::path::Path;

use rusqlite::types::ValueRef;
use rusqlite::{Connection, Params};
use serde_json::{json, Map, Value};

pub mod commands;
pub mod folders;
pub mod together;
pub mod tries;

/// The meter (`meter`: one row a turn, with what its program reported; a number it did not report is NULL, not 0)
/// and what budgets keep beside it (`budget_marks`: a warning already given in a period; `budget_allowed`: turns a
/// person let through past a limit) are described in `budgets/`. A database from before gets them empty: turns
/// that ran before the meter are not in it. So is `searches` (one row a search that an account ran for an agent of
/// another, with what it used): an earlier Workroom leaves it as it is, and does not count what is in it.
///
/// Earlier versions kept the decisions agents reported in three more tables (`decisions`, `decision_reversals`,
/// `decision_levels`) and a column `projects.decision_areas`. This version makes none of them and reads none: a
/// database that has them keeps them, with every row, untouched (`missing_columns` does not name them).
///
/// `workflow_files` holds the SHA-256 of each workflow file as Workroom last saw it, so that a file changed by hand
/// is noticed and written to the record once. `hook_seen` holds the `webhook-id` of each request a hook took, for
/// as long as a request of that time would still be taken, so that the same request makes one item.
/// `messages` holds what agents sent one another (`engine::messages`): who sent it, from which turn, to which item,
/// its text, whether it asks for an answer, the chain of wakes it is part of and how far along it, and what became
/// of it (`waiting`, `delivered`, `held`, `dropped`). `message_turns` holds, for a turn that was given a message,
/// the chain and the furthest hop it was given, so that a message the turn sends goes one hop further.
/// `account_rest` holds each account that reached its usage limit and until when it rests; `resume_after_limit` the
/// turn that limit cut, to start again once it resets (`engine::rest`), or that a restart of Workroom cut, to start
/// again at once (`engine::recover`).
/// `account_use` holds each limit of an account's plan as its program last said it (`engine::kept_for_me`): how many
/// percent are `used`, the `model` whose turns alone draw on it (empty: all), when it resets (0: not said), and when that
/// was `seen`.
/// `turn_line` holds the turn of each task that waits in line for room (`engine::turn_line`). A `pos` of 0 or less was
/// put at the front; of the others the lowest goes first among work that is under way, and among new work. It keeps what
/// it is started with (`how`: a person's `message`, which is in `queued`; a `wake` by another agent's message, which is
/// in `messages`; or any other `turn`, kept here), the account and whether it only reads, for what it waits for, and
/// `now`: 1 when the person said to start it without waiting for room, 2 when they only let it use the part of a plan
/// they keep for themselves. `stopped` is the turn it goes on with, where that one was under way when its agent was
/// paused (`engine::agent_pause`), and `step` the visit of a step of the workflow that a `turn` belongs to; `anew` is 1 once the pause is over,
/// for a turn that takes its agent as its file is by then. `turn_behind` holds, whole (`turn`), the turns that wait
/// behind a task's first in that line.
/// `agent_pauses` holds the named agents a person paused: which of its organization, which one of that id (`life`, as in
/// `agent_versions`), what it was called then, since when, and who did it.
/// `finish_line` holds each task whose finished work waits to go into its project (`engine::finish_line`), lowest `pos`
/// first: its place (`state`: `waits`, `going`, `in`, `left`), the `run` of the line it belongs to, the commit the person
/// read (`seen`), the versions they chose (`choices`), the last check that had ended then (`checked`), the project's
/// commit just before the work goes in (`tip`), why the line stands `still` for it (of one that is `going`: what of its
/// finish is still to be done, its work being in), whether it could not be read if it is in (`unread`), and `why` it left
/// and what `kind` of reason that is. `goes`: the repository online that the person was shown it goes to, empty for the
/// project here. `says`: the title and the text that its pull request gets.
/// `finish_command` holds the runs of a command after Finish that a project waits for before more goes in
/// (`engine::finish_command`): the `kind` (`task`, `group`), the `tasks` it is for, its folder (`run`), and its `state`:
/// `runs`, or how it ended where that was not well.
/// `pull_requests` holds each task whose finished work is in a pull request online, or on its way into one
/// (`engine::finish_pull`): how that stands (`state`: `sending`, `open`, `merged`, `closed`), the repository, the branch it
/// is to go into (`base`) and its own, its `number` and `url`, the commit the person read (`seen`), the one that was sent
/// (`sent`), the same two of each Finish that was sent to it before (`earlier`, as JSON), and the last one seen `there`, what is in its `way` and `why`, who merged or closed it (`ended_by`) and as
/// which commit (`merged_as`), since when nothing could be read of it (`unread`), when its work began to go into the
/// project here (`landed`), who sent it (`person_id`), and whether GitHub merges it by itself (`rules`, `rules_why`,
/// `armed`, `rules_at`, `again`: `engine::pull_rules`), or a person does for these files (`person_merges`).
/// `pull_texts` holds the title and the text of a pull request that is not open yet (`engine::pull_text`): `by` the task's
/// `agent`, as a draft, or as the `person` sent them, and the last turn there was then (`turn_id`).
/// `finish_half` holds what a finish that was cut half way left staged in a project, until it is gone from there: whose
/// it was (`task_id`, the commit `seen`, counted from `was`), the project's commit then (`tip`), and the `files` in which
/// it cannot be told from an edit of the person's (empty while that was not looked at). It is the project's, whatever
/// becomes of the task and its place in the line.
/// `rooms` holds the team chats (`engine::rooms`): each one's name and organization, who is in line to answer
/// (`queue`, task ids as JSON), who answers now and in which turn, and how many answers the person's last message
/// may still set off. `room_members` holds each agent of a room with its quick chat and the last line it was shown;
/// `room_lines` what was said in it, by the person, an agent or Workroom. `notices` holds what the page's bell
/// lists (`engine::notices`): each once by its key, with when the person read and cleared it. `news_told` holds
/// the entries of What's new already told (`engine::news`). `upkeep` holds work done once on an installation's data, how
/// far it is and how much it cleared (`engine::repeats`: 'clearing', 'cleared', 'done'). It also holds what one start
/// leaves for the next to read: how far the conversations were looked through for checks a stop ended
/// (`engine::cut_runs`), and the order of the line for heavy commands at a restart with the commands that restart
/// cut (`engine::kept_places`). `database_log` holds what was
/// done to the database itself (`crate::database`) until the record has it: written in the same step as the change.
/// A row of `upkeep` also says what the "always allow" answers were given for (`engine::taken_up`).
/// `suggestions` holds what named agents suggested to keep in mind (`engine::suggestions`): its `kind` (`note`, or
/// `skill`; or `advice`, which changes nothing), the agent it is about (`org`, `agent`, and which `life` of that id,
/// `crate::track`), the agent that made it (`by_agent`), what it would do (`action`: `add`, `change`, `remove`) to which
/// `note` (or skill, by its name), what that said then (`was`), the words suggested, why, what happened that shows it, the tasks it is
/// based on, a digest by which the same one is known again (`same`), and what became of it (`state`: `open`,
/// `approved`, `dismissed`). `note_changes` holds each change of an agent's note or skill file made in Workroom (`kind`), with the file's
/// whole text before and after (null: no file), so that it can be undone. It is written before the file is, and `done`
/// once the file and the record have it: a stop in between is gone on from (`detail` is what the record is to say, `mark`
/// by what its entry there is known: random, since a number is given again where an older copy is put back).
/// `person_id` is who decided the suggestion (empty while it waits), and whose change it is.
/// Neither gives an agent anything: what an agent is told is read from its files.
/// `memory_notes` holds, for a note of a project's memory, who last changed it (`by`: `person`, or an agent's name in the
/// record, on `task_id`; empty for not known), the SHA-256 of what it said then, when the person said it is still true, and
/// what had come in from `outside` before an agent wrote it (kinds with their addresses, as JSON). `outside_text` holds
/// what each task was given of the web and of remote tools (`engine::note_origins`).
/// `crossings` holds the messages agents asked to pass to another project (`engine::messages`): the words exactly as the
/// person is shown them, the project as the agent named it (empty for an answer, which `reply_to` names the message of),
/// what became of it (`state`: `going` until it is known whether it goes with nobody
/// asked, `open`, `allowed`, `refused`, or `closed` when its task was discarded), the `message` a
/// yes made of it and the project its sender was of then (`from_project`), the turn that was told of a no (`told_turn`),
/// and who decided (`person_id`). For one that went with nobody asked, `direction` is what let it; for one that asks although
/// its direction is always allowed, `asks_why` says why.
/// `directions` holds from which project to which one the person always allows messages (`engine::messages`): one row for each
/// yes, with the organization both were in then, the ask on whose card it was given, who gave it and when. It counts while
/// `ended_ts` is 0, and `ended` says why it does not any more.
/// `people` holds the people of this Workroom (`crate::people`, which makes the table).
///
/// `projects` stands here as the first version of the database had it. The second takes what is about its folder out of it,
/// into `folders` (`db/folders.rs`), which every database goes through, a new one too.
pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS database_log (id INTEGER PRIMARY KEY, actor TEXT NOT NULL, action TEXT NOT NULL, detail TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS upkeep (name TEXT PRIMARY KEY, stage TEXT NOT NULL, lines INTEGER NOT NULL DEFAULT 0,
  bytes INTEGER NOT NULL DEFAULT 0, ts INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS messages (id INTEGER PRIMARY KEY, from_task INTEGER NOT NULL, from_turn INTEGER NOT NULL,
  from_actor TEXT NOT NULL, from_name TEXT NOT NULL, to_task INTEGER NOT NULL, text TEXT NOT NULL,
  needs_reply INTEGER NOT NULL DEFAULT 0, reply_to INTEGER NOT NULL DEFAULT 0, chain INTEGER NOT NULL DEFAULT 0,
  hop INTEGER NOT NULL DEFAULT 0, state TEXT NOT NULL, why TEXT NOT NULL DEFAULT '', created_ts INTEGER NOT NULL,
  delivered_turn INTEGER NOT NULL DEFAULT 0, delivered_ts INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS messages_to ON messages (to_task, id);
CREATE INDEX IF NOT EXISTS messages_from ON messages (from_task, id);
CREATE TABLE IF NOT EXISTS rooms (id INTEGER PRIMARY KEY, name TEXT NOT NULL, org TEXT NOT NULL,
  created_ts INTEGER NOT NULL, queue TEXT NOT NULL DEFAULT '[]', current INTEGER NOT NULL DEFAULT 0,
  turn INTEGER NOT NULL DEFAULT 0, turns_left INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS room_members (room_id INTEGER NOT NULL, task_id INTEGER NOT NULL, agent TEXT NOT NULL,
  name TEXT NOT NULL, pos INTEGER NOT NULL, seen INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (room_id, task_id));
CREATE TABLE IF NOT EXISTS room_lines (id INTEGER PRIMARY KEY, room_id INTEGER NOT NULL, who TEXT NOT NULL,
  task_id INTEGER NOT NULL DEFAULT 0, text TEXT NOT NULL, extra TEXT NOT NULL DEFAULT '{}', ts INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS room_lines_room ON room_lines (room_id, id);
CREATE TABLE IF NOT EXISTS notices (id INTEGER PRIMARY KEY, key TEXT NOT NULL UNIQUE, kind TEXT NOT NULL,
  task_id INTEGER NOT NULL DEFAULT 0, room_id INTEGER NOT NULL DEFAULT 0, title TEXT NOT NULL,
  body TEXT NOT NULL DEFAULT '', ts INTEGER NOT NULL, read_ts INTEGER NOT NULL DEFAULT 0,
  cleared_ts INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS notices_task ON notices (task_id);
CREATE TABLE IF NOT EXISTS news_told (id TEXT PRIMARY KEY, ts INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS message_turns (turn_id INTEGER PRIMARY KEY, chain INTEGER NOT NULL, hop INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS projects (id INTEGER PRIMARY KEY, name TEXT NOT NULL, path TEXT NOT NULL UNIQUE,
  base_branch TEXT NOT NULL, created_ts INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS tasks (id INTEGER PRIMARY KEY, project_id INTEGER NOT NULL, title TEXT NOT NULL,
  prompt TEXT NOT NULL, state TEXT NOT NULL, note TEXT NOT NULL DEFAULT '', branch TEXT NOT NULL DEFAULT '',
  worktree TEXT NOT NULL DEFAULT '', base_sha TEXT NOT NULL DEFAULT '', model TEXT NOT NULL DEFAULT '',
  mode TEXT NOT NULL DEFAULT 'ask', merge_sha TEXT NOT NULL DEFAULT '', created_ts INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS tasks_state ON tasks (state, id);
CREATE INDEX IF NOT EXISTS tasks_project ON tasks (project_id);
CREATE TABLE IF NOT EXISTS sessions (id INTEGER PRIMARY KEY, task_id INTEGER NOT NULL, role TEXT NOT NULL,
  agent TEXT NOT NULL, agent_session TEXT NOT NULL DEFAULT '', state TEXT NOT NULL, verdict TEXT NOT NULL DEFAULT '',
  summary TEXT NOT NULL DEFAULT '', cost_usd REAL NOT NULL DEFAULT 0, created_ts INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS sessions_task ON sessions (task_id, id);
CREATE TABLE IF NOT EXISTS turns (id INTEGER PRIMARY KEY, session_id INTEGER NOT NULL, prompt TEXT NOT NULL,
  state TEXT NOT NULL, unit TEXT NOT NULL DEFAULT '', outcome TEXT NOT NULL DEFAULT '', commit_sha TEXT NOT NULL DEFAULT '',
  cost_usd REAL NOT NULL DEFAULT 0, started_ts INTEGER NOT NULL, ended_ts INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS turns_session ON turns (session_id, id);
CREATE INDEX IF NOT EXISTS turns_running ON turns (session_id) WHERE state = 'running';
CREATE TABLE IF NOT EXISTS events (id INTEGER PRIMARY KEY AUTOINCREMENT, ts INTEGER NOT NULL, task_id INTEGER NOT NULL,
  session_id INTEGER NOT NULL, kind TEXT NOT NULL, data TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS events_task ON events (task_id, id);
CREATE INDEX IF NOT EXISTS events_kind_task ON events (kind, task_id, id);
CREATE TABLE IF NOT EXISTS frames (id INTEGER PRIMARY KEY AUTOINCREMENT, ts INTEGER NOT NULL, session_id INTEGER NOT NULL,
  turn_id INTEGER NOT NULL, dir TEXT NOT NULL, body TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS frames_ts ON frames (ts);
CREATE TABLE IF NOT EXISTS permissions (id INTEGER PRIMARY KEY, session_id INTEGER NOT NULL, task_id INTEGER NOT NULL,
  turn_id INTEGER NOT NULL, request_id TEXT NOT NULL, tool TEXT NOT NULL, input TEXT NOT NULL, state TEXT NOT NULL,
  answer TEXT NOT NULL DEFAULT '', asked_ts INTEGER NOT NULL, answered_ts INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS permissions_task_state ON permissions (task_id, state, id);
CREATE INDEX IF NOT EXISTS permissions_turn ON permissions (turn_id, id);
CREATE TABLE IF NOT EXISTS rules (id INTEGER PRIMARY KEY, task_id INTEGER NOT NULL, tool TEXT NOT NULL,
  created_ts INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS rules_task ON rules (task_id);
CREATE TABLE IF NOT EXISTS project_rules (id INTEGER PRIMARY KEY, project_id INTEGER NOT NULL, tool TEXT NOT NULL,
  prefix TEXT NOT NULL DEFAULT '', created_ts INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS project_rules_project ON project_rules (project_id);
CREATE TABLE IF NOT EXISTS checks (id INTEGER PRIMARY KEY, task_id INTEGER NOT NULL, head TEXT NOT NULL, command TEXT NOT NULL,
  by TEXT NOT NULL DEFAULT 'workroom', state TEXT NOT NULL, exit_code INTEGER, output TEXT NOT NULL DEFAULT '', why TEXT NOT NULL DEFAULT '',
  started_ts INTEGER NOT NULL, ended_ts INTEGER NOT NULL DEFAULT 0, duration_ms INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS checks_task ON checks (task_id, id);
-- the quick checks Workroom ran by itself after a turn (`engine/quick_after.rs`): never among `checks`, which say whether
-- the project's check passed. `run` is its number in the task's line of runs
CREATE TABLE IF NOT EXISTS quick_checks (id INTEGER PRIMARY KEY, task_id INTEGER NOT NULL, head TEXT NOT NULL, command TEXT NOT NULL,
  run INTEGER NOT NULL DEFAULT 0, state TEXT NOT NULL, exit_code INTEGER, output TEXT NOT NULL DEFAULT '', why TEXT NOT NULL DEFAULT '',
  started_ts INTEGER NOT NULL, ended_ts INTEGER NOT NULL DEFAULT 0, duration_ms INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS quick_checks_task ON quick_checks (task_id, id);
CREATE TABLE IF NOT EXISTS queued (id INTEGER PRIMARY KEY, task_id INTEGER NOT NULL, text TEXT NOT NULL,
  extra TEXT NOT NULL DEFAULT '', now INTEGER NOT NULL DEFAULT 0, created_ts INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS queued_task ON queued (task_id, id);
-- the files and images attached to a task's own prompt when it was made, kept as a waiting message keeps its own
-- (`extra`): they go with the prompt whenever an agent is told the task's text in a new conversation
CREATE TABLE IF NOT EXISTS task_attachments (task_id INTEGER PRIMARY KEY, extra TEXT NOT NULL);
-- the files a person attached to an item, kept for its later turns until it ends (`engine/composer/item_files.rs`): the
-- `name` each has in the work copy's folder, its bytes as base64, the conversations that were told of it, each between
-- two spaces, and whether the person was told that it could not be put back
CREATE TABLE IF NOT EXISTS item_files (task_id INTEGER NOT NULL, name TEXT NOT NULL, data TEXT NOT NULL,
  told TEXT NOT NULL DEFAULT ' ', said INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (task_id, name));
CREATE TABLE IF NOT EXISTS workflow_versions (sha TEXT PRIMARY KEY, workflow TEXT NOT NULL, text TEXT NOT NULL,
  parsed TEXT NOT NULL, created_ts INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS workflow_files (org TEXT NOT NULL, id TEXT NOT NULL, sha TEXT NOT NULL, seen_ts INTEGER NOT NULL,
  PRIMARY KEY (org, id));
CREATE TABLE IF NOT EXISTS mcp_changes (id TEXT PRIMARY KEY, ts INTEGER NOT NULL);
-- what each service whose tools the person added says of them, and their choice for each (`engine/services/`)
CREATE TABLE IF NOT EXISTS service_tools (server TEXT NOT NULL, tool TEXT NOT NULL, url TEXT NOT NULL, print TEXT NOT NULL,
  said TEXT NOT NULL, was TEXT NOT NULL DEFAULT '', choice TEXT NOT NULL DEFAULT 'ask', gone INTEGER NOT NULL DEFAULT 0,
  ts INTEGER NOT NULL, PRIMARY KEY (server, tool));
CREATE TABLE IF NOT EXISTS service_looks (server TEXT PRIMARY KEY, url TEXT NOT NULL, ts INTEGER NOT NULL,
  problem TEXT NOT NULL, details TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS hook_seen (hook TEXT NOT NULL, msg_id TEXT NOT NULL, expires INTEGER NOT NULL,
  task_id INTEGER NOT NULL, PRIMARY KEY (hook, msg_id));
CREATE TABLE IF NOT EXISTS workflow_prompts (sha TEXT PRIMARY KEY, org TEXT NOT NULL, path TEXT NOT NULL, text TEXT NOT NULL,
  created_ts INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS workflow_kept (task_id INTEGER NOT NULL, kind TEXT NOT NULL, data TEXT NOT NULL, ts INTEGER NOT NULL,
  PRIMARY KEY (task_id, kind));
CREATE TABLE IF NOT EXISTS meter (turn_id INTEGER PRIMARY KEY, started_ts INTEGER NOT NULL, ended_ts INTEGER NOT NULL DEFAULT 0,
  state TEXT NOT NULL DEFAULT 'running', task_id INTEGER NOT NULL, project_id INTEGER NOT NULL DEFAULT 0,
  org TEXT NOT NULL DEFAULT '', account TEXT NOT NULL DEFAULT '', kind TEXT NOT NULL DEFAULT '',
  workflow TEXT NOT NULL DEFAULT '', step TEXT NOT NULL DEFAULT '', by TEXT NOT NULL DEFAULT '', model TEXT NOT NULL DEFAULT '',
  input_tokens INTEGER, output_tokens INTEGER, cache_read_tokens INTEGER, cache_write_tokens INTEGER, cost_usd REAL,
  no_cost TEXT NOT NULL DEFAULT '', no_tokens TEXT NOT NULL DEFAULT '');
CREATE INDEX IF NOT EXISTS meter_started ON meter (started_ts);
CREATE TABLE IF NOT EXISTS searches (id INTEGER PRIMARY KEY, started_ts INTEGER NOT NULL, ended_ts INTEGER NOT NULL DEFAULT 0,
  state TEXT NOT NULL DEFAULT 'running', task_id INTEGER NOT NULL, project_id INTEGER NOT NULL, org TEXT NOT NULL,
  account TEXT NOT NULL, workflow TEXT NOT NULL, model TEXT NOT NULL DEFAULT '',
  input_tokens INTEGER, output_tokens INTEGER, cache_read_tokens INTEGER, cache_write_tokens INTEGER, cost_usd REAL,
  no_cost TEXT NOT NULL DEFAULT '', no_tokens TEXT NOT NULL DEFAULT '');
CREATE INDEX IF NOT EXISTS searches_started ON searches (started_ts);
CREATE TABLE IF NOT EXISTS budget_marks (budget TEXT NOT NULL, period_start INTEGER NOT NULL, kind TEXT NOT NULL,
  key TEXT NOT NULL DEFAULT '', ts INTEGER NOT NULL, PRIMARY KEY (budget, period_start, kind, key));
CREATE TABLE IF NOT EXISTS budget_allowed (id INTEGER PRIMARY KEY, budget TEXT NOT NULL, period_start INTEGER NOT NULL,
  item INTEGER NOT NULL DEFAULT 0, turns INTEGER NOT NULL, used INTEGER NOT NULL DEFAULT 0, ts INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS account_rest (account TEXT PRIMARY KEY, until INTEGER NOT NULL, kind TEXT NOT NULL,
  since INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS account_use (account TEXT NOT NULL, name TEXT NOT NULL, model TEXT NOT NULL,
  used REAL NOT NULL, resets INTEGER NOT NULL, seen INTEGER NOT NULL, PRIMARY KEY (account, name));
CREATE TABLE IF NOT EXISTS resume_after_limit (session_id INTEGER PRIMARY KEY, task_id INTEGER NOT NULL,
  at INTEGER NOT NULL, since INTEGER NOT NULL, prompt TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS turn_line (task_id INTEGER PRIMARY KEY, session_id INTEGER NOT NULL, pos INTEGER NOT NULL,
  since INTEGER NOT NULL, how TEXT NOT NULL, account TEXT NOT NULL, read_only INTEGER NOT NULL,
  now INTEGER NOT NULL DEFAULT 0, queued INTEGER NOT NULL DEFAULT 0, prompt TEXT NOT NULL, preface TEXT NOT NULL,
  request TEXT NOT NULL, by TEXT NOT NULL, principal TEXT NOT NULL, extra TEXT NOT NULL, again TEXT NOT NULL,
  chain INTEGER NOT NULL, hop INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS turn_behind (id INTEGER PRIMARY KEY, task_id INTEGER NOT NULL, stopped INTEGER NOT NULL,
  step TEXT NOT NULL, turn TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS turn_behind_task ON turn_behind (task_id);
CREATE TABLE IF NOT EXISTS agent_pauses (org TEXT NOT NULL, agent TEXT NOT NULL, life INTEGER NOT NULL,
  name TEXT NOT NULL, since INTEGER NOT NULL, person_id TEXT NOT NULL, PRIMARY KEY (org, agent, life));
CREATE TABLE IF NOT EXISTS finish_line (task_id INTEGER PRIMARY KEY, project_id INTEGER NOT NULL, pos INTEGER NOT NULL,
  since INTEGER NOT NULL, run INTEGER NOT NULL, state TEXT NOT NULL, seen TEXT NOT NULL,
  choices TEXT NOT NULL DEFAULT '', checked INTEGER NOT NULL DEFAULT 0, tip TEXT NOT NULL DEFAULT '',
  still TEXT NOT NULL DEFAULT '', unread INTEGER NOT NULL DEFAULT 0, why TEXT NOT NULL DEFAULT '',
  kind TEXT NOT NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS finish_command (run TEXT PRIMARY KEY, project_id INTEGER NOT NULL, kind TEXT NOT NULL,
  tasks TEXT NOT NULL, state TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS finish_half (project_id INTEGER PRIMARY KEY, task_id INTEGER NOT NULL, seen TEXT NOT NULL,
  was TEXT NOT NULL, tip TEXT NOT NULL, files TEXT NOT NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS pull_requests (task_id INTEGER PRIMARY KEY, project_id INTEGER NOT NULL, state TEXT NOT NULL,
  repo TEXT NOT NULL, base TEXT NOT NULL, branch TEXT NOT NULL, number INTEGER NOT NULL DEFAULT 0,
  url TEXT NOT NULL DEFAULT '', seen TEXT NOT NULL, sent TEXT NOT NULL, there TEXT NOT NULL DEFAULT '',
  earlier TEXT NOT NULL DEFAULT '[]', way TEXT NOT NULL DEFAULT '', why TEXT NOT NULL DEFAULT '',
  ended_by TEXT NOT NULL DEFAULT '',
  merged_as TEXT NOT NULL DEFAULT '', unread INTEGER NOT NULL DEFAULT 0, landed INTEGER NOT NULL DEFAULT 0,
  since INTEGER NOT NULL, person_id TEXT NOT NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS pull_texts (task_id INTEGER PRIMARY KEY, title TEXT NOT NULL, text TEXT NOT NULL,
  by TEXT NOT NULL, turn_id INTEGER NOT NULL DEFAULT 0, ts INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS agent_offers (agent TEXT NOT NULL, program TEXT NOT NULL, args TEXT NOT NULL,
  report TEXT NOT NULL, ts INTEGER NOT NULL, PRIMARY KEY (agent, program, args));
CREATE TABLE IF NOT EXISTS links (id INTEGER PRIMARY KEY, from_task INTEGER NOT NULL, to_task INTEGER NOT NULL,
  kind TEXT NOT NULL, by TEXT NOT NULL, ts INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS links_from ON links (from_task);
CREATE INDEX IF NOT EXISTS links_to ON links (to_task);
-- a task begun from an earlier message of another (`engine/begun_from.rs`): that task and message, the turn the message
-- went into, where the turn began in the conversation (the event of its prompt), the commit it began at, and the name of
-- the conversation the new task's agent went on in a copy of, empty where it did not; and whether an agent was told so
CREATE TABLE IF NOT EXISTS begun_from (task_id INTEGER PRIMARY KEY, from_task INTEGER NOT NULL, message INTEGER NOT NULL,
  turn_id INTEGER NOT NULL, before INTEGER NOT NULL, commit_sha TEXT NOT NULL, conversation TEXT NOT NULL DEFAULT '',
  told INTEGER NOT NULL DEFAULT 0);
-- a task whose change is counted from `parted`, a commit it has in common with a finished task, instead of from `was`
-- (`engine/begun_from.rs`): `went_in` is the commit that brought what both have into the project, empty once that was undone
CREATE TABLE IF NOT EXISTS common_work (task_id INTEGER NOT NULL, parted TEXT NOT NULL, was TEXT NOT NULL,
  went_in TEXT NOT NULL, PRIMARY KEY (task_id, parted));
-- where a conversation that can be continued in a copy stood as a turn began (`engine/from_message.rs`): the account it is
-- kept by, the named agent it is held with, its name, how many bytes its file had, and its total (`sessions.agent_cost`)
CREATE TABLE IF NOT EXISTS cut_points (turn_id INTEGER PRIMARY KEY, account TEXT NOT NULL, named_agent TEXT NOT NULL,
  conversation TEXT NOT NULL, length INTEGER NOT NULL, total TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS same_files (task INTEGER NOT NULL, other INTEGER NOT NULL, path TEXT NOT NULL,
  told INTEGER NOT NULL DEFAULT 0, ts INTEGER NOT NULL, PRIMARY KEY (task, other, path)) WITHOUT ROWID;
-- the files the person does not want to hear of that finished tasks keep clashing in (`engine/clashing_files.rs`)
CREATE TABLE IF NOT EXISTS clash_quiet (project_id INTEGER NOT NULL, path TEXT NOT NULL, ts INTEGER NOT NULL,
  PRIMARY KEY (project_id, path)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS requests (id INTEGER PRIMARY KEY, from_task INTEGER NOT NULL, to_task INTEGER NOT NULL,
  from_goal TEXT NOT NULL DEFAULT '', to_goal TEXT NOT NULL, org TEXT NOT NULL, wait INTEGER NOT NULL DEFAULT 1,
  state TEXT NOT NULL, outcome TEXT NOT NULL DEFAULT '', answer TEXT NOT NULL DEFAULT '', ts INTEGER NOT NULL,
  answered_ts INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS requests_to ON requests (to_task);
CREATE TABLE IF NOT EXISTS proposals (id INTEGER PRIMARY KEY, from_task INTEGER NOT NULL, from_turn INTEGER NOT NULL,
  project_id INTEGER NOT NULL, project_named TEXT NOT NULL, title TEXT NOT NULL, prompt TEXT NOT NULL,
  state TEXT NOT NULL DEFAULT 'open', task_made INTEGER NOT NULL DEFAULT 0, ts INTEGER NOT NULL,
  decided_ts INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS shares (id INTEGER PRIMARY KEY, project_id INTEGER NOT NULL, task_id INTEGER NOT NULL DEFAULT 0,
  scope TEXT NOT NULL DEFAULT 'task', folder TEXT NOT NULL DEFAULT '', name TEXT NOT NULL DEFAULT '',
  what TEXT NOT NULL DEFAULT '', why TEXT NOT NULL DEFAULT '', guess TEXT NOT NULL DEFAULT '', state TEXT NOT NULL,
  by TEXT NOT NULL, from_turn INTEGER NOT NULL DEFAULT 0, ts INTEGER NOT NULL, decided_ts INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS shares_project ON shares (project_id);
CREATE TABLE IF NOT EXISTS project_files (project_id INTEGER NOT NULL, name TEXT NOT NULL, bytes INTEGER NOT NULL,
  sha256 TEXT NOT NULL, by TEXT NOT NULL, task_id INTEGER NOT NULL DEFAULT 0, text INTEGER NOT NULL DEFAULT 0,
  ts INTEGER NOT NULL, PRIMARY KEY (project_id, name));
-- where the notes of a project's memory came from, and what came into a task from outside (`engine/note_origins.rs`)
CREATE TABLE IF NOT EXISTS memory_notes (project_id INTEGER NOT NULL, name TEXT NOT NULL, sha256 TEXT NOT NULL,
  by TEXT NOT NULL, task_id INTEGER NOT NULL DEFAULT 0, person_id TEXT NOT NULL DEFAULT '', ts INTEGER NOT NULL,
  confirmed_ts INTEGER NOT NULL DEFAULT 0, outside TEXT NOT NULL DEFAULT '{}', PRIMARY KEY (project_id, name));
CREATE TABLE IF NOT EXISTS outside_text (task_id INTEGER NOT NULL, kind TEXT NOT NULL, place TEXT NOT NULL,
  ts INTEGER NOT NULL, PRIMARY KEY (task_id, kind, place));
CREATE TABLE IF NOT EXISTS drivers (name TEXT PRIMARY KEY, seen_ts INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS same_work (base TEXT NOT NULL, head TEXT NOT NULL, same INTEGER NOT NULL,
  PRIMARY KEY (base, head)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS suggestions (id INTEGER PRIMARY KEY, kind TEXT NOT NULL, org TEXT NOT NULL,
  agent TEXT NOT NULL, life INTEGER NOT NULL, by_agent TEXT NOT NULL, action TEXT NOT NULL, note TEXT NOT NULL,
  was TEXT NOT NULL, text TEXT NOT NULL, why TEXT NOT NULL, happened TEXT NOT NULL, based_on TEXT NOT NULL,
  same TEXT NOT NULL, from_task INTEGER NOT NULL, from_turn INTEGER NOT NULL, state TEXT NOT NULL DEFAULT 'open',
  ts INTEGER NOT NULL, decided_ts INTEGER NOT NULL DEFAULT 0, person_id TEXT NOT NULL DEFAULT '');
CREATE INDEX IF NOT EXISTS suggestions_state ON suggestions (state, id);
CREATE INDEX IF NOT EXISTS suggestions_agent ON suggestions (org, agent, life, id);
CREATE INDEX IF NOT EXISTS suggestions_turn ON suggestions (from_turn);
CREATE TABLE IF NOT EXISTS note_changes (id INTEGER PRIMARY KEY, org TEXT NOT NULL, agent TEXT NOT NULL,
  life INTEGER NOT NULL, note TEXT NOT NULL, was TEXT, is_now TEXT, how TEXT NOT NULL, suggestion INTEGER NOT NULL,
  ts INTEGER NOT NULL, detail TEXT NOT NULL DEFAULT '', done INTEGER NOT NULL DEFAULT 0, mark TEXT NOT NULL DEFAULT '',
  person_id TEXT NOT NULL DEFAULT '');
CREATE INDEX IF NOT EXISTS note_changes_agent ON note_changes (org, agent, life, id);
CREATE TABLE IF NOT EXISTS crossings (id INTEGER PRIMARY KEY, from_task INTEGER NOT NULL, from_turn INTEGER NOT NULL,
  from_actor TEXT NOT NULL, from_name TEXT NOT NULL, project_named TEXT NOT NULL, text TEXT NOT NULL,
  needs_reply INTEGER NOT NULL, reply_to INTEGER NOT NULL, chain INTEGER NOT NULL, hop INTEGER NOT NULL,
  state TEXT NOT NULL DEFAULT 'open', message INTEGER NOT NULL DEFAULT 0, told_turn INTEGER NOT NULL DEFAULT 0,
  ts INTEGER NOT NULL, decided_ts INTEGER NOT NULL DEFAULT 0, person_id TEXT NOT NULL DEFAULT '',
  from_project INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS crossings_state ON crossings (state, id);
CREATE INDEX IF NOT EXISTS crossings_from ON crossings (from_task, state);
CREATE INDEX IF NOT EXISTS crossings_turn ON crossings (from_turn);
CREATE TABLE IF NOT EXISTS directions (id INTEGER PRIMARY KEY, from_project INTEGER NOT NULL, to_project INTEGER NOT NULL,
  org TEXT NOT NULL, crossing INTEGER NOT NULL, ts INTEGER NOT NULL, person_id TEXT NOT NULL DEFAULT '',
  ended_ts INTEGER NOT NULL DEFAULT 0, ended TEXT NOT NULL DEFAULT '');
CREATE UNIQUE INDEX IF NOT EXISTS directions_one ON directions (from_project, to_project) WHERE ended_ts = 0;
";

/// Rows of `turns` or `sessions` as a reader gets them: a cost that was never reported is `null`, not 0. The
/// column itself cannot hold NULL (it is older than this rule), so the reason beside it (`no_cost`) says it. So does
/// the state of a turn that was cut, which had no reason before cut turns were counted, and of one that still runs and
/// of which nothing is counted yet.
pub fn unknown_costs(mut rows: Vec<Value>) -> Vec<Value> {
    for r in rows.iter_mut() {
        let turn = r.get("session_id").is_some();
        let none = r["no_cost"].as_str().is_some_and(|w| !w.is_empty())
            || turn && matches!(r["state"].as_str(), Some("running" | "interrupted"));
        if none && r["cost_usd"].as_f64().unwrap_or(0.0) == 0.0 {
            r["cost_usd"] = Value::Null;
        }
    }
    rows
}

fn err(e: rusqlite::Error) -> String {
    format!("database: {e}")
}

/// One change of the database that an earlier Workroom would not understand (a table taken apart, a column that means
/// something else), made in the transaction it is given.
pub(crate) type Step = fn(&Connection) -> Result<(), String>;

/// These changes, oldest first: the step at place N brings a database of version N to version N + 1. The database keeps
/// its version in SQLite's `user_version`, 0 in every database from before it was kept.
///
/// A new table, or a new column with a default, is no step: it goes in [`SCHEMA`] or in [`missing_columns`], which are gone
/// through at every start whatever the version, and an earlier Workroom goes on working beside it. A step is added at
/// the end, never changed or taken out once it was in a Workroom that somebody ran.
const STEPS: &[Step] = &[
    // The first number: a database of any age is brought here by what is missing in it alone.
    |_| Ok(()),
    // A project's folder is a row of its own.
    folders::apart,
];

/// Of several attempts at one piece of work (`db/tries.rs`) only one ever goes into the project. The engine sees to that and
/// says it in plain words (`Engine::not_an_attempt`); this is the last stop behind it, and it is here for an earlier
/// Workroom, which a person can go back to: that one knows no attempts and takes them for ordinary tasks, but every
/// Finish of it writes a row here first, and what the database refuses it cannot do. It can finish one attempt of each
/// piece of work, since it has no other way to choose, and shows these words for a second one. A choice made before holds
/// there too. What a person merges by hand, outside any Workroom, nothing here sees.
///
/// Of a trial (`trials`) none ever does. That has triggers of its own, since a database may have the first one already: no
/// Finish of either attempt, and no choice of one to keep, which an earlier Workroom that knows attempts would offer.
const ONE_FINISH: &str = "
CREATE TRIGGER IF NOT EXISTS trials_never_finish BEFORE INSERT ON finish_line
WHEN EXISTS (SELECT 1 FROM attempts a JOIN trials r ON r.try_id = a.try_id WHERE a.task_id = NEW.task_id)
BEGIN SELECT RAISE(ABORT, 'this task was made to try a suggestion, and nothing of it goes into the project'); END;
CREATE TRIGGER IF NOT EXISTS trials_never_kept BEFORE UPDATE OF state ON tries
WHEN NEW.state = 'kept' AND EXISTS (SELECT 1 FROM trials r WHERE r.try_id = NEW.id)
BEGIN SELECT RAISE(ABORT, 'these tasks were made to try a suggestion, and none of them is kept'); END;
CREATE TRIGGER IF NOT EXISTS attempts_one_finish BEFORE INSERT ON finish_line
WHEN EXISTS (SELECT 1 FROM attempts a JOIN tries t ON t.id = a.try_id WHERE a.task_id = NEW.task_id AND (
  t.state = 'none' OR (t.state = 'kept' AND t.kept_task != a.task_id)
  OR EXISTS (SELECT 1 FROM attempts b JOIN tasks k ON k.id = b.task_id LEFT JOIN finish_line f ON f.task_id = b.task_id
    WHERE b.try_id = a.try_id AND b.task_id != a.task_id
      AND (k.state = 'merged' OR k.merge_sha != '' OR f.state != 'left'))))
BEGIN SELECT RAISE(ABORT, 'another attempt at this work was chosen or finished already, and only one can be'); END;";

/// The database version this program knows.
pub const VERSION: i64 = STEPS.len() as i64;

/// Why the database is not opened.
#[derive(Debug, PartialEq)]
pub enum Trouble {
    /// A newer Workroom changed it: its version. Nothing was changed.
    Newer(i64),
    /// There is no room for the copy that is made before a change. Nothing was changed.
    NoRoom(String),
    /// Another program wrote to it while it was copied, so the copy is not what would be changed. Nothing was changed.
    Meanwhile,
    /// Anything else, in words.
    Other(String),
}

impl From<String> for Trouble {
    fn from(why: String) -> Trouble {
        Trouble::Other(why)
    }
}

/// The version of an open database.
pub fn version(conn: &Connection) -> Result<i64, String> {
    conn.query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(err)
}

/// What tells whether anything in the database was changed on this connection: its tables, its rows, its version.
fn mark(conn: &Connection) -> Result<(i64, u64, i64), String> {
    let tables = conn
        .query_row("PRAGMA schema_version", [], |r| r.get(0))
        .map_err(err)?;
    Ok((tables, conn.total_changes(), version(conn)?))
}

/// A number that changes when another connection changes the database.
fn others(conn: &Connection) -> Result<i64, String> {
    conn.query_row("PRAGMA data_version", [], |r| r.get(0))
        .map_err(err)
}

/// The tables that any start makes where they are missing, whatever the database's version: each name with the words
/// that make it. One of them can be made beforehand in a database of any age. (A table that a [`Step`] makes is none.)
pub fn made_when_missing() -> Result<Vec<(String, String)>, String> {
    let conn = Connection::open_in_memory().map_err(err)?;
    bring_up(&conn, &[])?;
    Ok(rows(
        &conn,
        "SELECT name, sql FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
        [],
    )?
    .iter()
    .filter_map(|r| Some((r["name"].as_str()?.into(), r["sql"].as_str()?.into())))
    .collect())
}

/// Bring the database to what this program needs, inside the caller's transaction. Says whether anything was changed.
fn bring_up(conn: &Connection, steps: &[Step]) -> Result<bool, String> {
    let before = mark(conn)?;
    conn.execute_batch(SCHEMA).map_err(err)?;
    missing_columns(conn)?;
    for step in steps.iter().skip(before.2 as usize) {
        step(conn)?;
    }
    tries::bring_up(conn)?;
    together::bring_up(conn)?;
    crate::uid::bring_up(conn)?;
    folders::whole_rows(conn)?;
    if before.2 < steps.len() as i64 {
        conn.pragma_update(None, "user_version", steps.len() as i64)
            .map_err(err)?;
    }
    Ok(mark(conn)? != before)
}

/// Open the database, made when it is not there, as this program needs it.
///
/// When that takes a change, `copy` is called first, with the database as it was and nothing of the change in it; what
/// it gives is handed to `log`, whose words go into `database_log` with the change. The change is made whole or not at
/// all, and not at all when `copy` fails. A database that needs no change, or that holds nothing yet, is not copied. One
/// that a newer Workroom changed is not opened.
pub fn open_with<T>(
    path: &Path,
    copy: impl FnOnce(&Connection, i64) -> Result<T, Trouble>,
    log: impl FnOnce(&T) -> Value,
) -> Result<Connection, Trouble> {
    open_by(STEPS, path, copy, log)
}

pub(crate) fn open_by<T>(
    steps: &[Step],
    path: &Path,
    copy: impl FnOnce(&Connection, i64) -> Result<T, Trouble>,
    log: impl FnOnce(&T) -> Value,
) -> Result<Connection, Trouble> {
    crate::paths::in_a_unit_test(path);
    let mut conn = Connection::open(path).map_err(err)?;
    conn.set_prepared_statement_cache_capacity(STATEMENTS_KEPT);
    store::giving_way::wait_politely(&mut conn).map_err(err)?;
    let from = version(&conn)?;
    if from > steps.len() as i64 {
        return Err(Trouble::Newer(from));
    }
    conn.pragma_update(None, "journal_mode", "WAL")
        .map_err(err)?;
    {
        // Tried first: what needs no change is known only by going through it, and a copy of all there is takes a while.
        let tx = write_tx(&conn)?;
        let empty = one(
            &tx,
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'projects'",
            [],
        )?
        .is_none();
        let changed = bring_up(&tx, steps)?;
        if !changed || empty {
            tx.commit().map_err(err)?;
            return Ok(conn);
        }
        tx.rollback().map_err(err)?;
    }
    let was = others(&conn)?;
    let copied = copy(&conn, from)?;
    let tx = write_tx(&conn)?;
    if others(&tx)? != was {
        return Err(Trouble::Meanwhile);
    }
    bring_up(&tx, steps)?;
    #[cfg(debug_assertions)]
    if std::env::var_os("WORKROOM_TEST_STOP_IN_CHANGE").is_some() {
        std::process::abort();
    }
    let mut detail = log(&copied);
    detail["from"] = json!(from);
    detail["to"] = json!(steps.len());
    exec(
        &tx,
        "INSERT INTO database_log (actor, action, detail) VALUES ('workroom', 'database.change', ?1)",
        [detail.to_string()],
    )?;
    tx.commit().map_err(err)?;
    Ok(conn)
}

/// The database as this program needs it, with no copy made: for tests, whose data is nobody's.
#[cfg(test)]
pub fn open(path: &Path) -> Result<Connection, String> {
    open_with(path, |_, _| Ok(()), |()| json!({})).map_err(|e| format!("{e:?}"))
}

/// An open database whose data is there already, for a command that only reads it: nothing is made or changed, also when
/// this program would change it at its next start.
pub fn open_to_read(path: &Path) -> Result<Connection, Trouble> {
    let flags =
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
    crate::paths::in_a_unit_test(path);
    let conn = Connection::open_with_flags(path, flags).map_err(err)?;
    conn.busy_timeout(store::giving_way::WAIT).map_err(err)?;
    match version(&conn)? {
        v if v > VERSION => Err(Trouble::Newer(v)),
        _ => Ok(conn),
    }
}

/// For a command that writes one entry beside Workroom: an error when the database is a newer Workroom's.
pub fn refuse_newer(path: &Path) -> Result<(), String> {
    match path.exists().then(|| open_to_read(path)) {
        Some(Err(Trouble::Newer(v))) => Err(format!(
            "a newer Workroom has changed the database (it is version {v}, this one knows {VERSION}): use that Workroom's own `workroom`. Nothing was written."
        )),
        // Anything else is said by whoever opens it to write.
        _ => Ok(()),
    }
}

/// A transaction that takes the write lock when it begins, waiting for it as long as the busy timeout allows. Use it
/// for any transaction that reads and then writes: in a deferred one (`unchecked_transaction`) the first write after
/// a read is refused with "database is locked", without waiting, when another connection wrote in between.
pub fn write_tx(conn: &Connection) -> Result<rusqlite::Transaction<'_>, String> {
    rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)
        .map_err(err)
}

/// All but [`SCHEMA`] in a transaction of its own, for a test that made its tables itself.
#[cfg(test)]
pub fn migrate(conn: &Connection) -> Result<(), String> {
    let tx = write_tx(conn)?;
    missing_columns(&tx)?;
    folders::apart(&tx)?;
    crate::uid::bring_up(&tx)?;
    folders::whole_rows(&tx)?;
    tx.commit().map_err(err)
}

/// Columns that came after the first build. A database made by an earlier build gets them added. One of `projects` that
/// `folders::COLUMNS` names is added to the folder where that has a row of its own.
fn missing_columns(tx: &Connection) -> Result<(), String> {
    // What `crate::track` keeps; made after the columns of `meter` are there. `agent_versions` is ordered by its id:
    // the live ones count up from 1, and what the record tells of the time before lies below 0. A mark's id is that of
    // the event it was read from; below 0 it is a task with turns from before the meter.
    const TRACK: &str = "
CREATE TABLE IF NOT EXISTS agent_versions (id INTEGER PRIMARY KEY, org TEXT NOT NULL, agent TEXT NOT NULL,
  life INTEGER NOT NULL, how TEXT NOT NULL, said TEXT NOT NULL, name TEXT NOT NULL, ts INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS agent_versions_of ON agent_versions (org, agent, id);
CREATE TABLE IF NOT EXISTS work_marks (id INTEGER PRIMARY KEY, task_id INTEGER NOT NULL, turn_id INTEGER NOT NULL,
  ts INTEGER NOT NULL, kind TEXT NOT NULL, by TEXT NOT NULL DEFAULT '', step TEXT NOT NULL DEFAULT '',
  word TEXT NOT NULL DEFAULT '', head TEXT NOT NULL DEFAULT '');
CREATE INDEX IF NOT EXISTS work_marks_task ON work_marks (task_id, kind);
CREATE INDEX IF NOT EXISTS meter_task ON meter (task_id, turn_id);
";
    let mut cols_by_table: std::collections::HashMap<&str, std::collections::HashSet<String>> =
        std::collections::HashMap::new();
    let mut has_col =
        |tx: &Connection, table: &'static str, column: &str| -> Result<bool, String> {
            let cols = match cols_by_table.entry(table) {
                std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::hash_map::Entry::Vacant(e) => {
                    let names = rows(tx, &format!("PRAGMA table_info({table})"), [])?
                        .into_iter()
                        .filter_map(|r| r["name"].as_str().map(str::to_string))
                        .collect();
                    e.insert(names)
                }
            };
            Ok(!cols.insert(column.to_string()))
        };
    for (table, column) in [
        // the commit a reviewer of an earlier version was shown. Nothing writes it now; kept so that a database
        // of any age has the same columns
        ("sessions", "reviewed_head"),
        // why the last attempt to bring this session's work out of its sandbox failed, if it did
        ("sessions", "work_pending"),
        // the digest of the project's note on its work (`engine/setup.rs`) last sent to this session's conversation:
        // a conversation that goes on is sent the note again when it changed (`engine/acp.rs`)
        ("sessions", "told_work"),
        // the commit the task's branch is at, as Workroom last left it
        ("tasks", "head_sha"),
        // the command Workroom runs to check a task's work, set by the person; empty is none
        ("projects", "check_command"),
        // folders the check carries in from the task's worktree (ignored ones, such as installed packages), by commas
        ("projects", "check_carry"),
        // a command the check runs first (an install, a build): when it fails the work was not checked
        ("projects", "check_prepare"),
        // when the check runs by itself: empty or `turn`, after each turn that moved the task's commit; `asked`, only
        // when the person asks for it; `finish`, when the work is finished, with the quick check after each turn
        ("projects", "check_when"),
        // how many times in a row Workroom sends a failed check back to the agent by itself: empty is 2, 0 never
        // (`engine/check_fix.rs`)
        ("projects", "check_fix"),
        // what the check may use besides its files, by commas: `nested` (sandboxes of its own), `browsers` (the
        // machine's Playwright browsers, read-only); empty is neither
        ("projects", "check_needs"),
        // where the check runs: empty on this machine, `github` in the project's own CI on GitHub
        // (`engine/check_ci.rs`)
        ("projects", "check_ci"),
        // what a check in the project's CI does about a failure that names no file the commit changes: empty takes
        // it as the check's failure, `once` has the CI run what failed once more first (`engine/check_ci.rs`)
        ("projects", "check_ci_again"),
        // how GitHub refused the last ask to do so because the sign-in lacks a right, as JSON: for `gh`'s and for `git`'s
        // the `ts` and `why`, or `{}` once the person has turned the setting off since; one whose last ask GitHub took, or
        // that made none, is not in it, and it is empty with neither
        ("projects", "check_ci_refused"),
        // a command of the person's that looks at what a task changed, for its agent while it works; never the
        // project's check; empty is none (`engine/quick_check.rs`)
        ("projects", "quick_check"),
        // the sentences the person asked a quick check from, the task that makes it, what its trial gave and their yes,
        // as JSON; empty until they ask for one (`engine/own_words.rs`)
        ("projects", "own_words"),
        // a command of the person's that builds the project; Workroom runs it on each new commit of the base branch, and
        // a task's own test runs start from what it made; empty is none (`engine/ready.rs`)
        ("projects", "ready_build"),
        // how the last of those builds went, as JSON; empty is none yet
        ("projects", "ready_said"),
        // a command of the person's that Workroom runs in the project folder, outside the sandbox, after a task of the
        // project is finished (merged); empty is none
        ("projects", "after_finish"),
        // whether the next task's work waits for that command's end: empty is yes, `no` is not (`engine/after_finish.rs`)
        ("projects", "after_finish_waits"),
        // a second such command, run once for all the tasks that were finished together; empty is none. And how many
        // minutes the first of them waits for the others at most; empty is the default (`engine/finish_command.rs`)
        ("projects", "after_group"),
        ("projects", "after_group_wait"),
        // whether what is finished meanwhile waits for that command's end: empty is yes, `no` is not
        ("projects", "after_group_waits"),
        // whether finished work that its agent combined with newer work goes in by itself (`goes_in`) or is shown to the
        // person first; empty is shown (`engine/finish_combine.rs`)
        ("projects", "after_combine"),
        // how finished work goes in: straight into the project here (empty), or through a pull request online that
        // somebody merges there (`pull_request`, `engine/finish_pull.rs`)
        ("projects", "finish_by"),
        // who merges that pull request: somebody (empty), or GitHub by itself once the repository's rules are met (`rules`,
        // `engine/pull_rules.rs`)
        ("projects", "finish_merge"),
        // the files and folders that a person merges even then, one a line (`engine/pull_files.rs`)
        ("projects", "finish_hold"),
        // whose sign-in GitHub is asked with about them: the one of `gh` (empty), or the one git uses for the repository
        // (`git`, `engine/pull_key.rs`)
        ("projects", "finish_key"),
        // a command of the person's that Workroom runs on a task's work copy, in a sandbox of its own, before the agent
        // starts in a new sandbox (an install of the project's packages); empty is none (`engine/setup.rs`)
        ("projects", "task_setup"),
        // the files and folders a command writes (a built page, a lock file), one a line, and that command of the
        // person's: Workroom runs it, in a sandbox of its own, when a task and the base both changed any of them
        // (`engine/made.rs`); both empty is none
        ("projects", "made_files"),
        ("projects", "made_command"),
        // the person's standing instructions for every agent that works on the project, written on the page; empty is
        // none (`engine/instructions.rs`)
        ("projects", "instructions"),
        // what the project is for, in one line of the person's (its goal, as a Claude project's is); empty is none
        ("projects", "about"),
        // what a task of the project runs as when it chooses nothing (`engine/project_controls.rs`): the agent, by its
        // word or account id, the model and the thinking level; each empty for none
        ("projects", "task_kind"),
        ("projects", "task_model"),
        ("projects", "task_effort"),
        // the project's coordinator (`engine/leads.rs`): the named agent it runs as (empty: the project's default
        // agent), whether it starts tasks itself (`make`) or only proposes them (`propose`, the default when empty),
        // and what the project looked like when it last looked, as a digest (empty: never)
        ("projects", "lead_agent"),
        ("projects", "lead_may"),
        ("projects", "lead_seen"),
        // what the agent's conversation said it had cost so far, at the end of its last turn; empty is unknown
        ("sessions", "agent_cost"),
        // for a command tool: the words a command must start with for an "always allow" to cover it; empty is all
        ("rules", "prefix"),
        // the kind of agent chosen for the task, by its word; empty is the one its project runs
        ("tasks", "kind"),
        // how hard the agent thinks (an effort or thinking level the agent offers); empty leaves it to the agent
        ("tasks", "effort"),
        // what the task's agent last said it offers (models, thinking levels, modes, slash commands), as JSON
        ("tasks", "agent_report"),
        // the named agent the task was started as, by its file's id; empty is none
        ("tasks", "named_agent"),
        // that named agent's name and instructions as they were when the task was made: what its agent is told
        ("tasks", "agent_name"),
        ("tasks", "agent_notes"),
        // that named agent's notes (`agent_files::notes`), which the person approved, as they were then: what it is told
        ("tasks", "agent_learned"),
        // and its skills (`agent_files::skills`), each name with what it is for, as they were then
        ("tasks", "agent_skills"),
        // what a change of what an agent learned is of (`agent_files::learned::Kind`): empty is a note
        ("note_changes", "kind"),
        // the ids of the tools (MCP servers) that named agent had when the task was made (or when a workflow's step
        // put it on the task), split at commas; empty is none. What each is comes from the settings as they are
        ("tasks", "agent_tools"),
        // what that named agent may do with messages between agents (`messages`: both, send, receive or off) when
        // the task was made or a step put it on the task; empty is both
        ("tasks", "agent_messages"),
        // the organization the task was made in, by its id; empty is the built-in one (a task from before there were)
        ("tasks", "org"),
        // that organization's name and standing notes as they were when the task was made: what its author is told
        ("tasks", "org_name"),
        ("tasks", "org_notes"),
        // the same of the workspace its project was in then (`engine/holds.rs`); empty is none
        ("tasks", "workspace_name"),
        ("tasks", "workspace_notes"),
        // the goal of its organization the task is in, by its file's id (`crate::goals`); empty is none. Its name and
        // notes as they were when the task was put in it: what its agent is told
        ("tasks", "goal"),
        ("tasks", "goal_name"),
        ("tasks", "goal_notes"),
        // the goal of the item's organization a proposal asks, by its id: started, it is a request to that goal
        // (`engine::requests`); empty is none. `wait`: "1" when the item that proposed it waits for its answer
        ("proposals", "goal"),
        ("proposals", "wait"),
        // what a project's coordinator chose for the task it proposes (`engine/lead_choices.rs`), as JSON: the agent,
        // workflow and goal with their names, and the tasks whose summaries go with it; empty is nothing
        ("proposals", "chosen"),
        // what a project is: empty for a person's own, "chats" for the one Workroom keeps for quick chats
        ("projects", "kind"),
        // a plain folder whose history Workroom keeps itself: the repository in Workroom's data folder that keeps it
        // (`worktree::keep_history`); empty for a git repository of the person's own
        ("projects", "history"),
        // the workflow the task is on, by its id, and the SHA-256 of its file as it was when the task was made:
        // the version the task follows, kept in workflow_versions
        ("tasks", "workflow"),
        ("tasks", "workflow_sha"),
        // the step of that workflow the task is in, and how often it has been in each step, as a JSON map
        ("tasks", "step"),
        ("tasks", "visits"),
        // where the task stands in its workflow besides its step, as JSON: whether it waits for the person and why,
        // what the workflow is doing on it now, how many moves the workflow made by itself, and its last actions
        ("tasks", "flow"),
        // the agent the task was made to run as (kind, named agent, model, effort, mode), as JSON, kept the first
        // time a step of its workflow names another: a step that names none runs as this one again
        ("tasks", "own_agent"),
        // the agent program the task's model, thinking level, list and conversation are of (`engine::who_runs`): its
        // kind's word, with the program's path for a kind of the settings' own (`acp:PATH`); empty is not kept yet
        ("tasks", "runs_program"),
        // what made the task when no person and no other item did: `schedule:ORG/WORKFLOW/ID` or `hook:ID`
        ("tasks", "source"),
        // who drives the task when that is not as it was made (`engine::whose_move`): `person` once the person took
        // it up or was given it, `script` or `name:NAME` for whoever uses `workroom task`; empty is as it was made
        ("tasks", "driver"),
        // that its maker gave the task to the person: who, why and when, as JSON; empty when nobody did
        ("tasks", "handed"),
        // that the person put aside what the task waits for: since when, until when and what it was, as JSON
        // (`engine/later.rs`); empty when not
        ("tasks", "later"),
        // that its last Finish did not go in: what kept it out and the commit it was at, as JSON; empty when none did,
        // or the person did something about it since (`Engine::finish_kept_out` in `engine/finish_line.rs`)
        ("tasks", "kept_out"),
        // the team chat an agent's quick chat speaks in, by its id; empty is none (`engine::rooms`)
        ("tasks", "room"),
        // the commit that holds a team chat's files as its last speaker left them (`engine::chat_files`); empty is none
        ("rooms", "head"),
        // who asked for an update from the base while a turn ran (`person`), to be made when that turn ends
        // (`engine::update_waits`); empty is none
        ("tasks", "update_after"),
        // the files a command writes that are still to be written again once the task's agent has combined the others,
        // as JSON (`engine::made`); empty is none
        ("tasks", "made_due"),
        // the files and folders the task is expected to change, as JSON, as its maker named them; empty is none
        // (`engine/same_files.rs`)
        ("tasks", "changes"),
        // the commit the task's branch was at when the turn started, and when it had ended (after the turn's own
        // commit, when it made one): an outcome the turn reports is about the second, and is followed only while
        // the branch is still there
        ("turns", "head_start"),
        ("turns", "head_end"),
        // why the turn has no cost, in words, when its program reported none that Workroom keeps (a model server
        // of the person's own, an agent that names no cost); empty when `cost_usd` is what it reported. For a
        // session: the same, of its last turn without one
        ("turns", "no_cost"),
        ("sessions", "no_cost"),
        // of a turn its account's usage limit cut, to start again (`engine::rest`): what was asked first, without
        // the words that start it again around it, who asked it (the record's actor) and who set that off (the
        // record's principal, empty when nothing did)
        ("resume_after_limit", "request"),
        ("resume_after_limit", "by"),
        ("resume_after_limit", "principal"),
        // why the cut turn starts again: '' for its account's usage limit, `restart` for a restart of Workroom
        // (`engine::recover`), which starts it again at once
        ("resume_after_limit", "why"),
        // of a turn kept until Workroom has restarted (`held`, below): what goes with its prompt, as JSON
        ("resume_after_limit", "extra"),
        // of a turn cut by an end that Workroom knew of (an update, Restart Workroom on the page, its service stopped):
        // why, in words; empty for one a crash or a kill cut, and for one that was not cut (`engine::cuts`)
        ("turns", "cut_why"),
        // of a turn that Workroom ended itself: why, in words, kept before its program is ended; or that a person
        // stopped it in the same moment (`engine::turn`, `end_by_workroom`). Empty for every other turn
        ("turns", "ended_why"),
        // of such a turn: what kind of end that is. `pause`: its agent was paused, and the turn is kept to go on
        // (`engine::agent_stop`); empty for one that failed for it
        ("turns", "ended_kind"),
        // of a turn that waits in line and was under way when its agent was paused: its step of the workflow
        ("turn_line", "step"),
        // of a change of a tool (MCP server): `every` when the tool is, or was before it, one every agent gets, so
        // that the change is every task's (`engine::mcp`); empty when it is only for the named agents that name it
        ("mcp_changes", "who"),
        // of a turn: who started it (the record's actor: `person`, `workroom`, `workflow:ORG/ID`, ...), who set that
        // off (the record's principal, empty when nothing did), and what was asked, without the words a start again
        // put around it: a turn that a restart cuts is started again with these (`engine::recover`)
        ("turns", "by"),
        ("turns", "principal"),
        ("turns", "request"),
    ] {
        let table = match table {
            "projects" if folders::moved(tx, column)? => "folders",
            _ => table,
        };
        if !has_col(tx, table, column)? {
            tx.execute_batch(&format!(
                "ALTER TABLE {table} ADD COLUMN {column} TEXT NOT NULL DEFAULT ''"
            ))
            .map_err(err)?;
            if column == "after_finish_waits" {
                // A command that was set before there was this choice goes on as it did: nothing waits for it until
                // the person says so.
                tx.execute_batch(&format!(
                    "UPDATE {table} SET after_finish_waits = 'no' WHERE after_finish != ''"
                ))
                .map_err(err)?;
            }
        }
    }
    for (table, column, kind) in [
        // where a waiting message stands among its task's: they go lowest first; 0 for one kept before there was
        ("queued", "pos", "INTEGER NOT NULL DEFAULT 0"),
        // 1 for a waiting message that waits because its item's account rested after its usage limit: it goes once
        // the limit has reset, however the item's last turn ended (`engine::rest`)
        ("queued", "rest", "INTEGER NOT NULL DEFAULT 0"),
        // 1 for a waiting message whose task the person took out of the line for room (`engine::turn_line`): it is
        // kept and does not go by itself, until the person sends it or the task's next turn has run
        ("queued", "held", "INTEGER NOT NULL DEFAULT 0"),
        // 1 once a task that waits in line has said what holds it, after a long wait for memory: it says so once
        // (`engine::turn_line`)
        ("turn_line", "still_told", "INTEGER NOT NULL DEFAULT 0"),
        // when a finished task's work went into its project; 0 while it has not (`engine/finish_command.rs`)
        ("finish_line", "went", "INTEGER NOT NULL DEFAULT 0"),
        // how often the line had its agent combine it with newer work (`engine/finish_combine.rs`)
        ("finish_line", "rounds", "INTEGER NOT NULL DEFAULT 0"),
        // 0 for a task that is finished alone. One that changes several projects has more, one more each time it goes in
        // (`db/together.rs`).
        ("finish_line", "parts", "INTEGER NOT NULL DEFAULT 0"),
        // The task's last turn before its agent was asked to combine it.
        ("finish_line", "turn", "INTEGER NOT NULL DEFAULT 0"),
        // of a `blocks` link: 1 while the blocked task is to start by itself once the other is finished
        // (`engine::starts_after`)
        ("links", "starts", "INTEGER NOT NULL DEFAULT 0"),
        // 1 while it is said that two open tasks of the project have changed the same file (`engine/same_files.rs`)
        ("projects", "same_files", "INTEGER NOT NULL DEFAULT 1"),
        // after how many days a note of the project's memory that no person wrote or confirmed may be out of date; 0 for
        // never (`engine/note_origins.rs`)
        ("projects", "memory_days", "INTEGER NOT NULL DEFAULT 90"),
        // the project a check ran for
        ("checks", "project_id", "INTEGER NOT NULL DEFAULT 0"),
        // the project's coordinator: 1 while it is on; its conversation (a quick chat whose `lead_of` is the
        // project), 0 before the first; and how often a day news of the project may start it
        ("projects", "lead_on", "INTEGER NOT NULL DEFAULT 0"),
        ("projects", "lead_task", "INTEGER NOT NULL DEFAULT 0"),
        ("projects", "lead_wakes", "INTEGER NOT NULL DEFAULT 24"),
        // when it last read where all tasks stand (`project_status`); 0 for never
        ("projects", "lead_read_ts", "INTEGER NOT NULL DEFAULT 0"),
        // when the person paused the project, and when they archived it (`engine/project_controls.rs`); 0 when not
        ("projects", "paused_ts", "INTEGER NOT NULL DEFAULT 0"),
        ("projects", "archived_ts", "INTEGER NOT NULL DEFAULT 0"),
        // the project a team chat is about (`engine::room_project`); 0 is none
        ("rooms", "project", "INTEGER NOT NULL DEFAULT 0"),
        // of a quick chat that is a project's coordinator: that project; 0 for every other task
        ("tasks", "lead_of", "INTEGER NOT NULL DEFAULT 0"),
        // the item that made this one by a create_items action of its workflow; 0 for one a person made
        ("tasks", "parent_id", "INTEGER NOT NULL DEFAULT 0"),
        // when whoever drives the task with `workroom task` last named it there; 0 when nobody does so
        ("tasks", "driver_ts", "INTEGER NOT NULL DEFAULT 0"),
        // of a side question (`engine/aside.rs`): the task it is about. Such a row is no task a person sees, and is not in
        // `seen_tasks` ([`SEEN_TASKS`]); 0 for every task
        ("tasks", "side_of", "INTEGER NOT NULL DEFAULT 0"),
        // of a task's part in another project (`engine/task_parts.rs`): the task it belongs to. No task a person sees either
        ("tasks", "part_of", "INTEGER NOT NULL DEFAULT 0"),
        // when the person archived the task (it leaves its project's list in the sidebar, nothing else); 0 when not
        ("tasks", "archived_ts", "INTEGER NOT NULL DEFAULT 0"),
        // 1 when it worked as the person archived it: what ends in that same second ended after (`attempts_row::put_away`)
        ("tasks", "archived_working", "INTEGER NOT NULL DEFAULT 0"),
        // when the task came into the step it is in (`engine/actions/stall.rs` counts a step's `stall_after` from it,
        // or from the last turn's end when that is later); 0 for a task that has not moved since this was kept
        ("tasks", "step_ts", "INTEGER NOT NULL DEFAULT 0"),
        // when an "always allow" for a project lapses (`rules.project_allow_days`, `engine/lapses.rs`); 0 for never
        ("project_rules", "until_ts", "INTEGER NOT NULL DEFAULT 0"),
        // `read_only` 1: nothing of the turn is brought back or committed, also when Workroom stopped while it ran. Its
        // step let the agent only read the work (`access: read`), or, where `tries` is 1 as well, try things in a copy
        // that is thrown away (`access: try`). `tries` without `read_only` says nothing: an older Workroom, which knows
        // only `read_only`, may have left it in a row it wrote again. Read together in `engine/access.rs` alone; the
        // same two are in the line of turns that wait
        ("turns", "read_only", "INTEGER NOT NULL DEFAULT 0"),
        ("turns", "tries", "INTEGER NOT NULL DEFAULT 0"),
        ("turn_line", "tries", "INTEGER NOT NULL DEFAULT 0"),
        // what its agent was told of files with two versions (`engine/combining.rs`, `Told`): 0 nothing, as in every turn
        // from before this was kept, 1 it was asked to combine them, 2 the same ahead of what the turn is for, 3 in
        // short, with a message that is about something else (a person's was 1 until 2026-12-26)
        ("turns", "told_combine", "INTEGER NOT NULL DEFAULT 0"),
        // the turn it goes on with, by its id, and whether it takes its agent from its file anew (`turn_line`, above)
        ("turn_line", "stopped", "INTEGER NOT NULL DEFAULT 0"),
        ("turn_line", "anew", "INTEGER NOT NULL DEFAULT 0"),
        // the chain of messages between agents the cut turn was on and how far along (0 when none), and how often
        // its start again was refused
        ("resume_after_limit", "chain", "INTEGER NOT NULL DEFAULT 0"),
        ("resume_after_limit", "hop", "INTEGER NOT NULL DEFAULT 0"),
        ("resume_after_limit", "tries", "INTEGER NOT NULL DEFAULT 0"),
        // the cut turn itself, which never counts as a turn that went on after it (0 in a row from before)
        (
            "resume_after_limit",
            "cut_turn",
            "INTEGER NOT NULL DEFAULT 0",
        ),
        // 1 for a turn that never ran: it was to start while Workroom waited to restart (`engine::restart`)
        ("resume_after_limit", "held", "INTEGER NOT NULL DEFAULT 0"),
        // who took the turn (`crate::track`): its named agent's id, empty for none and null where nobody knows; which
        // agent of that id, and which version of its file, each 0 when not known; 1 when all of its use was counted
        ("meter", "agent", "TEXT"),
        ("meter", "agent_life", "INTEGER NOT NULL DEFAULT 0"),
        ("meter", "agent_version", "INTEGER NOT NULL DEFAULT 0"),
        ("meter", "whole", "INTEGER NOT NULL DEFAULT 0"),
        // the version of its named agent's file the task runs with, by its id in `agent_versions`; empty is not known
        ("tasks", "agent_file", "TEXT NOT NULL DEFAULT ''"),
        // which person (`crate::people`), by their id; empty where nobody did it, and in what is older than this. Of a
        // task: whose it is, who made it when a person did, and who asked for the update from the base that waits
        ("tasks", "person_id", "TEXT NOT NULL DEFAULT ''"),
        ("tasks", "made_by_id", "TEXT NOT NULL DEFAULT ''"),
        ("tasks", "update_person_id", "TEXT NOT NULL DEFAULT ''"),
        // whose words they are: a message to a task's agent that waits, and a line of a team chat
        ("queued", "person_id", "TEXT NOT NULL DEFAULT ''"),
        ("room_lines", "person_id", "TEXT NOT NULL DEFAULT ''"),
        // for whom an agent wrote it: whose task it is
        ("messages", "person_id", "TEXT NOT NULL DEFAULT ''"),
        // the ask the person allowed that made it, for a message that crossed projects by their yes (`crossings`); 0 for
        // every other
        ("messages", "crossing", "INTEGER NOT NULL DEFAULT 0"),
        // what let it go with nobody asked (`directions`), 0 for none; and why it asks although its direction is allowed
        ("crossings", "direction", "INTEGER NOT NULL DEFAULT 0"),
        ("crossings", "asks_why", "TEXT NOT NULL DEFAULT ''"),
        // who started the turn, or for whom it runs where no person did; kept with one that waits, too
        ("turns", "person_id", "TEXT NOT NULL DEFAULT ''"),
        ("turn_line", "person_id", "TEXT NOT NULL DEFAULT ''"),
        (
            "resume_after_limit",
            "person_id",
            "TEXT NOT NULL DEFAULT ''",
        ),
        // who answered the request, gave the rule, shared the folder or said no to it
        ("permissions", "person_id", "TEXT NOT NULL DEFAULT ''"),
        ("rules", "person_id", "TEXT NOT NULL DEFAULT ''"),
        ("project_rules", "person_id", "TEXT NOT NULL DEFAULT ''"),
        ("shares", "person_id", "TEXT NOT NULL DEFAULT ''"),
        // who linked the two tasks: one that starts by itself after another starts as theirs
        ("links", "person_id", "TEXT NOT NULL DEFAULT ''"),
        // who asked for the check, and who pressed Finish
        ("checks", "person_id", "TEXT NOT NULL DEFAULT ''"),
        ("finish_line", "person_id", "TEXT NOT NULL DEFAULT ''"),
        // where the person was shown that it goes: a repository online, or empty for the project here
        ("finish_line", "goes", "TEXT NOT NULL DEFAULT ''"),
        // what the person had its pull request say, as JSON (`engine/pull_text.rs`)
        ("finish_line", "says", "TEXT NOT NULL DEFAULT ''"),
        // whether GitHub is to merge a pull request by itself, why it does not any more, the commit it was told so for, and
        // when that was said or wanted last (`engine/pull_rules.rs`)
        ("pull_requests", "rules", "TEXT NOT NULL DEFAULT ''"),
        ("pull_requests", "rules_why", "TEXT NOT NULL DEFAULT ''"),
        ("pull_requests", "armed", "TEXT NOT NULL DEFAULT ''"),
        ("pull_requests", "rules_at", "INTEGER NOT NULL DEFAULT 0"),
        // how often it joined GitHub's line for merging again by itself, after GitHub took it out
        ("pull_requests", "again", "INTEGER NOT NULL DEFAULT 0"),
        // what is known of a check that failed there on what was sent, as JSON (`engine/pull_failed.rs`)
        ("pull_requests", "failed", "TEXT NOT NULL DEFAULT ''"),
        // the files that have a person merge it, as they were told at Finish; empty for none, null where an earlier
        // Workroom took the Finish (`engine/pull_files.rs`)
        ("finish_line", "person_merges", "TEXT"),
        ("pull_requests", "person_merges", "TEXT"),
        // what git and the person's push check printed where the push of a Finish failed (`Engine::finish_place`)
        ("finish_line", "printed", "TEXT NOT NULL DEFAULT ''"),
    ] {
        if !has_col(tx, table, column)? {
            tx.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {kind}"))
                .map_err(err)?;
        }
    }
    tx.execute_batch("CREATE INDEX IF NOT EXISTS tasks_parent ON tasks (parent_id);")
        .map_err(err)?;
    seen_tasks(tx)?;
    tx.execute_batch(TRACK).map_err(err)?;
    tx.execute_batch(crate::people::TABLE).map_err(err)?;
    // The table came before the page asked for a name.
    if !has_col(tx, "people", "name_asked_ts")? {
        tx.execute_batch("ALTER TABLE people ADD COLUMN name_asked_ts INTEGER NOT NULL DEFAULT 0")
            .map_err(err)?;
    }
    crate::people::own(tx)?;
    retired_states(tx)?;
    workflows(tx)
}

/// The rows of `tasks` that are tasks a person sees: the one place that says it. Whatever lists, searches, counts or
/// looks for tasks reads this view and not the table, which holds a row for each side question and for each part of a task
/// in another project too. A read of the table that is not of one row by its id is refused by a test, which has the few
/// that need every row and why (`engine/aside_tests.rs`). SQLite reads `*` anew for each connection, so a column added
/// later is in it.
const SEEN_TASKS: &str =
    "CREATE VIEW seen_tasks AS SELECT * FROM tasks WHERE side_of = 0 AND part_of = 0";

/// Make the view, and make it anew where an earlier Workroom made it: that one knew fewer kinds of rows. It leaves this
/// one as it is when a person goes back to it.
fn seen_tasks(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS tasks_side ON tasks (side_of) WHERE side_of != 0;
         CREATE INDEX IF NOT EXISTS tasks_part ON tasks (part_of) WHERE part_of != 0;",
    )
    .map_err(err)?;
    let made = one(
        conn,
        "SELECT sql FROM sqlite_master WHERE type = 'view' AND name = 'seen_tasks'",
        [],
    )?;
    if made.is_some_and(|v| v["sql"] == SEEN_TASKS) {
        return Ok(());
    }
    conn.execute_batch(&format!("DROP VIEW IF EXISTS seen_tasks; {SEEN_TASKS};"))
        .map_err(err)
}

/// Earlier versions ran a review of their own, and a task could be `reviewing` (the review's turn was running) or
/// `reviewed` (it had ended with a verdict). This version has neither state: such a task is work that waits for the
/// person, which is `idle`. Only the state's word changes. The review's session, its turns, its verdict and
/// summary, the task's events and the record's entries stay as they were written.
fn retired_states(conn: &Connection) -> Result<(), String> {
    conn.execute(
        "UPDATE tasks SET state = 'idle' WHERE state IN ('reviewing', 'reviewed')",
        [],
    )
    .map_err(err)?;
    Ok(())
}

/// The built-in workflow is kept as a version like any other, and a task from before workflows is on it, in the
/// step its state gives it (`TaskState::step`), with one visit to each step it has been in for certain.
fn workflows(conn: &Connection) -> Result<(), String> {
    use crate::workflows::{builtin, BUILTIN, BUILTIN_TEXT};
    let sha = ledger::hex::sha256_hex(BUILTIN_TEXT);
    conn.execute(
        "INSERT OR IGNORE INTO workflow_versions (sha, workflow, text, parsed, created_ts) VALUES (?1, ?2, ?3, ?4, ?5)",
        rusqlite::params![
            sha,
            BUILTIN,
            BUILTIN_TEXT,
            builtin().json().to_string(),
            ledger::record::now_ts() as i64
        ],
    )
    .map_err(err)?;
    conn.execute(
        "UPDATE tasks SET workflow = ?1, workflow_sha = ?2, \
           step = CASE state WHEN 'new' THEN 'todo' WHEN 'merged' THEN 'done' WHEN 'done' THEN 'done' WHEN 'discarded' THEN 'stopped' ELSE 'doing' END, \
           visits = CASE WHEN state = 'new' THEN '{\"todo\":1}' WHEN state IN ('merged', 'done') THEN '{\"doing\":1,\"done\":1,\"todo\":1}' \
             WHEN state = 'discarded' THEN '{\"stopped\":1,\"todo\":1}' ELSE '{\"doing\":1,\"todo\":1}' END \
         WHERE workflow = ''",
        rusqlite::params![BUILTIN, sha],
    )
    .map_err(err)?;
    Ok(())
}

#[cfg(test)]
thread_local! {
    /// How many statements this thread has run through this file, for a test that holds how many something takes.
    pub static RUN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn count_one() {
    #[cfg(test)]
    RUN.set(RUN.get() + 1);
}

/// How many statements a connection keeps ready to run again. One answer of the page runs several hundred, of some
/// hundred kinds, and to compile one often takes longer than to run it.
pub(crate) const STATEMENTS_KEPT: usize = 200;

/// Every row of a query, each as an object.
pub fn rows(conn: &Connection, sql: &str, params: impl Params) -> Result<Vec<Value>, String> {
    count_one();
    let mut st = conn.prepare_cached(sql).map_err(err)?;
    let mut found = st.query(params).map_err(err)?;
    let (mut out, mut names) = (Vec::new(), Vec::new());
    while let Some(row) = found.next().map_err(err)? {
        // Only now: a kept statement learns of a column that came since when it is run.
        if names.is_empty() {
            let of: &rusqlite::Statement = row.as_ref();
            names = of.column_names().map(|s| s.to_string()).collect();
        }
        let mut m = Map::new();
        for (i, name) in names.iter().enumerate() {
            let v = match row.get_ref(i).map_err(err)? {
                ValueRef::Null | ValueRef::Blob(_) => Value::Null,
                ValueRef::Integer(n) => json!(n),
                ValueRef::Real(x) => json!(x),
                ValueRef::Text(t) => Value::String(String::from_utf8_lossy(t).into_owned()),
            };
            m.insert(name.clone(), v);
        }
        out.push(Value::Object(m));
    }
    Ok(out)
}

/// The first row of a query, read by `from`, a typed row's `from_row` (`rows.rs`): a column `from` names that the
/// query does not give is an error, not a null.
pub fn typed_one<T>(
    conn: &Connection,
    sql: &str,
    params: impl Params,
    from: impl Fn(&rusqlite::Row) -> rusqlite::Result<T>,
) -> Result<Option<T>, String> {
    count_one();
    let mut st = conn.prepare_cached(sql).map_err(err)?;
    let mut found = st.query(params).map_err(err)?;
    match found.next().map_err(err)? {
        Some(row) => from(row).map(Some).map_err(err),
        None => Ok(None),
    }
}

pub fn one(conn: &Connection, sql: &str, params: impl Params) -> Result<Option<Value>, String> {
    Ok(rows(conn, sql, params)?.into_iter().next())
}

pub fn exec(conn: &Connection, sql: &str, params: impl Params) -> Result<usize, String> {
    count_one();
    conn.execute(sql, params).map_err(err)
}

/// Run an insert and give the new row's id.
pub fn insert(conn: &Connection, sql: &str, params: impl Params) -> Result<i64, String> {
    conn.execute(sql, params).map_err(err)?;
    Ok(conn.last_insert_rowid())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    /// The ways in to the settings, the database and the record say so when a unit test gives them the real folder. In
    /// a process of its own, whose folders are said to be real ones.
    #[cfg(debug_assertions)]
    #[test]
    fn a_unit_test_opens_nothing_of_the_real_workroom() {
        const HOME: &str = "/srv/elsewhere";
        if std::env::var_os("WORKROOM_TEST_AGAIN").is_none() {
            let ran = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--nocapture", "--exact"])
                .arg("db::tests::a_unit_test_opens_nothing_of_the_real_workroom")
                .env_clear()
                .env("HOME", "/srv/pat")
                .env("WORKROOM_HOME", HOME)
                .env("WORKROOM_TEST_AGAIN", "1")
                .output()
                .unwrap();
            let out = String::from_utf8_lossy(&ran.stdout);
            let said = String::from_utf8_lossy(&ran.stderr);
            assert!(ran.status.success(), "{said}");
            assert!(
                out.contains("1 passed"),
                "this test has another name now: {out}"
            );
            return;
        }
        let home = Path::new(HOME);
        let file = home.join("workroom.db");
        let ways: [(&str, &dyn Fn()); 5] = [
            ("open", &|| drop(open(&file))),
            ("open to read", &|| drop(open_to_read(&file))),
            ("the database", &|| drop(crate::paths::db_file(home))),
            ("the record", &|| drop(crate::paths::record_file(home))),
            ("the settings", &|| {
                drop(settings::Settings::load_from(Some(
                    "/srv/pat/.config/workroom/config.toml".into(),
                )))
            }),
        ];
        for (name, way) in ways {
            let why = std::panic::catch_unwind(std::panic::AssertUnwindSafe(way)).expect_err(name);
            let why = why.downcast_ref::<String>().expect(name);
            assert!(why.contains("real Workroom folder"), "{name}: {why}");
        }
        let given = settings::home_folder(None, &settings::Settings::load_from(None).unwrap());
        assert!(given.is_none_or(|h| !h.starts_with(home)));
    }

    /// Every open reads the tables' columns and then writes (the retired states, the workflow rows). In a deferred
    /// transaction the write after the read is refused at once, with "database is locked" and no wait, when another
    /// connection wrote in between (the page's server, while a `workroom` command opens the same file). So the open
    /// takes the write lock first, and waits its turn for it.
    #[test]
    fn opening_while_another_connection_writes_waits_instead_of_failing() {
        let dir =
            std::env::temp_dir().join(format!("workroom-db-open-race-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("workroom.db");
        drop(open(&path).unwrap());
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let writes = std::sync::Arc::new(std::sync::atomic::AtomicI64::new(0));
        let writer = {
            let (path, stop, writes) = (path.clone(), stop.clone(), writes.clone());
            std::thread::spawn(move || {
                let c = open(&path).unwrap();
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    let began = std::time::Instant::now();
                    exec(
                        &c,
                        "INSERT OR REPLACE INTO news_told (id, ts) VALUES ('race', ?1)",
                        params![writes.fetch_add(1, std::sync::atomic::Ordering::Relaxed)],
                    )
                    .unwrap();
                    // As a server writes: often, with a moment between (a loop with none would never let another
                    // connection in, whatever the lock). On a slow disk the write holds the lock for longer: a rest as
                    // long as the write leaves the lock free half of the time there too.
                    std::thread::sleep(began.elapsed().max(std::time::Duration::from_millis(1)));
                }
            })
        };
        // On a busy machine 300 opens can be over before the other thread had its turn, and then nothing is tested: the
        // opens go on until it wrote among them.
        let (mut failed, mut opens) = (Vec::new(), 0);
        while opens < 300
            || (writes.load(std::sync::atomic::Ordering::Relaxed) < 20 && !writer.is_finished())
        {
            if let Err(e) = open(&path) {
                failed.push(e);
            }
            opens += 1;
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        writer.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            failed.is_empty(),
            "{} of {opens} opens failed while another connection wrote: {:?}",
            failed.len(),
            failed.first()
        );
    }

    #[test]
    fn rows_come_back_as_objects_with_their_column_names() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        migrate(&conn).unwrap();
        migrate(&conn).unwrap();
        let id = insert(
            &conn,
            "INSERT INTO rules (task_id, tool, created_ts) VALUES (?1, ?2, ?3)",
            params![3, "p", 7],
        )
        .unwrap();
        let row = one(&conn, "SELECT * FROM rules WHERE id = ?1", params![id])
            .unwrap()
            .unwrap();
        assert_eq!(row["tool"], "p");
        assert_eq!(row["created_ts"], 7);
        assert_eq!(
            one(&conn, "SELECT * FROM rules WHERE id = 99", []).unwrap(),
            None
        );
        exec(&conn, "INSERT INTO sessions (task_id, role, agent, state, created_ts) VALUES (1, 'reviewer', 'a', 'idle', 1)", []).unwrap();
        let s = one(
            &conn,
            "SELECT reviewed_head, work_pending FROM sessions",
            [],
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            s["reviewed_head"], "",
            "the later columns are there, once, with their default"
        );
    }

    #[test]
    fn a_command_after_finish_set_by_an_earlier_version_goes_on_as_it_did() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        migrate(&conn).unwrap();
        conn.execute_batch(
            "DROP VIEW project_rows; ALTER TABLE folders DROP COLUMN after_finish_waits; \
             INSERT INTO folders (id, name, path, base_branch, after_finish) \
             VALUES (1, 'a', '/a', 'main', 'make copy'), (2, 'b', '/b', 'main', ''); \
             INSERT INTO projects (name, main_folder, created_ts) VALUES ('with', 1, 1), ('without', 2, 1);",
        )
        .unwrap();
        migrate(&conn).unwrap();
        let waits = |name: &str| {
            let sql = "SELECT after_finish_waits FROM project_rows WHERE name = ?1";
            one(&conn, sql, params![name]).unwrap().unwrap()["after_finish_waits"].clone()
        };
        assert_eq!((waits("with"), waits("without")), ("no".into(), "".into()));
        // Once: what the person says after that stays.
        exec(&conn, "UPDATE folders SET after_finish_waits = ''", []).unwrap();
        migrate(&conn).unwrap();
        assert_eq!(waits("with"), "");
    }

    #[test]
    fn a_task_from_before_workflows_is_on_the_built_in_one_in_the_step_of_its_state() {
        use crate::task_state::TaskState;
        use crate::workflows::{builtin, BUILTIN_TEXT};
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        // The move's SQL names the states itself: it is held here to TaskState::step, for every state there is.
        let states = TaskState::ALL;
        for state in states {
            exec(
                &conn,
                "INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (1, 't', 'p', ?1, 1)",
                params![state.as_str()],
            )
            .unwrap();
        }
        migrate(&conn).unwrap();
        let sha = ledger::hex::sha256_hex(BUILTIN_TEXT);
        let tasks = rows(&conn, "SELECT * FROM tasks ORDER BY id", []).unwrap();
        for (task, state) in tasks.iter().zip(states) {
            let step = state.step();
            assert_eq!(task["workflow"], "simple", "{state:?}");
            assert_eq!(task["workflow_sha"], sha.as_str());
            assert_eq!(task["step"], step, "{state:?}");
            let visits: Value = serde_json::from_str(task["visits"].as_str().unwrap()).unwrap();
            assert_eq!(visits[step], 1, "{state:?}: {visits}");
            assert_eq!(visits["todo"], 1);
        }
        // The version they follow is kept, once, and reads as the built-in workflow.
        let kept = rows(&conn, "SELECT * FROM workflow_versions", []).unwrap();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0]["text"], BUILTIN_TEXT);
        let parsed: Value = serde_json::from_str(kept[0]["parsed"].as_str().unwrap()).unwrap();
        assert_eq!(parsed, builtin().json());
        // A second start changes nothing: a task that was moved since stays where it is.
        exec(&conn, "UPDATE tasks SET step = 'done' WHERE id = 1", []).unwrap();
        migrate(&conn).unwrap();
        let first = one(&conn, "SELECT step FROM tasks WHERE id = 1", [])
            .unwrap()
            .unwrap();
        assert_eq!(first["step"], "done");
        assert_eq!(
            rows(&conn, "SELECT * FROM workflow_versions", [])
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn a_task_an_earlier_version_left_under_review_waits_for_the_person_with_its_history_kept() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        for (state, note) in [
            ("reviewing", ""),
            ("reviewed", "review: approve"),
            ("idle", "done"),
            ("merged", "merged"),
        ] {
            exec(
                &conn,
                "INSERT INTO tasks (project_id, title, prompt, state, note, created_ts) VALUES (1, 't', 'p', ?1, ?2, 1)",
                params![state, note],
            )
            .unwrap();
        }
        // What the review of task 2 left: its session with a verdict and a summary, and its events.
        exec(
            &conn,
            "INSERT INTO sessions (task_id, role, agent, state, verdict, summary, created_ts) VALUES (2, 'reviewer', 'a', 'ended', 'approve', 'fine', 1)",
            [],
        )
        .unwrap();
        exec(
            &conn,
            "INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (1, 2, 1, 'review', '{\"verdict\":\"approve\"}')",
            [],
        )
        .unwrap();
        // The tables an earlier version kept agents' decisions in, as it made them, with a row each.
        conn.execute_batch(
            "CREATE TABLE decisions (id INTEGER PRIMARY KEY, task_id INTEGER NOT NULL, session_id INTEGER NOT NULL,
               turn_id INTEGER NOT NULL, area TEXT NOT NULL, options TEXT NOT NULL, choice TEXT NOT NULL, reason TEXT NOT NULL,
               reversible INTEGER NOT NULL, ts INTEGER NOT NULL, entry INTEGER NOT NULL DEFAULT 0, tier INTEGER NOT NULL DEFAULT 2);
             CREATE TABLE decision_reversals (decision_id INTEGER PRIMARY KEY, choice TEXT NOT NULL, reason TEXT NOT NULL,
               entry INTEGER NOT NULL, ts INTEGER NOT NULL);
             CREATE TABLE decision_levels (project_id INTEGER NOT NULL, area TEXT NOT NULL, level TEXT NOT NULL DEFAULT 'report',
               quiet_until INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (project_id, area));
             ALTER TABLE projects ADD COLUMN decision_areas TEXT NOT NULL DEFAULT '';
             INSERT INTO projects (name, path, base_branch, created_ts, decision_areas) VALUES ('p', '/x', 'main', 1, 'ci, docs');
             INSERT INTO decisions (task_id, session_id, turn_id, area, options, choice, reason, reversible, ts, entry, tier)
               VALUES (2, 1, 1, 'ci', '[]', 'x', 'y', 1, 1, 7, 2);
             INSERT INTO decision_reversals (decision_id, choice, reason, entry, ts) VALUES (1, 'z', 'w', 8, 2);
             INSERT INTO decision_levels (project_id, area, level) VALUES (1, 'ci', 'alone');",
        )
        .unwrap();
        migrate(&conn).unwrap();
        migrate(&conn).unwrap();
        let tasks = rows(&conn, "SELECT state, note, step FROM tasks ORDER BY id", []).unwrap();
        let got: Vec<(&str, &str, &str)> = tasks
            .iter()
            .map(|t| {
                (
                    t["state"].as_str().unwrap(),
                    t["note"].as_str().unwrap(),
                    t["step"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                ("idle", "", "doing"),
                ("idle", "review: approve", "doing"),
                ("idle", "done", "doing"),
                ("merged", "merged", "done"),
            ],
            "the two retired states are work that waits for the person; nothing else of the row changes"
        );
        let session = one(
            &conn,
            "SELECT role, state, verdict, summary FROM sessions",
            [],
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            session,
            json!({"role": "reviewer", "state": "ended", "verdict": "approve", "summary": "fine"}),
            "the review's session is kept as it was written"
        );
        let event = one(&conn, "SELECT kind, data FROM events", [])
            .unwrap()
            .unwrap();
        assert_eq!(event["kind"], "review");
        // The decisions an earlier version kept are not read any more, and not removed: every row is as it was.
        let kept = one(
            &conn,
            "SELECT d.area, d.choice, d.entry, r.choice AS instead, l.level, p.decision_areas FROM decisions d \
             JOIN decision_reversals r ON r.decision_id = d.id JOIN decision_levels l ON l.area = d.area \
             JOIN projects p ON p.id = l.project_id",
            [],
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            kept,
            json!({"area": "ci", "choice": "x", "entry": 7, "instead": "z", "level": "alone", "decision_areas": "ci, docs"})
        );
        // A database made by this version has none of them.
        let fresh = Connection::open_in_memory().unwrap();
        fresh.execute_batch(SCHEMA).unwrap();
        migrate(&fresh).unwrap();
        let tables = rows(
            &fresh,
            "SELECT name FROM sqlite_master WHERE name LIKE 'decision%'",
            [],
        )
        .unwrap();
        assert_eq!(tables, Vec::<Value>::new());
    }

    #[test]
    fn hot_query_indexes_exist_after_migrate() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        migrate(&conn).unwrap();
        migrate(&conn).unwrap();
        let have: std::collections::HashSet<String> = rows(
            &conn,
            "SELECT name FROM sqlite_master WHERE type = 'index'",
            [],
        )
        .unwrap()
        .into_iter()
        .filter_map(|r| r["name"].as_str().map(str::to_string))
        .collect();
        for idx in [
            "notices_task",
            "tasks_state",
            "tasks_project",
            "tasks_parent",
            "sessions_task",
            "turns_session",
            "turns_running",
            "events_task",
            "events_kind_task",
            "frames_ts",
            "permissions_task_state",
            "permissions_turn",
            "rules_task",
            "project_rules_project",
        ] {
            assert!(have.contains(idx), "missing index {idx}");
        }
    }

    /// The person of a database from before the page asked for a name is asked, and stays who they are.
    #[test]
    fn a_person_from_before_names_were_asked_for_is_asked() {
        use crate::people;
        let dir = testdir::TestDir::new("wr", "db-people-before-names");
        let path = dir.join("workroom.db");
        let conn = open(&path).unwrap();
        let id = people::own(&conn).unwrap();
        people::keep_name(&conn, &id, None).unwrap();
        conn.execute_batch("ALTER TABLE people DROP COLUMN name_asked_ts")
            .unwrap();
        drop(conn);
        let conn = open(&path).unwrap();
        assert_eq!(people::own(&conn).unwrap(), id);
        assert_eq!(
            people::name_of(&conn, &id).unwrap(),
            Some((String::new(), true))
        );
    }

    /// Statements are kept and run again, so one may be older than a column.
    #[test]
    fn a_statement_run_again_gives_a_column_that_came_since() {
        let dir = testdir::TestDir::new("wr", "db-kept-statement");
        let conn = open(&dir.join("workroom.db")).unwrap();
        conn.execute_batch("CREATE TABLE kept (a); INSERT INTO kept VALUES (1)")
            .unwrap();
        let read = || one(&conn, "SELECT * FROM kept", []).unwrap().unwrap();
        assert_eq!(read(), json!({"a": 1}));
        conn.execute_batch("ALTER TABLE kept ADD COLUMN b NOT NULL DEFAULT 2")
            .unwrap();
        assert_eq!(read(), json!({"a": 1, "b": 2}));
        conn.execute_batch("DROP TABLE kept").unwrap();
    }
}
