//! The end of an update that left something for the task's agent: it is asked, and the conversation says so.
//!
//! Area: Finish.

use super::*;

impl Engine {
    /// Who is asked, and how it began: the turn that began or what it waits for, or else why it could not start. The
    /// caller must not hold the task's start: that of the agent takes it.
    pub(super) fn ask_to_combine(
        self: &Arc<Self>,
        asked: &Asked,
        found: &ToCombine,
    ) -> R<(String, R<i64>)> {
        let (task_id, by) = (asked.task_id, asked.by);
        let text = found.ask_instead.clone().map_or_else(
            || found.text.clone(),
            |ask| combining::with_more(ask, &found.parts.told()),
        );
        // Who that is, where the task goes through several agents (`writer.rs`).
        let agent = self.who_is_asked(task_id)?;
        // An Update they pressed, or work of theirs that goes in with Finish: not what an agent or a workflow asked for.
        let for_person = by == "person" || by == finish_combine::FOR_THE_LINE;
        let started = self.ask_writer(task_id, &text, writer::Ask::Combine, for_person);
        Ok((agent, started))
    }

    /// Said once it is known whether the agent has begun.
    pub(super) fn say_who_combines(
        &self,
        task_id: i64,
        found: ToCombine,
        agent: &str,
        started: &R<i64>,
    ) {
        // The two versions are combined already, and only the command that writes the made files did not work.
        let only_unmade = found.ask_instead.is_some();
        let (mut files, open, who, parts) = (found.files, found.open, found.who, found.parts);
        let whose: Vec<String> = parts.clashes.iter().map(|c| c.who.clone()).collect();
        let who = match (files.is_empty(), whose.is_empty()) {
            (_, true) => who,
            (true, _) => whose.join(". "),
            _ => format!("{who}. {}", whose.join(". ")),
        };
        files.extend(parts.files());
        let doing = versions::doing(&files, &open);
        let (why, does, to_do) = if only_unmade {
            let it = files.join(", ");
            (
                String::new(),
                format!("sees to {it}"),
                format!("see to {it}"),
            )
        } else {
            (
                format!("{who}. {}", doing.found),
                doing.does.to_string(),
                doing.to_do.to_string(),
            )
        };
        let then = match started {
            Ok(turn_line::IN_LINE) => Some(format!(
                "{agent} waits in line, and {does} when its turn comes."
            )),
            Ok(restart::HELD) => Some(format!("{agent} {does} once Workroom has restarted.")),
            // The note on the command said already that the agent is asked.
            Ok(_) if only_unmade => None,
            Ok(_) => Some(format!("{agent} is {}.", doing.now)),
            Err(e) => Some(format!("{agent} could not start to {to_do}: {}.", e.text)),
        };
        if let Some(then) = then {
            self.emit(
                task_id,
                0,
                "note",
                // `begun`: the agent has the versions now, so a question about them that stood before is over.
                json!({"text": format!("{why}{then}"), "combine": files, "begun": matches!(started, Ok(turn) if *turn > 0)}),
            );
        }
    }
}
