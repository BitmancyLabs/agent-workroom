//! The files a chat's agents make, and what the person does with them.
//!
//! **A team chat's files are one set.** Each of its agents works in a folder of its own (its quick chat's, `chats.rs`),
//! and only one of them answers at a time. So what one leaves is handed to the next before its turn: every folder is a
//! branch of the one repository the chats share, and the next one's is moved on to the commit the last speaker left
//! (`rooms.head`). An agent the person also wrote to in its own chat may have changed the same file meanwhile: then the
//! team's keeps its name and that agent's is put beside it. An agent is told nothing as the project's own instructions
//! out of these files (`project_notes`): a teammate may have written them.
//!
//! **The person takes them out.** They open a file on the page, save it on the device they sit at, or put files into a
//! project that is a plain folder. That goes through the folder's history as a finished task's work does
//! (`worktree::put_files`), so it can be taken back, and a file that is there already is replaced only when they say so. In a project
//! with a repository of the person's own nothing is put this way: a task does the work there.

use super::*;

/// How many files the page lists, and how many of one answer.
const LISTED: usize = 200;
const OF_AN_ANSWER: usize = 20;
/// How many files go into a folder at once, and how large they are together.
const AT_ONCE: usize = 200;
const TOGETHER: usize = 100 << 20;

/// An agent's name as it can stand in a file's name.
fn in_a_file_name(name: &str) -> String {
    let words: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .take(40)
        .collect();
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.is_empty() {
        "its own".into()
    } else {
        words
    }
}

impl Engine {
    /// Where a team chat's files are: the chats' repository, and the commit; empty when nobody left one.
    fn team_work(&self, room: &Value) -> R<(PathBuf, String)> {
        let project = self.row("projects", self.chats_project()?)?;
        Ok((
            PathBuf::from(project["path"].as_str().unwrap_or("")),
            room["head"].as_str().unwrap_or("").to_string(),
        ))
    }

    /// A team chat's files as the last speaker left them, and how many more there are than are listed.
    pub(super) fn team_files(&self, room: &Value) -> (Vec<Value>, usize) {
        let held = self.team_work(room).ok().and_then(|(dir, head)| {
            (!head.is_empty())
                .then(|| worktree::held_at(&dir, &head, LISTED).ok())
                .flatten()
        });
        let (files, more) = held.unwrap_or_default();
        let files = files
            .iter()
            .map(|f| json!({"path": f.path, "bytes": f.bytes}))
            .collect();
        (files, more)
    }

    /// Before an agent of a team chat answers: its folder gets the team's files. One that cannot be brought up to them
    /// answers with the files it has, and the team chat says so.
    pub(super) fn team_files_to(&self, room: &Value, me: &Value) {
        let (id, task_id) = (
            room["id"].as_i64().unwrap_or(0),
            me["task_id"].as_i64().unwrap_or(0),
        );
        let theirs = room["head"].as_str().unwrap_or("");
        let name = me["name"].as_str().unwrap_or("The agent");
        if theirs.is_empty() {
            return;
        }
        // The lock a turn starts under: no turn of this agent's own chat starts meanwhile.
        let _one_at_a_time = self.starting.of(task_id);
        let Ok(task) = self.task(task_id) else {
            return;
        };
        if matches!(self.running_session(task_id), Ok(Some(_))) {
            return;
        }
        let wt = Path::new(&task.worktree);
        let brought = self
            .commit_rest(
                task_id,
                0,
                wt,
                "work not yet committed, before the team's files",
            )
            .and_then(|_| {
                worktree::take_theirs(
                    wt,
                    theirs,
                    &in_a_file_name(name),
                    "The team's files (Workroom)",
                )
            });
        match brought {
            Ok(head) => {
                let _ = self.db(|c| {
                    db::exec(
                        c,
                        "UPDATE tasks SET head_sha = ?1 WHERE id = ?2",
                        params![head, task_id],
                    )
                });
            }
            Err(why) => {
                let _ = self.room_line(
                    id,
                    "workroom",
                    task_id,
                    &format!(
                        "{name} answers without the team's newest files: {}",
                        clip(&why, 400)
                    ),
                    json!({"kind": "failed"}),
                );
            }
        }
    }

    /// After an agent of a team chat answered: its files are the team's now. Gives the ones it wrote or changed.
    pub(super) fn team_files_from(&self, room: &Value, task: &rows::Task) -> Vec<String> {
        let was = room["head"].as_str().unwrap_or("");
        let from = if was.is_empty() { &task.base_sha } else { was };
        if task.head_sha.is_empty() || task.head_sha == was {
            return Vec::new();
        }
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE rooms SET head = ?1 WHERE id = ?2",
                params![task.head_sha, room["id"].as_i64()],
            )
        });
        let mut files = worktree::brought_between(Path::new(&task.worktree), from, &task.head_sha)
            .unwrap_or_default();
        files.truncate(OF_AN_ANSWER);
        files
    }

    /// One file of a team chat as the page shows it.
    pub fn room_file(&self, id: i64, path: &str) -> R<Value> {
        let (dir, head) = self.team_work(&self.room_row(id)?)?;
        if head.is_empty() {
            return Err(no(409, "nobody left a file in this team chat yet"));
        }
        Ok(work_file::shown(&dir, &head, path, "new"))
    }

    /// The same file whole, for the person to save.
    pub fn room_file_whole(&self, id: i64, path: &str) -> R<Value> {
        let (dir, head) = self.team_work(&self.room_row(id)?)?;
        work_file::whole_view(&dir, &head, path)
    }

    /// `POST /api/projects/N/folder-files`: the person puts files of a chat (`{"task": N}`) or a team chat
    /// (`{"room": N}`) into a project that is a plain folder: `{"files": ["PATH", ...]}`, and, about files of the same
    /// name with other content, `"there": "replace"` or `"beside"`. Where there are such files and nothing is said of
    /// them, nothing is put and `taken` names them.
    pub fn put_in_folder(&self, project_id: i64, body: &Value) -> R<Value> {
        let project = self.row("projects", project_id)?;
        if !kept::is_kept(&project) {
            return Err(no(
                409,
                "files are put only into a project that is a plain folder. For this one, make a task of the chat",
            ));
        }
        let ((dir, head), from) = match (body["room"].as_i64(), body["task"].as_i64()) {
            (Some(id), None) => {
                let room = self.room_row(id)?;
                (self.team_work(&room)?, room["name"].clone())
            }
            (None, Some(id)) if self.is_chat(id) => {
                let task = self.row("tasks", id)?;
                (self.where_work_is(&task)?, task["title"].clone())
            }
            _ => return Err(no(
                400,
                "say whose files: {\"room\": N} of a team chat, or {\"task\": N} of a quick chat",
            )),
        };
        let taken = match body["there"].as_str() {
            None => None,
            Some("replace") => Some(worktree::Taken::Replace),
            Some("beside") => Some(worktree::Taken::Beside("from the chat".into())),
            Some(other) => {
                return Err(no(
                    400,
                    format!("there: \"replace\" or \"beside\", not {other:?}"),
                ))
            }
        };
        let mut paths: Vec<&str> = body["files"]
            .as_array()
            .map(|f| f.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        paths.sort_unstable();
        paths.dedup();
        if paths.is_empty() || paths.len() > AT_ONCE {
            return Err(no(400, format!("name 1 to {AT_ONCE} files")));
        }
        let (mut files, mut size) = (Vec::new(), 0);
        for path in paths {
            let bytes = work_file::whole(&dir, &head, path)?;
            size += bytes.len();
            if size > TOGETHER {
                return Err(no(
                    413,
                    format!(
                        "these files are more than {} MB together: put fewer at once",
                        TOGETHER >> 20
                    ),
                ));
            }
            files.push((path.to_string(), bytes));
        }
        let from = clip(from.as_str().unwrap_or("a chat"), 120);
        self.save_kept(&project, &format!("files from {from} were put in"))?;
        let folder = Path::new(project["path"].as_str().unwrap_or(""));
        let base = project["base_branch"].as_str().unwrap_or("");
        match worktree::put_files(folder, base, &files, taken.as_ref(), &from) {
            Ok(did) => {
                if let Some(commit) = &did.commit {
                    self.happened(
                        "person",
                        "folder.put",
                        &format!("project/{project_id}"),
                        json!({"path": folder.to_string_lossy(), "from": from, "count": did.at.len(),
                            "files": did.at, "commit": commit, "room": body["room"], "task": body["task"]}),
                    );
                    self.emit(0, 0, "state", json!({"files": project_id}));
                }
                Ok(json!({"put": did.at, "commit": did.commit, "taken": []}))
            }
            Err(worktree::NotPut::Taken(names)) => {
                Ok(json!({"put": [], "commit": null, "taken": names}))
            }
            Err(worktree::NotPut::Other(why)) => {
                Err(no(409, format!("Nothing was put into the folder: {why}.")))
            }
        }
    }

    /// `POST /api/projects/N/folder-files/undo`: `{"commit": ...}` as [`Engine::put_in_folder`] gave it. What came in
    /// with it goes, and what it replaced comes back; refused where the person changed one of those files since.
    pub fn take_out_of_folder(&self, project_id: i64, body: &Value) -> R<Value> {
        let project = self.row("projects", project_id)?;
        if !kept::is_kept(&project) {
            return Err(no(409, "this project is no plain folder"));
        }
        let folder = Path::new(project["path"].as_str().unwrap_or(""));
        self.save_kept(&project, "files from a chat were taken out again")?;
        let commit = body["commit"].as_str().unwrap_or("");
        let undone = worktree::take_out(folder, commit).map_err(|why| {
            no(
                409,
                format!("Not undone: {why}. Nothing in your folder changed."),
            )
        })?;
        self.happened(
            "person",
            "folder.take_out",
            &format!("project/{project_id}"),
            json!({"path": folder.to_string_lossy(), "put": commit, "undone_by": undone}),
        );
        self.emit(0, 0, "state", json!({"files": project_id}));
        Ok(json!({"commit": undone}))
    }
}
