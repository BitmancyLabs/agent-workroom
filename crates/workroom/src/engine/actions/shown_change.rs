//! The item's change that a step showed its agent (`show: [diff]`, `[since_last]`), taken out of the request where a cut
//! turn starts again in the conversation it was shown in. Where it stands is kept as the turn is started (`workflow_kept`)
//! and never read from how the text looks. A request in which it is not found, or whose agent could not read it again by
//! the command it is told, stays whole.

use super::*;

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

/// `request` with a sentence in the place of each kept change that is found in it and `works`, by its two commits and the
/// command. It is looked for from the end: what the person said before may have been put ahead of the request.
fn without(request: &str, kept: &Value, works: impl Fn(&str, &str, &str) -> bool) -> String {
    let mut told = request.to_string();
    let list = |k: &str| kept[k].as_array().into_iter().flatten();
    let number = |v: &Value| v.as_u64().map(|n| n as usize);
    // The last first, so that the places of the others hold.
    for change in list("changes").collect::<Vec<_>>().into_iter().rev() {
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
        if let Some(place) = found.filter(|_| works(base, head, &command)) {
            told.replace_range(place, &format!("The change you were shown here at the start of this turn ({base:.10}..{head:.10}, {files} files) is unchanged and is not sent again: if you no longer have it, `{command}` prints it in your working folder."));
        }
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
    /// The `request` of a turn that `by` started, for its start again in the same conversation: without the change its
    /// step showed, where git's view of the session has it and Workroom lets the command through in a turn with this
    /// `access` without asking anybody.
    pub(in crate::engine) fn without_shown_change(
        &self,
        (task_id, sid): (i64, i64),
        access: Access,
        by: &str,
        request: &str,
    ) -> String {
        let kept = self.flow_kept(task_id, KIND);
        let place = self.git_view_place(task_id, sid);
        let (Some((view, _)), Ok(agent)) = (place, self.agent_of_task(task_id)) else {
            return request.to_string();
        };
        without(request, &kept, |base, head, command| {
            let (tool, command) = (command_tool(agent.protocol()), Some(command));
            let decided = rules::decide(tool, command, &self.grants(task_id), &agent.rules);
            by.starts_with("workflow:")
                && !(access.read_only() && rules::read_only_refuses(tool, command).is_some())
                && matches!(decided, rules::Decision::Allow(_))
                && worktree::view_has_change(&view, base, head)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIFF: &str = "The change:\n\n```diff\n+shown\n```";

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
