//! A person asks for a quick check in their own sentences: the task that makes it, and what its agent is told.

use super::*;

/// The most sentences, and the longest of one: what the trial says of them all fits in the output that is kept.
const MAX_SENTENCES: usize = 12;
const MAX_SENTENCE: usize = 300;

/// The person's sentences, one a line, with the marks of a list taken off.
fn sentences_of(text: &str) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        // The dashes a private key opens and closes with are no mark of a list: the record knows the key by them
        // (`agent::keys`). A line of dashes alone is a divider, and nothing is left of it.
        let edge = ["-----BEGIN ", "-----END "];
        let line = plain(if edge.iter().any(|e| line.starts_with(e)) {
            line
        } else {
            line.trim_start_matches(['-', '*', '•'])
        });
        if line.is_empty() || out.contains(&line) {
            continue;
        }
        if line.chars().count() > MAX_SENTENCE {
            return Err(format!(
                "a sentence has at most {MAX_SENTENCE} characters: write one thing that must be true a line"
            ));
        }
        out.push(line);
    }
    match out.len() {
        0 => Err("write at least one sentence that must be true of the work".into()),
        1..=MAX_SENTENCES => Ok(out),
        n => Err(format!(
            "that is {n} sentences, and a quick check takes at most {MAX_SENTENCES}"
        )),
    }
}

/// What the agent of the task is asked to do.
fn prompt_for(sentences: &[String]) -> String {
    let list: String = sentences.iter().map(|s| format!("- {s}\n")).collect();
    format!(
        "Make a quick check for this project from my own sentences. I do not write code. This must always be true of \
the work:\n\n{list}\n\
Run no command, not even to look at a file: I would be asked to allow it, and I cannot judge one. None is needed. \
Workroom has put {FOLDER}/look.py in place, which reads the files, and it tells you below how the rules are written and \
what the files of this project hold. When your turn is over it tries the check itself, and gives you back what did not \
work.\n\n\
1. Look at what the files hold that my sentences are about: also at how their tables begin (a title line, an empty \
line), what their columns are called, and by which names their totals go, in every file (\"Total\", \"Grand total\", \
\"Summe\"): a rule must know all of them, and say which table it cannot check.\n\
2. Write {FOLDER}/rules.py with your file tools: one entry for each of my sentences, word for word, none left out. Keep \
each rule small. If {FOLDER}/rules.py is there already, change it so that it fits these sentences.\n\
   - What a rule says is read by somebody who writes no code, as a note from a colleague: what is wrong, and what was \
expected. No names of functions, no codes.\n\
   - A sentence that takes a reader's judgement, such as \"sounds friendly\", gets \"cannot\": \"judge\"; one that \
needs the internet, such as whether an outside link still works, gets \"cannot\": \"internet\"; both with why. Never \
stretch a rule to seem to check what it does not.\n\
   - For each rule, name a file of mine that is right, and make up one mistake that somebody could make.\n\n\
Change nothing but {FOLDER}/rules.py. When you are done, Workroom shows me each sentence with its example, its mistake \
and what the check finds in my files as they are, and I decide. Tell me in a few plain sentences what the check looks for, and what it leaves out."
    )
}

impl Engine {
    /// `POST /api/projects/ID/own-words` with `{"text"}`, one sentence a line: make and start the task whose agent
    /// writes the check. Gives the task's number.
    pub fn ask_own_words(self: &Arc<Self>, project_id: i64, body: &Value) -> R<Value> {
        self.persons_project(project_id, "make a quick check for")?;
        let sentences =
            sentences_of(body["text"].as_str().unwrap_or("")).map_err(|why| no(400, why))?;
        let project = self.row("projects", project_id)?;
        let before = kept_in(&project)["task"].as_i64().unwrap_or(0);
        if let Some(t) = self
            .row("tasks", before)
            .ok()
            .filter(|t| !TaskState::is_closed(t))
        {
            return Err(no(
                409,
                format!(
                    "the task “{}” is changing this project's quick check already: tell its agent what to change, or \
                     discard it first",
                    t["title"].as_str().unwrap_or("")
                ),
            ));
        }
        if self.agent_for(project.folder()).rules.edits == agent::rules::Answer::Deny {
            return Err(no(
                409,
                "this project's rules do not let an agent change files, so none can write the check. In its \
                 settings, under “What agents may do”, let them change files, or ask before they do",
            ));
        }
        let task = self.create_task(&json!({
            "project_id": project_id,
            "title": "Make a quick check from my sentences",
            "prompt": prompt_for(&sentences),
            // Edits are of the task's own copy, and the person reviews them before anything is finished. Asking
            // somebody who writes no code about each would tell them nothing.
            "mode": "accept-edits",
        }))?;
        let id = task["id"].as_i64().unwrap_or(0);
        {
            let _one = lock(&CHANGES);
            // The check that is in use stays in use until the new one takes its place.
            let used = kept_in(&self.row("projects", project_id)?)["used"].take();
            // For the record as one text: a private key goes over several lines, which are no key one by one.
            let clean = agent::keys::redact(&sentences.join("\n")).into_owned();
            let kept = json!({"sentences": sentences, "asked": id, "task": id, "shown": null, "yes": "", "used": used});
            self.save_project_setting(
                project_id,
                "UPDATE projects SET own_words = ?1 WHERE id = ?2",
                params![kept.to_string(), project_id],
                "project.own_words",
                json!({"project": project_id, "task": id, "count": sentences.len(), "sentences": clean.lines().collect::<Vec<_>>()}),
            )?;
        }
        // On a workflow of the person's own its first step says what starts.
        if !Self::on_own_workflow(&task) {
            self.start_task(id)?;
        }
        Ok(json!({"task": id}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_agent_is_asked_for_no_command() {
        let said = prompt_for(&["No banned words".into()]);
        assert!(said.contains("\n- No banned words\n") && said.contains("Run no command"));
        assert!(
            !said.contains("python3") && !said.contains("--show"),
            "{said}"
        );
    }

    #[test]
    fn sentences_are_one_a_line_and_not_without_end() {
        assert_eq!(
            sentences_of("- No banned words\n\n  It sounds   friendly \nNo banned words").unwrap(),
            ["No banned words", "It sounds friendly"]
        );
        assert!(sentences_of(" \n- \n").is_err());
        assert!(sentences_of(&"é".repeat(MAX_SENTENCE)).is_ok());
        assert!(sentences_of(&"é".repeat(MAX_SENTENCE + 1)).is_err());
        let many: String = (0..=MAX_SENTENCES).map(|n| format!("s{n}\n")).collect();
        assert!(sentences_of(&many).is_err());
    }

    #[test]
    fn only_the_edges_of_a_private_key_keep_their_dashes() {
        // Put together here, so that no scan of this repository stops on it.
        let edge = |word: &str| format!("-----{word} {}-----", "PRIVATE KEY");
        let (opens, closes) = (edge("BEGIN"), edge("END"));
        let text = format!("No banned words\n-----\n----------\n-----It is short\n- {opens}\nq7Zk2Xw9Lm4R\n{closes}");
        assert_eq!(
            sentences_of(&text).unwrap(),
            [
                "No banned words",
                "It is short",
                &*opens,
                "q7Zk2Xw9Lm4R",
                &*closes
            ]
        );
        assert!(sentences_of("-----\n---").is_err());
    }
}
