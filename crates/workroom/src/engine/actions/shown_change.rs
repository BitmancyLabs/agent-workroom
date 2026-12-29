//! The item's change that a step showed its agent (`show: [diff]`, `[since_last]`), taken out of the request where a cut
//! turn starts again in the conversation it was shown in. Where it stands is kept as the turn is started (`workflow_kept`)
//! and never read from how the text looks. The agent is told the command that prints it or, where it may not run that
//! without asking, the file Workroom wrote it to as the turn was started. A request in which it is not found, or whose
//! agent could read it again by neither, stays whole.

use super::attached_folder::{is_there, kept_out_of_commits, saved_dir, SAVED_DIR};
use super::*;
use rustix::fs::{openat, unlinkat, AtFlags, Mode, OFlags};
use std::io::{Read, Write};

/// The kind under which it is kept: `ends`, how long the request may be (with the person's words, and without them where
/// the turn waited), and each of the `changes` by its place, its length and its digest.
pub(super) const KIND: &str = "shown_change";

/// The change that ends the last of `parts`, from byte `at` of it on; `shown` is what the record says of it.
pub(super) fn last_of(parts: &[String], at: usize, shown: &Value) -> Option<Value> {
    let (last, before) = parts.split_last()?;
    let text = last.get(at..).filter(|_| shown["files"] != 0)?;
    let start = before.iter().map(|p| p.len() + 2).sum::<usize>() + at;
    let base = shown["base"].as_str().or(shown["from"].as_str())?;
    let (len, sha, head) = (text.len(), ledger::hex::sha256_hex(text), &shown["head"]);
    let files = &shown["files"];
    Some(
        json!({"at": start, "len": len, "sha256": sha, "base": base, "head": head, "files": files}),
    )
}

/// The file of the `n`th change a turn was shown, in [`SAVED_DIR`]. No attached file gets a name with `~` (`saved_name`).
fn file_name(n: usize) -> String {
    format!("shown-change~{}.md", n + 1)
}

/// Write the `n`th shown change anew in the task's folder `work`, or with no `text` take it away.
fn put(work: &Path, n: usize, text: Option<&str>) -> Result<(), String> {
    if text.is_none() && !is_there(work) {
        return Ok(());
    }
    let (dir, name) = (saved_dir(work)?, file_name(n));
    let _ = unlinkat(&dir, name.as_str(), AtFlags::empty());
    let Some(text) = text else { return Ok(()) };
    kept_out_of_commits(work)?;
    let new = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let file = openat(&dir, name.as_str(), new, Mode::from_raw_mode(0o644));
    let mut file = std::fs::File::from(file.map_err(|e| e.to_string())?);
    file.write_all(text.as_bytes()).map_err(|e| e.to_string())
}

/// The path of the `n`th shown change's file, where it is a plain file in `work` that holds that `change` still.
fn file_of(work: &Path, n: usize, change: &Value) -> Option<String> {
    let (dir, name) = (is_there(work).then(|| saved_dir(work))?.ok()?, file_name(n));
    let read = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let file = std::fs::File::from(openat(&dir, name.as_str(), read, Mode::empty()).ok()?);
    let plain = file.metadata().is_ok_and(|m| m.is_file());
    let (mut had, most) = (Vec::new(), change["len"].as_u64()? + 1);
    file.take(plain.then_some(most)?)
        .read_to_end(&mut had)
        .ok()?;
    (change["sha256"] == ledger::hex::sha256_hex(&had))
        .then(|| format!("{}/{name}", SAVED_DIR.join("/")))
}

/// `request` with a sentence in the place of each kept change that is found in it and either `works`, by its two commits
/// and the command, or has a `file`. It is looked for from the end: what the person said before may have been put ahead
/// of the request.
fn without(
    request: &str,
    kept: &Value,
    works: impl Fn(&str, &str, &str) -> bool,
    file: impl Fn(usize, &Value) -> Option<String>,
) -> String {
    let mut told = request.to_string();
    let list = |k: &str| kept[k].as_array().into_iter().flatten();
    let number = |v: &Value| v.as_u64().map(|n| n as usize);
    // The last first, so that the places of the others hold.
    let changes: Vec<_> = list("changes").enumerate().collect();
    for (n, change) in changes.into_iter().rev() {
        let found = list("ends").find_map(|end| {
            let behind = number(end)?.checked_sub(number(&change["at"])?)?;
            let at = request.len().checked_sub(behind)?;
            let place = at..at + number(&change["len"])?;
            let digest = ledger::hex::sha256_hex(request.get(place.clone())?);
            (change["sha256"] == digest).then_some(place)
        });
        let text = |k: &str| change[k].as_str().unwrap_or("");
        let (base, head, files) = (text("base"), text("head"), &change["files"]);
        let command = format!("git diff --no-renames {base}..{head}");
        let Some(place) = found else { continue };
        let again = if works(base, head, &command) {
            format!("`{command}` prints it in your working folder.")
        } else if let Some(file) = file(n, change) {
            format!("the file `{file}` in your working folder holds it as you were shown it.")
        } else {
            continue;
        };
        told.replace_range(place, &format!("The change you were shown here at the start of this turn ({base:.10}..{head:.10}, {files} files) is unchanged and is not sent again: if you no longer have it, {again}"));
    }
    told
}

/// The tool an agent asks to run a command with. An "always allow" is for one tool, by its name here.
fn command_tool(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::ClaudeStream => "Bash",
        Protocol::Acp => "acp:execute",
    }
}

impl Engine {
    /// Keep where the `changes` stand in what a turn of `task` is `told`, and each as a file in the task's folder. With
    /// none, what an earlier turn left of these goes. A file that could not be written is not named later (`file_of`).
    pub(super) fn keep_shown_change(
        &self,
        task: &Value,
        told: &str,
        ends: &[usize],
        changes: &[Value],
    ) {
        let task_id = task["id"].as_i64().unwrap_or(0);
        if changes.is_empty() && self.flow_kept(task_id, KIND).is_null() {
            return;
        }
        let work = Path::new(task["worktree"].as_str().unwrap_or(""));
        // `diff` and `since_last`, each at most once in a step.
        for n in 0..2 {
            let text = changes.get(n).and_then(|c| {
                let at = c["at"].as_u64()? as usize;
                told.get(at..at + c["len"].as_u64()? as usize)
            });
            let _ = put(work, n, text);
        }
        let kept = match changes {
            [] => Value::Null,
            _ => json!({"ends": ends, "changes": changes}),
        };
        self.flow_keep(task_id, KIND, &kept);
    }

    /// The `request` of a turn that `by` started, for its start again in the same conversation: without the change its
    /// step showed, where git's view of the session has it and Workroom lets the command through in a turn with this
    /// `access` without asking anybody, or else where the task's folder has its file.
    pub(in crate::engine) fn without_shown_change(
        &self,
        (task_id, sid): (i64, i64),
        access: Access,
        by: &str,
        request: &str,
    ) -> String {
        let place = self.git_view_place(task_id, sid);
        let (Ok(agent), Ok(task), true) = (
            self.agent_of_task(task_id),
            self.row("tasks", task_id),
            by.starts_with("workflow:"),
        ) else {
            return request.to_string();
        };
        let work = Path::new(task["worktree"].as_str().unwrap_or(""));
        let live = lock(&self.live).get(&sid).cloned();
        let sandboxed = !self.has_no_sandbox(task_id);
        let grants = self.grants(task_id);
        let git_refusal = || {
            let (check_work, other) = match live.as_ref() {
                Some(l) => (
                    lock(&l.fence).work_copy().to_path_buf(),
                    !l.shares.is_empty() || !lock(&l.parts).is_empty(),
                ),
                None => (
                    work.to_path_buf(),
                    !self.shares_shown(task_id, &agent).is_empty()
                        || self.tasks_with_parts().contains(&task_id),
                ),
            };
            self.git_look_refusal(None, Some(&check_work), other)
        };
        let works = |base: &str, head: &str, command: &str| {
            let tool = command_tool(agent.protocol());
            let allowed = if access.read_only() && sandboxed {
                matches!(
                    rules::decide_read_only_command(
                        tool,
                        Some(command),
                        &grants,
                        &agent.rules,
                        &git_refusal
                    ),
                    Ok(rules::Decision::Allow(_))
                )
            } else {
                !(access.read_only() && rules::read_only_refuses(tool, Some(command)).is_some())
                    && matches!(
                        rules::decide(tool, Some(command), &grants, &agent.rules),
                        rules::Decision::Allow(_)
                    )
            };
            allowed
                && (place.as_ref())
                    .is_some_and(|(view, _)| worktree::view_has_change(view, base, head))
        };
        without(request, &self.flow_kept(task_id, KIND), works, |n, c| {
            file_of(work, n, c)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIFF: &str = "The change:\n\n```diff\n+shown\n```";

    fn without(told: &str, kept: &Value, works: impl Fn(&str, &str, &str) -> bool) -> String {
        super::without(told, kept, works, |_, _| None)
    }

    #[test]
    fn a_step_that_only_reads_is_told_the_file_only_while_it_holds_the_change_as_shown() {
        let p = crate::engine::finish_line::tests::place("shown-change-file", false);
        let t = p.task("a.txt", "two\n");
        let task = p.e.row("tasks", t).unwrap();
        let parts = ["Read it.".to_string(), format!("Wörds. {DIFF}")];
        let shown = json!({"base": "aaaa", "head": "bbbb", "files": 3});
        let change = last_of(&parts, "Wörds. ".len(), &shown).unwrap();
        let told = format!("{}\n\nEnd.", parts.join("\n\n"));
        let keep = |changes: &[Value]| p.e.keep_shown_change(&task, &told, &[told.len()], changes);
        let again = || {
            p.e.without_shown_change((t, 1), Access::Reads, "workflow:w", &told)
        };
        keep(std::slice::from_ref(&change));
        let name = ".workroom/attachments/shown-change~1.md";
        let file = Path::new(task["worktree"].as_str().unwrap()).join(name);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), DIFF);
        assert_eq!(again(), format!("Read it.\n\nWörds. The change you were shown here at the start of this turn (aaaa..bbbb, 3 files) is unchanged and is not sent again: if you no longer have it, the file `{name}` in your working folder holds it as you were shown it.\n\nEnd."));
        // Other content, longer or not; then a link to the very same bytes, of the file or of its folder; then nothing.
        for other in [DIFF.replace("shown", "other"), format!("{DIFF}\n")] {
            std::fs::write(&file, other).unwrap();
            assert_eq!(again(), told);
        }
        let (folder, away) = (file.parent().unwrap(), p.dir.join("away"));
        std::fs::write(&away, DIFF).unwrap();
        std::fs::remove_file(&file).unwrap();
        std::os::unix::fs::symlink(&away, &file).unwrap();
        assert_eq!(again(), told);
        // Written anew in the link's place, and not through it.
        std::fs::write(&away, "mine").unwrap();
        keep(std::slice::from_ref(&change));
        assert!(again() != told && std::fs::read_to_string(&away).unwrap() == "mine");
        std::fs::rename(folder, p.dir.join("moved")).unwrap();
        assert_eq!(again(), told);
        std::os::unix::fs::symlink(p.dir.join("moved"), folder).unwrap();
        assert_eq!(again(), told);
        std::fs::remove_file(folder).unwrap();
        // A turn that is shown no change leaves neither the entry nor the file.
        keep(&[change]);
        assert!(file.exists());
        keep(&[]);
        assert!(!file.exists() && p.e.flow_kept(t, KIND).is_null());
    }

    #[test]
    fn only_the_shown_change_goes_and_only_where_it_is_found_and_can_be_read_again() {
        // The item's text holds the very same block.
        let item = format!("The item: wörds\n\n{DIFF}\n\nSaid before.\n\n");
        let mut parts = vec!["Read it.".to_string(), format!("{item}{DIFF}")];
        let shown = json!({"from": "aaaa", "head": "bbbb", "files": 3});
        let change = last_of(&parts, item.len(), &shown).unwrap();
        parts.push("The person wrote:\n\nhurry".into());
        let told = parts.join("\n\n");
        let kept = json!({"ends": [told.len()], "changes": [change]});
        let command = "git diff --no-renames aaaa..bbbb";
        // What the person said before the turn began stands ahead of it.
        for ahead in ["", "The person wrote:\n\nfirst\n\n"] {
            let again = without(&format!("{ahead}{told}"), &kept, |_, _, c| c == command);
            let (before, after) = again.split_once("The change you were shown").unwrap();
            assert_eq!(before, format!("{ahead}Read it.\n\n{item}"));
            assert!(after.contains("(aaaa..bbbb, 3 files)") && after.contains(command));
            assert!(after.ends_with("folder.\n\nThe person wrote:\n\nhurry"));
        }
        let other = told.replace("hurry", "hurry up");
        assert_eq!(without(&other, &kept, |_, _, _| true), other, "not found");
        assert_eq!(without(&told, &kept, |_, _, _| false), told, "not readable");
        assert_eq!(without(&told, &Value::Null, |_, _, _| true), told, "none");
        // `git diff` allowed for one program's command tool does not let another's through.
        let (acp, asks) = (command_tool(Protocol::Acp), Default::default());
        for (tool, short) in [("Bash", false), ("acp:execute", true)] {
            let mut grants = [rules::Grant::task(tool)];
            grants[0].prefix = "git diff".into();
            let again = without(&told, &kept, |_, _, c| {
                rules::decide(acp, Some(c), &grants, &asks) != Decision::Ask
            });
            assert_eq!(again != told, short, "{tool}");
        }
    }
}
