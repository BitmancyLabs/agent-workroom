//! Is the project's base behind its remote? When a task's worktree is made from the base branch, and when Update from
//! the base brings the base in, Workroom fetches the one remote branch the base follows (`origin/main` for `main`) and
//! counts the commits the base lacks. When there are some, the task says so in its conversation, so nobody spends an
//! evening on an old copy without knowing. Nothing is said when all they bring is here already, as after work finished
//! here that came back from the remote as other commits (`worktree::online_brings`).
//!
//! - It only reads, but for the remote-tracking ref of that one branch, which the fetch writes (`worktree::
//!   fetch_upstream`): no branch of the person's is merged, reset or moved.
//! - It runs on a thread of its own, after the worktree is made, so a slow or unreachable remote never holds up a turn;
//!   the fetch ends after [`FETCH_TIMEOUT`]. A fetch that fails is a quiet record entry, not a note.
//! - A project whose base follows no remote branch and a quick chat do nothing, and nothing does with
//!   `base.check_remote` off.
//! - The note carries a button, Update BASE ([`Engine::update_base`]): it fetches again and moves the base forward to
//!   the remote branch as a fast-forward (`worktree::fast_forward`: nothing of the person's is lost or rewritten),
//!   or, where the base has commits of its own the remote lacks, merges the remote branch into it with a merge commit
//!   (`worktree::bring_up_to_date`: its own commits stay as they are), then brings the task up to date from it when
//!   its work is at rest. With `base.check_remote = "update"` the fast-forward (never the merge) is done by itself
//!   before the task's worktree is made, and before Update from the base merges, instead of the look; where it cannot
//!   be done, the task says why, with the button.
//! - Commits of the base's own whose change the remote has already (a pull request that was squashed) hold nothing
//!   back: the base moves to the remote branch, by itself too, and they stay on a branch (`worktree::landed`).
//! - Where both sides changed the same lines there is nothing to merge without a choice: the refusal names what was
//!   finished here and the files (`api.clash`), and the person may take the remote's version, with the base's own
//!   commits set aside on a branch (`set_aside` in the request, `worktree::set_aside`), or have a finished task's agent
//!   combine the two (`combine`, `finish_online.rs`).
//! - What a person reads says none of this in git's words; those are the note's `output`, folded under Details.

use super::*;

/// How long the fetch may take before it is ended.
const FETCH_TIMEOUT: Duration = Duration::from_secs(10);

/// When the look is made: the words of the note differ.
#[derive(Clone, Copy)]
pub(super) enum Look {
    /// The task's worktree was just made from the base.
    Start,
    /// Update from the base just brought the base into the task's branch.
    Update,
    /// Update from the base found the task already had the project's local base.
    UpdateUpToDate,
    /// The task's finished work is about to go into the base.
    Finish,
}

/// The note a task gets when its project's base is behind its remote branch, by `new` changes where that can be told.
/// "Online" is that branch.
fn behind_words(look: Look, new: Option<u64>) -> String {
    let head = format!(
        "A newer version of this project is online, with {} that the copy here does not have.",
        new.map_or("changes".to_string(), changes)
    );
    match look {
        Look::Start => format!("{head} This task started from the older copy."),
        Look::Update => format!("{head} This task was updated from the older copy."),
        Look::UpdateUpToDate => format!("{head} This task has everything the older copy has."),
        Look::Finish => format!("{head} Finished work goes into the copy here all the same."),
    }
}

/// The same in git's words, for Details: which branches, how far, and why the base did not move, where it was tried.
pub(super) fn behind_git_words(base: &str, upstream: &str, n: u64, why: Option<&str>) -> String {
    let head = format!(
        "{base} is {} behind {upstream}, fetched just now.",
        commits(n)
    );
    match why {
        Some(why) => format!("{head} It was not moved: {why}."),
        None => head,
    }
}

/// What to say of a base that is `behind` commits behind `up`: how many of them hold something new, where that can be
/// told; None when nothing they bring is missing here. Where it cannot be looked at, all of them count.
pub(super) fn new_online(
    repo: &Path,
    base: &str,
    up: &worktree::Upstream,
    behind: u64,
) -> Option<Option<u64>> {
    match worktree::online_brings(repo, base, up) {
        Ok(worktree::Online::Nothing) => None,
        Ok(worktree::Online::Changes(n)) => Some(Some(n)),
        Ok(worktree::Online::Something) => Some(None),
        Err(_) => Some(Some(behind)),
    }
}

/// Fetch the one branch online that a base follows, within the time a look may take.
pub(super) fn fetch(repo: &Path, up: &worktree::Upstream) -> Result<(), String> {
    worktree::fetch_upstream(repo, up, FETCH_TIMEOUT)
}

/// The first of these files by name, and how many more there are.
pub(super) fn some_of(files: &[String]) -> String {
    let named = files[..files.len().min(OWN_NAMED)].join(", ");
    match files.len().saturating_sub(OWN_NAMED) {
        0 => named,
        more => format!("{named} and {more} more"),
    }
}

/// How many of the base's own commits a refusal names.
const OWN_NAMED: usize = 6;

/// A commit's first line as the name of finished work: Workroom's own "Merge task T28: NAME (Workroom)" is NAME.
pub(super) fn work_name(subject: &str) -> String {
    let name = subject
        .strip_prefix("Merge task T")
        .and_then(|rest| rest.split_once(": "))
        .filter(|(n, _)| n.bytes().all(|b| b.is_ascii_digit()))
        .map_or(subject, |(_, name)| {
            name.strip_suffix(" (Workroom)").unwrap_or(name)
        });
    clip(name.trim(), 120)
}

impl Engine {
    /// Whether Workroom may look online for a newer version of this project at all. A plain folder has none: its
    /// history is Workroom's own, kept out of sight.
    pub(super) fn looks_online(project: &rows::Project) -> bool {
        !project.is_chats()
            && !project.is_kept()
            && !project.folder().is_empty()
            && !project.base_branch().is_empty()
            && crate::settings::Settings::load()
                .map(|s| s.base_check_remote())
                .unwrap_or(true)
    }

    /// Look at the remote the base of the task's project follows, on a thread of its own (see the top of this file).
    pub(super) fn look_at_base_remote(&self, task_id: i64, session_id: i64, look: Look) {
        let Some(me) = self.me.get().and_then(std::sync::Weak::upgrade) else {
            return;
        };
        let Ok(task) = self.task(task_id) else {
            return;
        };
        let Ok(project) = self.project(task.project_id) else {
            return;
        };
        if !Self::looks_online(&project) {
            return;
        }
        let dir = project.folder().to_string();
        let base = project.base_branch().to_string();
        let project_id = task.project_id;
        std::thread::spawn(move || {
            me.base_remote_now(task_id, session_id, look, project_id, &dir, &base)
        });
    }

    fn base_remote_now(
        &self,
        task_id: i64,
        session_id: i64,
        look: Look,
        project_id: i64,
        dir: &str,
        base: &str,
    ) {
        let repo = Path::new(dir);
        let Some(up) = worktree::upstream_of(repo, base) else {
            return;
        };
        let upstream = up.short();
        if let Err(why) = worktree::fetch_upstream(repo, &up, FETCH_TIMEOUT) {
            // Quiet: offline, a sign-in that needs a question, a remote moved away. The work goes on as before.
            self.happened(
                "workroom",
                "task.base_fetch_failed",
                &subject(task_id),
                json!({"base": base, "upstream": upstream, "why": clip(&why, 500)}),
            );
            return;
        }
        let behind = match worktree::behind_upstream(repo, base, &up) {
            Ok(n) if n > 0 => n,
            _ => return,
        };
        let Some(new) = new_online(repo, base, &up, behind) else {
            return;
        };
        self.note(
            task_id,
            "workroom",
            "task.base_behind",
            json!({"base": base, "upstream": upstream, "behind": behind}),
        );
        self.emit(
            task_id,
            session_id,
            "note",
            json!({"text": behind_words(look, new), "output": behind_git_words(base, &upstream, behind, None), "warn": true,
                "base_behind": {"project": project_id, "task": task_id, "base": base, "upstream": upstream, "behind": behind}}),
        );
    }

    /// With `base.check_remote = "update"`: bring the project's base up to date with its remote branch before a task's
    /// worktree is made (`look` Start), Update from the base merges it (`look` Update) or finished work goes into it
    /// (`look` Finish, `finish_line.rs`), and say in the task what
    /// came of it. Called before the task's session may exist: the note is given back to be said once it does. `None`
    /// when the setting is not `update`, or the project has no base that follows a remote branch: then the look of
    /// [`Engine::look_at_base_remote`] is made as before.
    pub(super) fn base_up_first(&self, task_id: i64, project: &Value, look: Look) -> Option<Value> {
        // Quiet where the fetch failed, as the look is: the work goes on from the base as it is.
        self.base_up(task_id, project, look)
            .unwrap_or(Some(Value::Null))
    }

    /// The same before an update of the task merges the base of `project` into `copy`, the task or its part in another
    /// project. Where what follows a turn waits for the newest version, a fetch that failed, and newer work online that
    /// the base could not be moved to, are an update that is not made: it would go on with the old work.
    pub(super) fn base_up_at_update(
        &self,
        task_id: i64,
        copy: i64,
        project: &Value,
    ) -> R<Option<Value>> {
        let up = self.base_up(copy, project, Look::Update);
        let waits = |t: Value| update_waits::holds_an_outcome(&t);
        if !self.row("tasks", task_id).is_ok_and(waits) {
            return Ok(up.unwrap_or(Some(Value::Null)));
        }
        let why = match up {
            Ok(Some(mut note)) if note["base_behind"].is_object() => {
                let why = clip(note["output"].as_str().unwrap_or(""), 300);
                // Said with its button, which brings the base up to date.
                note["text"] = json!("A newer version of this project is online, and the copy here could not be brought up to it by itself. So this task was not updated.");
                self.emit(task_id, 0, "note", note);
                format!(
                    "a newer version is online, and the project's copy here could not be brought up to it ({})",
                    why.trim_end_matches('.')
                )
            }
            Ok(note) => return Ok(note),
            Err(why) => format!(
                "what is new online could not be fetched ({})",
                clip(why.trim(), 300)
            ),
        };
        Err(no(409, why))
    }

    /// [`Engine::base_up_first`], or why the fetch failed.
    fn base_up(&self, task_id: i64, project: &Value, look: Look) -> Result<Option<Value>, String> {
        let by_itself = crate::settings::Settings::load()
            .map(|s| s.base_updates_itself())
            .unwrap_or(false);
        // Where finished work goes in online, the project here is only ever a copy of that.
        let by_itself = by_itself || self.pull_goes(task_id, project);
        if !by_itself || project["kind"] == chats::CHATS || super::kept::is_kept(project) {
            return Ok(None);
        }
        let dir = project.folder();
        let base = project.base_branch();
        if dir.is_empty() || base.is_empty() {
            return Ok(None);
        }
        let repo = Path::new(dir);
        let Some(up) = worktree::upstream_of(repo, base) else {
            return Ok(None);
        };
        let upstream = up.short();
        let project_id = project["id"].as_i64().unwrap_or(0);
        if let Err(why) = worktree::fetch_upstream(repo, &up, FETCH_TIMEOUT) {
            self.happened(
                "workroom",
                "task.base_fetch_failed",
                &subject(task_id),
                json!({"base": base, "upstream": upstream, "why": clip(&why, 500)}),
            );
            return Err(why);
        }
        let done = worktree::forward_or_landed(repo, base, &up);
        Ok(Some(match done {
            Ok(worktree::FastForward::UpToDate) => Value::Null,
            Ok(moved) => {
                self.base_changed(task_id, project_id, base, &upstream, &moved, "workroom");
                let starts = match look {
                    Look::Start => " This task starts from it.",
                    Look::Update | Look::UpdateUpToDate | Look::Finish => "",
                };
                json!({"text": format!("{}{starts}", came_in(&moved, false)),
                    "output": moved_git_words(base, &upstream, &moved)})
            }
            Err(why) => {
                let at = finish_online::Follows {
                    project: project_id,
                    repo,
                    base,
                    up: &up,
                };
                if matches!(look, Look::Finish) && self.has_online(task_id, &at) {
                    return Ok(Some(Value::Null));
                }
                let behind = worktree::behind_upstream(repo, base, &up).unwrap_or(0);
                let Some(new) = new_online(repo, base, &up, behind) else {
                    return Ok(Some(Value::Null));
                };
                // By itself Workroom only moves the base forward. Commits of the base's own that the remote lacks
                // (work finished here and not yet pushed) are kept by a merge, which is the person's to ask for.
                let own =
                    worktree::commits_between(repo, &up.tracking, &format!("refs/heads/{base}"))
                        .unwrap_or(0);
                let how = if own > 0 {
                    " It was not brought in by itself, because work finished here is not online yet."
                } else {
                    " It could not be brought in by itself."
                };
                json!({"text": format!("{}{how}", behind_words(look, new)),
                    "output": behind_git_words(base, &upstream, behind, Some(&why)), "warn": true,
                    "base_behind": {"project": project_id, "task": task_id, "base": base, "upstream": upstream, "behind": behind}})
            }
        }))
    }

    /// The base was moved, by `actor` (the person's button, or Workroom by the setting): the record has it.
    pub(super) fn base_changed(
        &self,
        task_id: i64,
        project_id: i64,
        base: &str,
        upstream: &str,
        moved: &worktree::FastForward,
        actor: &str,
    ) {
        use worktree::FastForward::*;
        let (from, to, count) = match moved {
            UpToDate => return,
            Moved { from, to, count }
            | Merged {
                from, to, count, ..
            }
            | Replaced {
                from, to, count, ..
            } => (from, to, count),
        };
        let action = match moved {
            Merged { .. } => "project.base_merge",
            Replaced { .. } => "project.base_replace",
            _ => "project.base_update",
        };
        let mut what = json!({"project": project_id, "base": base, "upstream": upstream, "from": from, "to": to, "commits": count});
        if let Merged { own, .. } | Replaced { own, .. } = moved {
            what["own"] = json!(own);
        }
        if let Replaced { kept, .. } = moved {
            what["kept"] = json!(kept);
        }
        let subject = if task_id > 0 {
            subject(task_id)
        } else {
            format!("project/{project_id}")
        };
        self.happened(actor, action, &subject, what);
    }

    /// The base and its remote branch changed the same lines: what the person is told, and what the page needs to ask
    /// whether to take the remote's version (`api.clash`): the work finished here that it would be without, the
    /// files, and the commit the base is at, which the answer names again; and the finished task whose agent can combine
    /// the two (`combine`), of all that could the one on whose page they asked (`task_id`).
    fn base_clash(
        &self,
        at: &finish_online::Follows,
        files: &[String],
        task_id: i64,
    ) -> R<Refusal> {
        let (repo, base, up) = (at.repo, at.base, at.up);
        let combine = self
            .combiner(at, files, &[task_id])
            .map(|c| json!({"task": c.task, "title": c.title, "under_way": c.under_way}));
        let head = worktree::head_of(repo, base).map_err(|e| no(409, e))?;
        let own = worktree::commits_between(repo, &up.tracking, &head).map_err(|e| no(409, e))?;
        let work: Vec<String> = worktree::own_work(repo, base, up, OWN_NAMED)
            .unwrap_or_default()
            .iter()
            .map(|s| work_name(s))
            .collect();
        Ok(Refusal {
            status: 409,
            text: format!(
                "The newest version was not brought in, and nothing changed. Work finished here and the version online \
                 changed the same {}, each in its own way: {}",
                if files.len() == 1 { "file" } else { "files" },
                files.join(", ")
            ),
            api: Some(json!({"clash": {"head": head, "files": files, "work": work, "commits": own,
                "kept": worktree::aside_branch(base, &head), "combine": combine}})),
        })
    }

    /// The person's Update BASE, from the note that a project's base is behind its remote branch: fetch that branch
    /// again and move the base forward to it, as a fast-forward where it can be one; where the base has commits of its
    /// own the remote lacks, the remote branch is merged into it instead, keeping them (`worktree::bring_up_to_date`).
    /// With `task` (the task whose note it was), that task is then brought up to date from the base too, when its work
    /// is at rest; else its conversation says how. With `set_aside` (the commit the base is at, from the refusal's
    /// `api.clash.head`), the base takes the remote branch as it is and its own commits stay on a branch beside it. With
    /// `combine` (the finished task that `api.clash.combine` named), that task's agent combines the two, and the base
    /// stays as it is until the person finishes that.
    pub fn update_base(self: &Arc<Self>, project_id: i64, body: &Value) -> R<Value> {
        let project = self.project(project_id)?;
        if project.is_chats() {
            return Err(no(
                400,
                "a quick chat has no project copy to bring up to date",
            ));
        }
        if project.is_kept() {
            return Err(no(
                400,
                "this project is a plain folder, so it follows no remote to update from",
            ));
        }
        let task_id = body["task"].as_i64().unwrap_or(0);
        for named in [task_id, body["combine"].as_i64().unwrap_or(0)] {
            self.no_side_as_task(&named.to_string())?;
        }
        if task_id > 0 && self.task(task_id)?.project_id != project_id {
            return Err(no(400, "that task is not in this project"));
        }
        let dir = project.folder();
        let base = project.base_branch();
        let repo = Path::new(dir);
        let up = worktree::upstream_of(repo, base).ok_or_else(|| {
            no(
                409,
                "this project has no copy online, so there is no newer version to bring in",
            )
        })?;
        let upstream = up.short();
        worktree::fetch_upstream(repo, &up, FETCH_TIMEOUT).map_err(|why| {
            no(
                409,
                format!(
                    "The newest version could not be read from online: {}",
                    clip(&why, 400)
                ),
            )
        })?;
        let not_moved =
            |why: String| no(409, format!("The newest version was not brought in: {why}"));
        let moved = match body["set_aside"].as_str() {
            Some(seen) => worktree::set_aside(repo, base, &up, seen).map_err(not_moved)?,
            None => match worktree::bring_up_to_date(repo, base, &up) {
                Ok(moved) => moved,
                Err(worktree::NotMerged::Clash(files)) => {
                    let at = finish_online::Follows {
                        project: project_id,
                        repo,
                        base,
                        up: &up,
                    };
                    let Some(wanted) = body["combine"].as_i64() else {
                        return Err(self.base_clash(&at, &files, task_id)?);
                    };
                    let said = self.combine_online(&at, &files, wanted)?;
                    return Ok(
                        json!({"ok": true, "said": said, "moved": false, "merged": false,
                        "kept": Value::Null, "combines": wanted}),
                    );
                }
                Err(worktree::NotMerged::Other(why)) => return Err(not_moved(why)),
            },
        };
        self.base_changed(task_id, project_id, base, &upstream, &moved, "person");
        let mut said = came_in(&moved, body["set_aside"].is_string());
        let git_words = moved_git_words(base, &upstream, &moved);
        if task_id > 0 {
            let task = self.task(task_id)?;
            let made = !task.worktree.is_empty() && Path::new(&task.worktree).is_dir();
            let at_rest =
                task.state == TaskState::Idle && matches!(self.running_session(task_id), Ok(None));
            let closed = TaskState::parse(&task.state).is_some_and(TaskState::closed);
            if made && at_rest {
                match self.update(task_id, false) {
                    Ok(_) => said.push_str(" This task is on the newest version too."),
                    Err(e) => said.push_str(&format!(
                        " This task could not be updated from it: {}.",
                        e.text
                    )),
                }
            } else if made && !closed {
                // Its turn runs: the task is updated when it ends, before anything else goes to it.
                match self.update_after_turn(task_id, "person") {
                    Ok(_) => said.push_str(" This task gets the newest version when the agent's turn ends, before anything else goes to the agent."),
                    Err(e) => said.push_str(&format!(" This task still has the older copy ({}): use Update from {base} once its turn has ended.", e.text)),
                }
            }
            self.emit(
                task_id,
                0,
                "note",
                json!({"text": said, "output": git_words, "base_updated": true}),
            );
        }
        Ok(
            json!({"ok": true, "said": said, "moved": !matches!(moved, worktree::FastForward::UpToDate),
                "merged": matches!(moved, worktree::FastForward::Merged { .. }),
                "kept": match &moved { worktree::FastForward::Replaced { kept, .. } => json!(kept), _ => Value::Null }}),
        )
    }
}

/// What bringing the newest version in did, for a person. `chosen`: they took it over the work finished here.
fn came_in(moved: &worktree::FastForward, chosen: bool) -> String {
    use worktree::FastForward::*;
    match moved {
        UpToDate => "The copy here is the newest version already.".to_string(),
        Moved { count, .. } => format!("Brought in the newest version: {}.", changes(*count)),
        Merged { count, .. } => format!(
            "Brought in the newest version: {}. The work finished here that is not online yet was kept.",
            changes(*count)
        ),
        Replaced { count, kept, .. } if chosen => format!(
            "Brought in the newest version: {}. The work finished here was set aside, not deleted: it is kept as \
             {kept}, and an agent can bring back anything you miss from there.",
            changes(*count)
        ),
        Replaced { count, .. } => format!(
            "Brought in the newest version: {}. The work finished here is in it already.",
            changes(*count)
        ),
    }
}

/// The same in git's words, for Details.
fn moved_git_words(base: &str, upstream: &str, moved: &worktree::FastForward) -> String {
    use worktree::FastForward::*;
    let at = |s: &str| s[..s.len().min(10)].to_string();
    match moved {
        UpToDate => format!("{base} has every commit of {upstream}."),
        Moved { from, to, count } => format!(
            "{base} moved forward to {upstream}: {}, from {} to {}.",
            commits(*count),
            at(from),
            at(to)
        ),
        Merged {
            from,
            to,
            count,
            own,
        } => format!(
            "{upstream} was merged into {base}, which keeps its {}: {} came in, from {} to {}.",
            worktree::own_commits(*own),
            commits(*count),
            at(from),
            at(to)
        ),
        Replaced {
            from,
            to,
            count,
            own,
            kept,
        } => format!(
            "{base} is {upstream} now: {} came in, from {} to {}. Its {} are on the branch {kept}.",
            commits(*count),
            at(from),
            at(to),
            worktree::own_commits(*own)
        ),
    }
}

/// "1 commit", "37 commits".
fn commits(n: u64) -> String {
    if n == 1 {
        "1 commit".to_string()
    } else {
        format!("{n} commits")
    }
}

/// "1 change", "218 changes".
fn changes(n: u64) -> String {
    if n == 1 {
        "1 change".to_string()
    } else {
        format!("{n} changes")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Words of git that mean nothing to someone who does not use it. They belong under Details.
    fn plain(text: &str) {
        for word in ["origin", "main", "commit", "merge", "branch", "fetch"] {
            assert!(!text.to_lowercase().contains(word), "{word} in: {text}");
        }
    }

    #[test]
    fn the_note_says_a_newer_version_is_online_and_git_words_are_details() {
        let text = behind_words(Look::Start, Some(753));
        assert_eq!(
            text,
            "A newer version of this project is online, with 753 changes that the copy here does not have. This task \
             started from the older copy."
        );
        plain(&text);
        plain(&behind_words(Look::Update, Some(1)));
        plain(&behind_words(Look::UpdateUpToDate, Some(9)));
        let text = behind_words(Look::Update, None);
        assert!(text.contains("online, with changes that the copy here does not have."));
        plain(&text);
        assert_eq!(
            behind_git_words("dev", "up/release/2", 1, None),
            "dev is 1 commit behind up/release/2, fetched just now."
        );
    }

    #[test]
    fn what_came_in_is_said_plainly_too() {
        use worktree::FastForward::*;
        let (from, to) = ("a".repeat(40), "b".repeat(40));
        for moved in [
            UpToDate,
            Moved {
                from: from.clone(),
                to: to.clone(),
                count: 3,
            },
            Merged {
                from: from.clone(),
                to: to.clone(),
                count: 3,
                own: 1,
            },
        ] {
            plain(&came_in(&moved, false));
        }
        let kept = worktree::aside_branch("trunk", &from);
        let replaced = Replaced {
            from,
            to,
            count: 37,
            own: 4,
            kept: kept.clone(),
        };
        let landed = came_in(&replaced, false);
        plain(&landed);
        assert!(landed.ends_with("is in it already."), "{landed}");
        let chosen = came_in(&replaced, true);
        plain(&chosen);
        assert!(
            chosen.contains("37 changes") && chosen.contains(&kept),
            "{chosen}"
        );
    }

    #[test]
    fn finished_work_is_named_as_the_person_named_it() {
        assert_eq!(
            work_name("Merge task T28: a possible bug (Workroom)"),
            "a possible bug"
        );
        assert_eq!(work_name("Merge task Two: x"), "Merge task Two: x");
        assert_eq!(work_name("fix the menu"), "fix the menu");
    }
}
