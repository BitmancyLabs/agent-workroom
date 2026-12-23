//! The files a chat's agents make, and what the person does with them.
//!
//! **A team chat's files are one set.** Each of its agents works in a folder of its own (its quick chat's, `chats.rs`),
//! and only one of them answers at a time. So what one leaves is handed to the next before its turn: every folder is a
//! branch of the one repository the chats share, and the next one's is moved on to the commit the team has
//! (`rooms.head`, made of what the last speaker left). An agent the person also wrote to in its own chat may have changed
//! the same lines meanwhile: then the team's keeps its name and that agent's is put beside it.
//!
//! **What an agent program takes as its own stays behind.** Hidden files and the ones programs read as instructions or
//! settings by themselves (`worktree::is_passed_on`) do not go from one agent to the next: with them one could change
//! what another's program does, under that one's sign-in. Nor is an agent told a teammate's file as the project's own
//! instructions (`project_notes`).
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

    /// Bring an agent of a team chat and the team level: its folder gets the team's files, and what it has beside them
    /// is the team's from then on. Nothing the team has is lost when that cannot be: then the team goes on with what it
    /// had, and the agent's own come in the next time.
    fn level_with_team(&self, room_id: i64, task_id: i64) -> Result<(), String> {
        // The lock a turn starts under: no turn of this agent's own chat starts meanwhile.
        let _one_at_a_time = self.starting.of(task_id);
        let room = self.room_row(room_id).map_err(|e| e.text)?;
        let task = self.task(task_id).map_err(|e| e.text)?;
        let wt = Path::new(&task.worktree);
        if task.worktree.is_empty() || !wt.is_dir() {
            return Ok(());
        }
        if matches!(self.running_session(task_id), Ok(Some(_))) {
            return Err("it is at work in its own chat".into());
        }
        worktree::drop_merge(wt);
        let before = room["head"].as_str().filter(|h| !h.is_empty());
        let here = match before {
            Some(theirs) => worktree::take_theirs(
                wt,
                theirs,
                &in_a_file_name(&task.agent_name),
                "The team's files (Workroom)",
            )?,
            None => worktree::head(wt)?,
        };
        let team = worktree::pass_on(wt, &here, before, &room_id.to_string())?;
        self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET head_sha = ?1 WHERE id = ?2",
                params![here, task_id],
            )?;
            db::exec(
                c,
                "UPDATE rooms SET head = ?1 WHERE id = ?2",
                params![team.unwrap_or_default(), room_id],
            )
        })
        .map_err(|e| e.text)?;
        Ok(())
    }

    /// Before an agent of a team chat answers: its folder gets the team's files. One that cannot be brought up to them
    /// answers with the files it has, and the team chat says so.
    pub(super) fn team_files_to(&self, room: &Value, me: &Value, members: &[Value]) {
        let id = room["id"].as_i64().unwrap_or(0);
        // A team chat made before its agents shared their files: what each of them has is the team's.
        if room["head"].as_str().unwrap_or("").is_empty() {
            for m in members.iter().filter(|m| m["task_id"] != me["task_id"]) {
                let _ = self.level_with_team(id, m["task_id"].as_i64().unwrap_or(0));
            }
        }
        let task_id = me["task_id"].as_i64().unwrap_or(0);
        if let Err(why) = self.level_with_team(id, task_id) {
            self.not_level(
                id,
                task_id,
                "answers without the team's newest files, which could not be brought into its folder",
                &why,
            );
        }
    }

    /// After a turn of an agent of a team chat that the team chat began, however it ended: what it left is the team's.
    /// Gives the files this turn wrote or changed.
    pub(super) fn team_files_from(
        &self,
        room_id: i64,
        task_id: i64,
        turn: Option<&rows::Turn>,
    ) -> Vec<String> {
        let mut files = turn
            .filter(|t| !t.head_start.is_empty() && !t.head_end.is_empty())
            .and_then(|t| {
                let task = self.task(task_id).ok()?;
                worktree::brought_between(Path::new(&task.worktree), &t.head_start, &t.head_end)
                    .ok()
            })
            .unwrap_or_default();
        files.truncate(OF_AN_ANSWER);
        if let Err(why) = self.level_with_team(room_id, task_id) {
            self.not_level(
                room_id,
                task_id,
                "has files that could not be handed to the team yet. They come once it answers here again",
                &why,
            );
        }
        files
    }

    /// Say in the team chat that an agent and the team are not level; why, for whoever looks into it, goes beside it.
    fn not_level(&self, room_id: i64, task_id: i64, what: &str, why: &str) {
        let name = self.task(task_id).map(|t| t.agent_name).unwrap_or_default();
        let _ = self.room_line(
            room_id,
            "workroom",
            task_id,
            &format!("{name} {what}."),
            json!({"kind": "failed", "why": clip(why, 400)}),
        );
    }

    /// One file of a team chat as the page shows it.
    pub fn room_file(&self, id: i64, path: &str, at: &str) -> R<Value> {
        let (dir, head) = self.team_work(&self.room_row(id)?)?;
        if head.is_empty() {
            return Err(no(409, "nobody left a file in this team chat yet"));
        }
        let head = work_file::looked_at(&dir, head, at)?;
        Ok(work_file::shown(&dir, &head, path, "new"))
    }

    /// The same file whole, for the person to save.
    pub fn room_file_whole(&self, id: i64, path: &str, at: &str) -> R<Value> {
        let (dir, head) = self.team_work(&self.room_row(id)?)?;
        let head = work_file::looked_at(&dir, head, at)?;
        work_file::whole_view(&dir, &head, path)
    }

    /// `POST /api/projects/N/folder-files`: the person puts files of a chat (`{"task": N}`) or a team chat
    /// (`{"room": N}`) into a project that is a plain folder: `{"files": ["PATH", ...]}`, as they were at the commit
    /// `head` the person looked at. About files of the same name with other content: `"there": "replace"` or
    /// `"beside"`, and in `asked` the names the person was asked about. Where the folder has such a file that they were
    /// not asked about, nothing is put and `taken` names them all.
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
        let head = work_file::looked_at(&dir, head, body["head"].as_str().unwrap_or(""))?;
        let asked: Vec<String> = body["asked"]
            .as_array()
            .map(|f| {
                f.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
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
            let bytes = work_file::whole(&dir, &head, path).map_err(|e| {
                no(
                    e.status,
                    format!("Nothing was put into the folder: {}. Leave it out", e.text),
                )
            })?;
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
        // The lock Finish holds: no other work goes into the folder meanwhile.
        let _one_at_a_time = self.starting.any();
        self.save_kept(&project, &format!("files from {from} were put in"))?;
        let folder = Path::new(project["path"].as_str().unwrap_or(""));
        let base = project["base_branch"].as_str().unwrap_or("");
        match worktree::put_files(
            folder,
            base,
            &files,
            taken.as_ref().map(|t| (t, &asked[..])),
            &from,
        ) {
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
        let _one_at_a_time = self.starting.any();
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
