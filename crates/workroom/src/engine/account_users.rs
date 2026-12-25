//! Who uses an account (named agents, open items), and what is done with them when it changes or goes: moved to
//! another login, stopped, or started on a new conversation. The accounts themselves are in `accounts.rs`.

use super::*;
use crate::settings::Settings;

impl Engine {
    /// Every named agent and open item of the account `id` moved to the login `to`, before `id` is removed: an agent's
    /// file names `to`'s program and account (its model and thinking level are left to the new program's default
    /// when the program changes), and an item runs as `to` from its next turn, which starts a new conversation. The
    /// login's name, and how many were moved.
    pub(super) fn move_users(
        &self,
        s: &Settings,
        id: &str,
        to: &str,
        users: &[User],
    ) -> R<(String, usize)> {
        if to == id {
            return Err(no(
                400,
                format!("move_to names {id} itself: name another login to move what uses it to"),
            ));
        }
        let (kind, account, name) = match AgentKind::of_default_login(to) {
            Some(k) => (k.word().to_string(), String::new(), k.name().to_string()),
            None => {
                let text = s.account_text(to).ok_or_else(|| {
                    no(
                        400,
                        format!("move_to names {to}, which is no login of this machine"),
                    )
                })?;
                let name = if text.label.is_empty() {
                    to.to_string()
                } else {
                    text.label.clone()
                };
                (text.kind.clone(), to.to_string(), name)
            }
        };
        // The program `to` runs, and whether it is another than `id`'s, as the settings write them.
        let of = |login: &str| {
            let text = s.account_text(login).unwrap_or_default();
            (text.kind, text.program)
        };
        let program = who_runs::program_word(&kind, &of(to).1);
        let was = of(id);
        let other_program = who_runs::program_word(&was.0, &was.1) != program;
        let mut n = 0;
        for u in users {
            if let Some((org, agent)) = &u.agent {
                let mut a = named_agent_file(org, agent).map_err(|e| of_user(u, e))?;
                if other_program {
                    a.model.clear();
                    a.effort.clear();
                }
                a.kind = kind.clone();
                a.account = account.clone();
                self.change_named_agent(org, agent, &a.json())
                    .map_err(|e| of_user(u, e))?;
                n += 1;
            }
        }
        let word = if account.is_empty() {
            kind.clone()
        } else {
            account.clone()
        };
        for t in users.iter().filter_map(|u| u.item) {
            let row = self.row("tasks", t)?;
            // It runs as the account now, or its workflow would give it back to an agent of it.
            let runs = row["kind"] == id;
            let own = who_runs::own_in(&row).is_some_and(|own| own["kind"] == id);
            if !runs && !own {
                continue;
            }
            let project = self.project(row["project_id"].as_i64().unwrap_or(0))?;
            let to = match self.agent_of_kind(project.folder(), &word) {
                Some(agent) => who_runs::RunsAs::of(&word, &agent),
                // Not offered in the project now: the item runs once it is.
                None => who_runs::RunsAs {
                    kind: word.clone(),
                    program: program.clone(),
                    account: word.clone(),
                },
            };
            let reset = self.run_task_as(&row, &to, (runs, own), None)?;
            n += 1;
            let mut said = if runs {
                self.line_moved(t, &to.account);
                format!(
                    "The account {id} was removed, so this item now runs as {name}. Its next turn starts a new \
                     conversation: what was said stays on this page, but the agent is not told it."
                )
            } else {
                format!(
                    "The account {id} was removed, so this item's own agent now runs as {name}. The agent of the \
                     step it is in stays as it is."
                )
            };
            if reset {
                said += " It is another agent program, so the model and thinking level are its own defaults.";
            }
            self.emit(t, 0, "note", json!({ "text": said }));
            self.note(
                t,
                "person",
                "task.account_moved",
                json!({"from": id, "to": word, "model_reset": reset}),
            );
        }
        Ok((name, n))
    }

    /// The account `id` starts another program of the same kind now (`acp`): the named agents of it among `users` keep
    /// no model or thinking level of the old one. One whose kind is no longer the account's is not used until the
    /// person changes its file, which says so, and is left as it is.
    pub(super) fn agents_of_other_program(&self, users: &[User]) -> R<()> {
        for u in users {
            let Some((org, agent)) = &u.agent else {
                continue;
            };
            let mut a = named_agent_file(org, agent).map_err(|e| of_user(u, e))?;
            if a.model.is_empty() && a.effort.is_empty() {
                continue;
            }
            a.model.clear();
            a.effort.clear();
            self.change_named_agent(org, agent, &a.json())
                .map_err(|e| of_user(u, e))?;
        }
        Ok(())
    }

    /// What uses the account `id`: each item not merged or discarded that runs as it or has a conversation of it that
    /// could be resumed, and each named agent whose file names it.
    /// Asked from one organization (`open`), those of the others are marked, and [`told`] only counts them.
    /// An error when the database cannot be read: the rules that ask this refuse then, rather than pass.
    pub(super) fn account_users(&self, id: &str, open: Option<&str>) -> R<Vec<User>> {
        let placed = open.map(|_| self.placed()).transpose()?;
        let mut out: Vec<User> = self
            .db(|c| items_using(c, id))?
            .into_iter()
            .map(|(t, title, working)| User {
                words: if title.is_empty() {
                    format!("item {t}")
                } else {
                    format!("item {t} ({title:?})")
                },
                item: Some(t),
                agent: None,
                working,
                elsewhere: placed.as_ref().is_some_and(|p| p.of_task(t) != open),
            })
            .collect();
        if let Some(root) = crate::orgs::root() {
            for org in crate::orgs::list(&root) {
                for listed in org.agents {
                    if let Some(a) = listed.agent.ok().filter(|a| a.account == id) {
                        out.push(User {
                            words: if org.id == crate::orgs::DEFAULT {
                                format!("the named agent {}", a.id)
                            } else {
                                format!("the named agent {}/{}", org.id, a.id)
                            },
                            item: None,
                            agent: Some((org.id.clone(), a.id.clone())),
                            working: false,
                            elsewhere: open.is_some_and(|open| open != org.id),
                        });
                    }
                }
            }
        }
        Ok(out)
    }

    /// Stop the turn of each item of `users` that is working, and say which. One whose turn cannot be stopped (it ended
    /// meanwhile) is left out.
    pub(super) fn stop_working<'a>(&self, users: &'a [User]) -> Vec<&'a User> {
        users
            .iter()
            .filter(|u| u.working && u.item.is_some_and(|t| self.stop_running(t).is_ok()))
            .collect()
    }

    /// The account `id` became another program (`program`, as `who_runs` says it). Those of `items` that run as it are
    /// cleared here, before the page has its answer, unless that has happened since the file was saved; one that
    /// runs as another now and still has a conversation of the account forgets it, and is told why. Its sandbox
    /// and a program kept ready are made anew at its next turn, as for any change of the agent's settings
    /// (`live_for`, `warm.rs`).
    pub(super) fn start_conversations_afresh(
        &self,
        id: &str,
        program: &str,
        items: &[i64],
        (old, new): (&str, &str),
    ) {
        for &t in items {
            self.settle_switched(t, id, program);
            let cleared = self.forget_conversations(t, id);
            if cleared == 0 {
                continue;
            }
            self.emit(t, 0, "note", json!({"text": format!(
                "The account {id} now runs {new}. {new} cannot pick up the conversation {old} had here, so the next \
                 turn starts a new one: what was said stays on this page, but the agent is not told it."
            )}));
            self.note(
                t,
                "person",
                "session.started_afresh",
                json!({"account": id, "from": old, "to": new, "sessions": cleared}),
            );
        }
    }
}

/// A named agent's file, read to be changed.
fn named_agent_file(org: &str, agent: &str) -> R<crate::agent_files::NamedAgent> {
    let dir = crate::orgs::root()
        .map(|root| crate::orgs::agents_of(&root, org))
        .ok_or_else(|| {
            no(
                409,
                "no place for named agents: set HOME or WORKROOM_CONFIG",
            )
        })?;
    crate::agent_files::load(&dir, agent)
        .map_err(|why| no(409, format!("the named agent {agent}: {why}")))
}

/// The items not merged or discarded that run as the account `id`, have a conversation of it that could be resumed, or
/// were made to run as it and are with the agent of a step of their workflow: each one's id, title, and whether it is
/// working as it now.
fn items_using(c: &Connection, id: &str) -> Result<Vec<(i64, String, bool)>, String> {
    Ok(db::rows(
        c,
        "SELECT * FROM (SELECT id, title, state, (kind = ?1 OR id IN \
         (SELECT task_id FROM sessions WHERE agent = ?1 AND agent_session != '')) AS runs, \
         CASE WHEN json_valid(own_agent) THEN json_extract(own_agent, '$.kind') ELSE '' END AS own \
         FROM seen_tasks WHERE state NOT IN ('merged', 'done', 'discarded')) WHERE runs OR own = ?1 ORDER BY id",
        params![id],
    )?
    .iter()
    .filter_map(|r| {
        Some((
            r["id"].as_i64()?,
            r["title"].as_str().unwrap_or("").to_string(),
            r["state"].as_str() == Some("working") && r["runs"] == 1,
        ))
    })
    .collect())
}

/// One thing that uses an account, in words, with the item it is when it is one.
pub(super) struct User {
    pub(super) words: String,
    pub(super) item: Option<i64>,
    /// A named agent's organization and id, when it is one.
    pub(super) agent: Option<(String, String)>,
    pub(super) working: bool,
    /// It is in another organization than the one it is asked from.
    pub(super) elsewhere: bool,
}

/// What uses an account, in words: each by its own, and of other organizations only how many.
pub(super) fn told<'a>(users: impl IntoIterator<Item = &'a User>) -> Vec<String> {
    let (away, here): (Vec<&User>, Vec<&User>) = users.into_iter().partition(|u| u.elsewhere);
    let mut words: Vec<String> = here.into_iter().map(|u| u.words.clone()).collect();
    match away.len() {
        0 => {}
        1 => words.push("an item or agent of another organization".into()),
        n => words.push(format!("{n} items and agents of other organizations")),
    }
    words
}

/// What went wrong with one of them, which names it: of another organization's only that it did.
fn of_user(user: &User, refusal: Refusal) -> Refusal {
    match user.elsewhere {
        true => no(
            refusal.status,
            "an agent of another organization could not be changed: open that organization to see what is wrong with it",
        ),
        false => refusal,
    }
}

#[cfg(test)]
mod tests {
    use super::super::accounts::project_paths;
    use super::*;

    #[test]
    fn a_database_that_cannot_be_read_is_an_error_not_an_empty_list() {
        let c = Connection::open_in_memory().unwrap();
        assert!(project_paths(&c).is_err());
        assert!(items_using(&c, "b").is_err());
        c.execute_batch(crate::db::SCHEMA).unwrap();
        crate::db::migrate(&c).unwrap();
        assert_eq!(project_paths(&c).unwrap(), Vec::<PathBuf>::new());
        assert!(items_using(&c, "b").unwrap().is_empty());
    }
}
