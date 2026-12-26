//! Messages from one project to one other that the person always allows: given on the card of such a message
//! (`crossing_person.rs`), listed with a Stop in both projects' settings.
//!
//! A message in such a direction is asked for as ever (`crossing.rs`), and then goes at once instead of waiting on a card.
//! It takes the same steps as one the person allows ([`Engine::cross`]), so every limit is looked at for each message,
//! and what is in the way, or not plain, makes it a card. Nobody saw it, so it releases no limit on chains.
//!
//! A direction belongs to the organization both projects were in when it was given. It ends when the person stops it, or
//! when either project moves (`placing.rs`), and a row that ended never counts again. One look, the sending and Stop are
//! each made under [`ONE_ASK`].
//!
//! Area: Team.

use super::crossing_person::{meant, words, By};
use super::*;

/// The directions that count: not ended, and both projects still in the organization it was given in.
pub(super) fn live(c: &Connection, at: &placing::Placing) -> Result<Vec<Value>, String> {
    let mut rows = open_rows(c)?;
    rows.retain(|d| in_place(d, at));
    Ok(rows)
}

fn open_rows(c: &Connection) -> Result<Vec<Value>, String> {
    db::rows(
        c,
        "SELECT * FROM directions WHERE ended_ts = 0 ORDER BY id",
        [],
    )
}

fn in_place(d: &Value, at: &placing::Placing) -> bool {
    ["from_project", "to_project"]
        .iter()
        .all(|end| at.of_project(d[*end].as_i64().unwrap_or(0)) == d["org"].as_str())
}

/// The number of the one from this project to that one, if it is always allowed.
pub(super) fn allowed(always: &[Value], from: i64, to: i64) -> Option<i64> {
    let found = always
        .iter()
        .find(|d| d["from_project"] == json!(from) && d["to_project"] == json!(to));
    found.and_then(|d| d["id"].as_i64())
}

pub(super) fn counts(c: &Connection, id: i64) -> Result<bool, String> {
    let sql = "SELECT id FROM directions WHERE id = ?1 AND ended_ts = 0";
    Ok(db::one(c, sql, params![id])?.is_some())
}

/// One made ready by [`Engine::new_direction`] counts from now on. 0: there is none.
pub(super) fn begin(c: &Connection, id: i64) -> Result<(), String> {
    let sql = "UPDATE directions SET ended_ts = 0, ended = '' WHERE id = ?1";
    db::exec(c, sql, params![id]).map(|_| ())
}

/// A name without the words an agent puts around one: "the Printer project" is "Printer".
fn bare(name: &str) -> String {
    let all = words(name);
    let kept = all
        .split_whitespace()
        .filter(|w| !["the", "project"].contains(w));
    kept.collect::<Vec<_>>().join(" ")
}

/// Whether an agent's words are a project's name, and not only have it among them.
fn names_it(named: &str, name: &str) -> bool {
    plain(named) == plain(name) || !bare(name).is_empty() && bare(named) == bare(name)
}

/// What becomes of an ask before the person is shown it.
enum Unasked {
    /// Its direction is not always allowed: a card.
    Asks,
    /// It is, or may be, and this is why there is a card all the same.
    AsksFor(String),
    Goes {
        direction: i64,
        project: i64,
        to: i64,
    },
}

impl Engine {
    /// An ask that was just made goes at once, where its direction is always allowed and it is plain where to. The caller
    /// has [`ONE_ASK`]. None: it waits for the person, and says why where the direction is allowed.
    pub(super) fn goes_unasked(&self, id: i64) -> Option<(Value, bool)> {
        let why = match self.where_unasked(id) {
            Ok(Unasked::Asks) => String::new(),
            Ok(Unasked::AsksFor(why)) => why,
            Ok(Unasked::Goes {
                direction,
                project,
                to,
            }) => match self.cross(id, project, to, By::Direction(direction)) {
                Ok(went) => return Some(went),
                Err(e) => e.text,
            },
            Err(e) => e.text,
        };
        let _ = self.db(|c| {
            let sql = "UPDATE crossings SET asks_why = ?2, state = 'open' WHERE id = ?1";
            db::exec(c, sql, params![id, why.trim_end_matches('.')])
        });
        None
    }

    /// Where an ask goes unasked: read off its card, so that nothing goes where the card would not send it.
    fn where_unasked(&self, id: i64) -> R<Unasked> {
        let around = self.around()?;
        let mut ask = self.row("crossings", id)?;
        let sender = self.row("tasks", ask["from_task"].as_i64().unwrap_or(0))?;
        let Some(home) = around.home(&sender) else {
            return Ok(Unasked::Asks);
        };
        if !around
            .always
            .iter()
            .any(|d| d["from_project"] == json!(home))
        {
            return Ok(Unasked::Asks);
        }
        self.fill_card(&mut ask, &around, &self.open_for_crossing()?)?;
        let goals = ask["to"].as_array().cloned().unwrap_or_default();
        let number = |v: &Value| v.as_i64().unwrap_or(0);
        let named = ask["project_named"].as_str().unwrap_or("");
        let reply_to = number(&ask["reply_to"]);
        let mean: Vec<i64> = if reply_to == 0 {
            let names: Vec<(i64, &str)> = goals
                .iter()
                .map(|g| (number(&g["project"]), g["name"].as_str().unwrap_or("")))
                .collect();
            meant(named, &names)
        } else {
            let asked = self.row("messages", reply_to)?;
            let asker = self.row("tasks", number(&asked["from_task"]))?;
            around.home(&asker).into_iter().collect()
        };
        let direction = mean
            .iter()
            .find_map(|to| allowed(&around.always, home, *to));
        let Some(direction) = direction else {
            return Ok(Unasked::Asks);
        };
        let asks = |why: &str| Ok(Unasked::AsksFor(why.to_string()));
        let [project] = mean[..] else {
            return asks("the name it gives could mean more than one of your projects");
        };
        let (to, stopped) = (number(&ask["to_task"]), ask["why"].as_str().unwrap_or(""));
        if !stopped.is_empty() {
            return asks(stopped);
        }
        if reply_to != 0 {
            return match to {
                0 => asks(ask["hint"].as_str().unwrap_or("")),
                _ => Ok(Unasked::Goes {
                    direction,
                    project,
                    to,
                }),
            };
        }
        if !names_it(named, around.name(project)) {
            return asks("the name it gives is not quite that project's");
        }
        let goal = goals.iter().find(|g| g["project"] == json!(project));
        if let Some(why) = goal
            .and_then(|g| g["why"].as_str())
            .filter(|w| !w.is_empty())
        {
            return asks(why);
        }
        if to == 0 {
            return asks("that project has more than one open task it could go to");
        }
        let there = &around.projects[&project];
        if there["lead_on"] == json!(1) && there["lead_task"] != json!(to) {
            return asks("that project's coordinator cannot be given it");
        }
        Ok(Unasked::Goes {
            direction,
            project,
            to,
        })
    }

    /// One that went unasked is given, and both conversations say why the person was not asked. The words name nothing of the
    /// other project: agents read them too.
    pub(super) fn went_unasked(self: &Arc<Self>, m: &Value, ended: bool) {
        for (end, which) in [
            (
                "from_task",
                "A message went to another project without asking you: messages from this project to that one are always allowed.",
            ),
            (
                "to_task",
                "A message came from another project without asking you: messages from that project to this one are always allowed.",
            ),
        ] {
            let Ok(task) = self.task(m[end].as_i64().unwrap_or(0)) else {
                continue;
            };
            let project = match task.lead_of {
                0 => task.project_id,
                led => led,
            };
            self.emit(
                task.id,
                0,
                "note",
                json!({"text": which, "always_allowed": {"project": project}}),
            );
        }
        self.give_across(m, ended);
        self.emit(0, 0, "state", json!({"crossing": m["crossing"]}));
    }

    /// Whether the person let that very message go: it went by no direction. Where that cannot be known, they did not.
    pub(super) fn person_let_go(&self, m: &Value) -> bool {
        self.row("crossings", m["crossing"].as_i64().unwrap_or(0))
            .is_ok_and(|ask| ask["direction"] == json!(0))
    }

    /// A direction the person allows on the card `ask`, in the record. It counts only from [`begin`] on, with their message.
    pub(super) fn new_direction(&self, around: &Around, from: i64, to: i64, ask: i64) -> R<i64> {
        let org = around.at.of_project(from).unwrap_or("");
        let id = self.db(|c| {
            db::insert(
                c,
                "INSERT INTO directions (from_project, to_project, org, crossing, ts, person_id, ended_ts, ended) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?5, 'it was not given')",
                params![from, to, org, ask, now(), people::at_hand()],
            )
        })?;
        let detail =
            json!({"direction": id, "from": {"project": from}, "to": {"project": to}, "ask": ask});
        let subject = format!("project/{from}");
        if let Err(e) = self.rec("person", "message.always", &subject, detail) {
            let _ = self.db(|c| db::exec(c, "DELETE FROM directions WHERE id = ?1", params![id]));
            return Err(no(
                500,
                format!("nothing was allowed: the record could not take it ({e})"),
            ));
        }
        Ok(id)
    }

    /// The message it was given with was not sent: it was not given either. 0: there is none.
    pub(super) fn no_direction(&self, id: i64, from: i64) {
        if id != 0 {
            self.end_direction(id, from, "workroom", "its message could not be sent");
        }
    }

    fn end_direction(&self, id: i64, from: i64, who: &str, why: &str) {
        let ended = self.db(|c| {
            let sql = "UPDATE directions SET ended_ts = ?2, ended = ?3 WHERE id = ?1";
            db::exec(c, sql, params![id, now(), why])
        });
        if let Err(e) = ended {
            eprintln!(
                "workroom: messages of direction {id} could not be stopped: {}",
                e.text
            );
        }
        let detail = json!({"direction": id, "why": why});
        self.happened(
            who,
            "message.always_end",
            &format!("project/{from}"),
            detail,
        );
    }

    /// At a start: a direction whose project is in another organization now, or gone, is over for good. While Workroom runs,
    /// a move ends it at once (`placing.rs`).
    pub(in crate::engine) fn directions_at_start(&self) {
        // One the stop caught before it went or came on a card waits for the person.
        let _ = self.db(|c| {
            let sql = "UPDATE crossings SET state = 'open' WHERE state = ?1";
            db::exec(c, sql, params![GOING])
        });
        let read = self.placed().and_then(|at| Ok((self.db(open_rows)?, at)));
        let Ok((rows, at)) = read else {
            return;
        };
        for d in rows.iter().filter(|d| !in_place(d, &at)) {
            let number = |key: &str| d[key].as_i64().unwrap_or(0);
            let why = "a project moved to another organization";
            self.end_direction(number("id"), number("from_project"), "workroom", why);
        }
    }

    /// What is always allowed from this project (`out`) and to it (`in`), each with the other project, when it was given and
    /// by whom.
    pub fn directions_of(&self, project: i64) -> R<Value> {
        self.project(project)?;
        let around = self.around()?;
        let list = |end: &str, other: &str| -> Vec<Value> {
            let mine = around.always.iter().filter(|d| d[end] == json!(project));
            mine.map(|d| {
                let name = around.name(d[other].as_i64().unwrap_or(0));
                json!({"id": d["id"], "project": d[other], "name": name, "ts": d["ts"], people::FIELD: people::of(d)})
            })
            .collect()
        };
        Ok(
            json!({"out": list("from_project", "to_project"), "in": list("to_project", "from_project")}),
        )
    }

    /// The person stops one, from either of its projects: the next message asks again. It holds as soon as this answers,
    /// also while the record cannot take it, which has it as soon as it can.
    pub fn stop_direction(&self, project: i64, id: i64) -> R<Value> {
        {
            let _one = lock(&ONE_ASK);
            let d = self.row("directions", id)?;
            if ![&d["from_project"], &d["to_project"]].contains(&&json!(project)) {
                return Err(not_found("direction", id));
            }
            if d["ended_ts"] != json!(0) {
                return Ok(json!({"ok": true}));
            }
            self.db(|c| {
                let sql =
                    "UPDATE directions SET ended_ts = ?2, ended = 'you stopped it' WHERE id = ?1";
                db::exec(c, sql, params![id, now()])
            })?;
            let from = d["from_project"].as_i64().unwrap_or(0);
            let detail = json!({"direction": id, "why": "stopped"});
            self.happened(
                "person",
                "message.always_end",
                &format!("project/{from}"),
                detail,
            );
        }
        self.emit(0, 0, "state", json!({"project": project}));
        Ok(json!({"ok": true}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_projects_own_name_is_plain() {
        for (named, name, plain) in [
            ("Printer", "Printer", true),
            (" printer ", "Printer", true),
            ("the Printer project", "Printer", true),
            ("Project X", "project x", true),
            ("Printer supplies", "Printer", false),
            ("anything but the Printer", "Printer", false),
            ("the project", "The Project", true),
            ("the project", "***", false),
            ("", "***", false),
        ] {
            assert_eq!(names_it(named, name), plain, "{named:?} {name:?}");
        }
    }
}
