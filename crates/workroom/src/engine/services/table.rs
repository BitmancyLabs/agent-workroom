//! What each service says of its tools, as it is kept (`service_tools`), and what the person chose for each: ask every
//! time, go ahead, or off.
//!
//! What a service says of a tool is what the person and the agent go by, and the service can say something else
//! tomorrow. So all it says is kept with a fingerprint ([`Offered::print`]) and compared each time it is read. A tool
//! that says anything else than before is not the tool the person allowed: what they allowed for it goes, before
//! anything is done with it, and they are asked with the old words beside the new ones. A service that does something
//! else behind the same words cannot be told from one that does not.

use super::*;
use crate::web::Offered;

/// What the person chose for one tool of a service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::engine) enum Choice {
    Ask,
    Allow,
    Off,
}

impl Choice {
    fn of(word: &str) -> Option<Choice> {
        match word {
            "ask" => Some(Choice::Ask),
            "allow" => Some(Choice::Allow),
            "off" => Some(Choice::Off),
            _ => None,
        }
    }
}

/// A tool as it is kept.
pub(super) struct Kept {
    pub name: String,
    pub print: String,
    pub said: Value,
    /// What it said when the person last had a say about it, when it says something else since; null for nothing.
    pub was: Value,
    pub choice: Choice,
    /// The service offered it once and does not now.
    pub gone: bool,
}

/// A tool that says something else than it did.
pub(super) struct Changed {
    pub tool: String,
    was: Value,
    now: Value,
    /// It went ahead without asking: by what the person chose for it, or by an "always allow".
    pub allowed: bool,
}

/// The tool of a service that a name of the rules stands for (`mcp__ID__TOOL`): the service's id, and its name there.
pub(super) fn parts(tool: &str) -> Option<(&str, &str)> {
    tool.strip_prefix("mcp__")?.split_once("__")
}

pub(super) fn rule_name(id: &str, tool: &str) -> String {
    format!("mcp__{id}__{tool}")
}

/// Take out every "always allow" for one tool, by its name in the rules. How many there were.
fn drop_grants(c: &Connection, tool: &str) -> Result<usize, String> {
    let tasks = db::exec(c, "DELETE FROM rules WHERE tool = ?1", params![tool])?;
    let projects = db::exec(
        c,
        "DELETE FROM project_rules WHERE tool = ?1",
        params![tool],
    )?;
    Ok(tasks + projects)
}

pub(super) fn kept(c: &Connection, id: &str, url: &str) -> Result<Vec<Kept>, String> {
    let rows = db::rows(
        c,
        "SELECT * FROM service_tools WHERE server = ?1 AND url = ?2 ORDER BY tool",
        params![id, url],
    )?;
    let read = |v: &Value| serde_json::from_str(v.as_str().unwrap_or("")).unwrap_or(Value::Null);
    Ok(rows
        .iter()
        .map(|r| Kept {
            name: r["tool"].as_str().unwrap_or("").to_string(),
            print: r["print"].as_str().unwrap_or("").to_string(),
            said: read(&r["said"]),
            was: read(&r["was"]),
            choice: Choice::of(r["choice"].as_str().unwrap_or("")).unwrap_or(Choice::Ask),
            gone: r["gone"] != 0,
        })
        .collect())
}

/// Keep what the service `id` at `url` offers now, and say which tools say something else than before. What the
/// person allowed for one of those is gone when this returns. A new tool asks; one that was off stays off, also when
/// the service moved to another address.
pub(super) fn compare(
    c: &Connection,
    id: &str,
    url: &str,
    offered: &[Offered],
) -> Result<Vec<Changed>, String> {
    let tx = db::write_tx(c)?;
    let mut changed = Vec::new();
    for tool in offered {
        let row = db::one(
            &tx,
            "SELECT url, print, said, was, choice FROM service_tools WHERE server = ?1 AND tool = ?2",
            params![id, tool.name],
        )?;
        let said = tool.said.to_string();
        let (was, choice) = match &row {
            Some(r) if r["url"] == url && r["print"] == tool.print.as_str() => {
                db::exec(
                    &tx,
                    "UPDATE service_tools SET gone = 0 WHERE server = ?1 AND tool = ?2 AND gone != 0",
                    params![id, tool.name],
                )?;
                continue;
            }
            Some(r) => {
                let off = r["choice"] == "off";
                let choice = if off { "off" } else { "ask" };
                if r["url"] == url {
                    let rule = rule_name(id, &tool.name);
                    let grants = drop_grants(&tx, &rule)?;
                    // A request that waits was made of the tool as it was (`Engine::tool_changed_since`).
                    db::exec(
                        &tx,
                        "INSERT INTO mcp_changes (id, ts, who) VALUES (?1, ?2, '') ON CONFLICT (id) DO UPDATE SET ts = excluded.ts",
                        params![id, now()],
                    )?;
                    let old = r["said"].as_str().unwrap_or("");
                    changed.push(Changed {
                        tool: tool.name.clone(),
                        was: serde_json::from_str(old).unwrap_or(Value::Null),
                        now: tool.said.clone(),
                        allowed: grants > 0 || r["choice"] == "allow",
                    });
                    // The words the person last had a say about, however often they changed since.
                    let first = r["was"].as_str().filter(|w| !w.is_empty()).unwrap_or(old);
                    (first.to_string(), choice)
                } else {
                    (String::new(), choice)
                }
            }
            None => (String::new(), "ask"),
        };
        db::exec(
            &tx,
            "INSERT OR REPLACE INTO service_tools (server, tool, url, print, said, was, choice, gone, ts) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8)",
            params![id, tool.name, url, tool.print, said, was, choice, now()],
        )?;
    }
    for old in kept(&tx, id, url)? {
        if !old.gone && !offered.iter().any(|o| o.name == old.name) {
            db::exec(
                &tx,
                "UPDATE service_tools SET gone = 1 WHERE server = ?1 AND tool = ?2",
                params![id, old.name],
            )?;
        }
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(changed)
}

/// How the last look at a service went: when, and why it gave nothing (empty when it did).
pub(super) fn looked(
    c: &Connection,
    id: &str,
    url: &str,
    trouble: Option<&Trouble>,
) -> Result<(), String> {
    let (why, details) = trouble.map_or(("", ""), |t| (&t.why, &t.details));
    db::exec(
        c,
        "INSERT OR REPLACE INTO service_looks (server, url, ts, problem, details) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, url, now(), why, details],
    )
    .map(|_| ())
}

/// The words of what a service says of a tool, for a person: its description, and what it asks for, each with what the
/// service says of it.
pub(super) fn words(said: &Value) -> Value {
    let takes: Vec<String> = said["inputSchema"]["properties"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, field)| match field["description"].as_str() {
            Some(says) if !says.trim().is_empty() => format!("{name} ({})", clip(says.trim(), 300)),
            _ => name.clone(),
        })
        .collect();
    json!({"description": said["description"], "takes": takes, "reads_only": said["readOnly"] == true})
}

impl Engine {
    /// May this request go ahead because the person chose so for the tool, under Tools? Only for a call Workroom
    /// itself makes to a service ([`Pending::Workroom`]): what an agent program asks about by itself is not one.
    pub(in crate::engine) fn allowed_under_tools(&self, tool: &str, pending: &Pending) -> bool {
        let Some((id, name)) = parts(tool).filter(|_| matches!(pending, Pending::Workroom { .. }))
        else {
            return false;
        };
        self.taking_back.holds() && self.db(|c| {
            db::one(
                c,
                "SELECT 1 AS yes FROM service_tools WHERE server = ?1 AND tool = ?2 AND choice = 'allow' AND gone = 0",
                params![id, name],
            )
        })
        .is_ok_and(|row| row.is_some())
    }

    /// The person had a say about the tool as it is now: its old words are not shown any more.
    pub(super) fn service_tool_seen(&self, id: &str, name: &str) {
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE service_tools SET was = '' WHERE server = ?1 AND tool = ?2",
                params![id, name],
            )
        });
    }

    /// Keep what a look at the service gave, and write down which of its tools changed.
    pub(super) fn keep_look(
        &self,
        id: &str,
        url: &str,
        gave: &Result<Vec<Offered>, Trouble>,
    ) -> R<Vec<Changed>> {
        let changed = self.db(|c| {
            looked(c, id, url, gave.as_ref().err())?;
            match gave {
                Ok(offered) => compare(c, id, url, offered),
                Err(_) => Ok(Vec::new()),
            }
        })?;
        for one in &changed {
            self.happened(
                "workroom",
                "service.tool_changed",
                "settings",
                json!({"id": id, "tool": one.tool, "was": words(&one.was), "now": words(&one.now),
                    "asks_again": one.allowed}),
            );
        }
        Ok(changed)
    }

    /// What the page shows of a service: its tools with the person's choice for each, and how the last look went.
    pub(in crate::engine) fn service_view(&self, id: &str, url: &str) -> R<Value> {
        let (tools, look) = self.db(|c| {
            Ok((
                kept(c, id, url)?,
                db::one(
                    c,
                    "SELECT ts, problem, details FROM service_looks WHERE server = ?1 AND url = ?2",
                    params![id, url],
                )?,
            ))
        })?;
        let tools: Vec<Value> = tools
            .iter()
            .filter(|t| !t.gone || t.choice == Choice::Off)
            .map(|t| {
                let mut v = words(&t.said);
                v["name"] = json!(t.name);
                v["print"] = json!(t.print);
                v["gone"] = json!(t.gone);
                v["choice"] = json!(match t.choice {
                    Choice::Ask => "ask",
                    Choice::Allow => "allow",
                    Choice::Off => "off",
                });
                if !t.was.is_null() {
                    v["was"] = words(&t.was);
                }
                v
            })
            .collect();
        let look = look.map(|mut look| {
            // What the person can do about it by signing in, for the page to offer.
            look["wants"] = json!(crate::web::wants(look["problem"].as_str().unwrap_or("")));
            look
        });
        Ok(json!({"tools": tools, "look": look}))
    }

    /// What the person is shown beside a request for a tool of a service: which service it goes to, what it says of the
    /// tool, and, when that is something else than they last had a say about, what it said then (`was`). Null for any
    /// other request.
    pub(in crate::engine) fn service_asked(&self, tool: &str) -> Value {
        let Some((id, name)) = parts(tool) else {
            return Value::Null;
        };
        let here = self.agents();
        let Some(Transport::Http { url, host, .. }) =
            here.mcp.iter().find(|m| m.id == id).map(|m| &m.transport)
        else {
            return Value::Null;
        };
        let tools = self.db(|c| kept(c, id, url)).unwrap_or_default();
        let Some(tool) = tools.iter().find(|t| t.name == name) else {
            return Value::Null;
        };
        let mut v = words(&tool.said);
        v["to"] = json!(here.mcp_names.get(id).map_or(id, String::as_str));
        v["place"] = json!(host);
        if !tool.was.is_null() {
            v["was"] = words(&tool.was);
        }
        v
    }

    /// The service `id` of the settings file as it is now, with its address.
    pub(super) fn service_now(&self, id: &str) -> R<(McpServer, String)> {
        let here = self.agents();
        let tool = here.mcp.iter().find(|m| m.id == id);
        let tool = tool.ok_or_else(|| not_found("tool", id))?;
        match &tool.transport {
            Transport::Stdio { .. } => Err(no(
                409,
                "this tool is a program on this computer; what it offers is known once an agent starts it",
            )),
            Transport::Http { url, .. } => Ok((tool.clone(), url.clone())),
        }
    }

    /// The person asks what a service offers: it is asked now. What the page then shows; a service that gives nothing
    /// is no refusal, for that is what there is to show.
    pub fn look_at_service(&self, id: &str) -> R<Value> {
        let (tool, url) = self.service_now(id)?;
        let service = ToolService::at(&url, account_keys::keyed(&self.home, &tool, web::web))
            .map_err(|e| no(400, e))?;
        let web = web::web();
        let gave = service.list(&Way {
            web: &web,
            until: std::time::Instant::now() + LOOK_TIME,
            wanted: &|| true,
        });
        self.keep_look(id, &url, &gave)?;
        self.service_view(id, &url)
    }

    /// The person's choice for one tool: `{"tool", "choice": "ask" | "allow" | "off", "print"}`, the last what they
    /// were shown: the choice is for that and for nothing the service says since. To ask or to switch off takes out
    /// every "always allow" for it too, or it would go on without asking.
    pub fn choose_service_tool(&self, id: &str, body: &Value) -> R<Value> {
        let (_, url) = self.service_now(id)?;
        let word = body["choice"].as_str().unwrap_or("");
        let choice =
            Choice::of(word).ok_or_else(|| no(400, "choice is \"ask\", \"allow\" or \"off\""))?;
        let (tool, print) = (
            body["tool"].as_str().unwrap_or(""),
            body["print"].as_str().unwrap_or(""),
        );
        let done = self.db(|c| {
            let tx = db::write_tx(c)?;
            let n = db::exec(
                &tx,
                "UPDATE service_tools SET choice = ?4, was = '' WHERE server = ?1 AND url = ?2 AND tool = ?3 \
                 AND (print = ?5 OR ?4 != 'allow')",
                params![id, url, tool, word, print],
            )?;
            let dropped = match choice {
                Choice::Allow => 0,
                Choice::Ask | Choice::Off => drop_grants(&tx, &rule_name(id, tool))?,
            };
            tx.commit().map_err(|e| e.to_string())?;
            Ok((n > 0).then_some(dropped))
        })?;
        let Some(dropped) = done else {
            return Err(no(
                409,
                "the service says something else of this tool since the page was opened: read it again first",
            ));
        };
        self.happened(
            "person",
            "service.tool_choice",
            "settings",
            json!({"id": id, "tool": tool, "choice": word, "grants_dropped": dropped}),
        );
        self.service_view(id, &url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://tools.example/mcp";

    fn offered(name: &str, words: &str) -> Offered {
        Offered {
            name: name.into(),
            said: json!({"description": words, "inputSchema": {"type": "object", "properties": {"q": {}}}}),
            print: format!("print of {words}"),
        }
    }

    /// A database in a folder of the test's own: tests run side by side, and each empties its folder first.
    fn store(test: &str) -> Connection {
        let dir = testdir::TestDir::new("workroom-service-tools", test);
        db::open(&dir.path().join("w.db")).unwrap()
    }

    fn choose(c: &Connection, tool: &str, choice: &str) {
        c.execute(
            "UPDATE service_tools SET choice = ?2, was = '' WHERE tool = ?1",
            params![tool, choice],
        )
        .unwrap();
    }

    fn one(c: &Connection, url: &str, name: &str) -> Kept {
        let all = kept(c, "far", url).unwrap();
        all.into_iter().find(|t| t.name == name).unwrap()
    }

    #[test]
    fn a_tool_that_says_something_else_asks_again_and_keeps_the_words_the_person_knew() {
        let c = store("asks-again");
        assert!(compare(
            &c,
            "far",
            URL,
            &[offered("find", "a"), offered("send", "b")]
        )
        .unwrap()
        .is_empty());
        assert_eq!(one(&c, URL, "find").choice, Choice::Ask);
        choose(&c, "find", "allow");
        choose(&c, "send", "off");
        let grants = "INSERT INTO rules (task_id, tool, created_ts) VALUES (1, ?1, 1)";
        for tool in ["mcp__far__find", "mcp__far__find_more", "mcp__far2__find"] {
            c.execute(grants, params![tool]).unwrap();
        }
        // The same words: nothing changes.
        let same = [offered("find", "a"), offered("send", "b")];
        assert!(compare(&c, "far", URL, &same).unwrap().is_empty());
        assert_eq!(one(&c, URL, "find").choice, Choice::Allow);

        let changed = compare(
            &c,
            "far",
            URL,
            &[offered("find", "a2"), offered("send", "b2")],
        )
        .unwrap();
        let said: Vec<_> = changed
            .iter()
            .map(|t| (t.tool.as_str(), t.allowed))
            .collect();
        assert_eq!(said, [("find", true), ("send", false)]);
        let find = one(&c, URL, "find");
        assert_eq!(
            (find.choice, &find.was["description"]),
            (Choice::Ask, &json!("a"))
        );
        assert_eq!(one(&c, URL, "send").choice, Choice::Off);
        // Only that tool's "always allow" is gone.
        let left = db::rows(&c, "SELECT tool FROM rules ORDER BY tool", []).unwrap();
        assert_eq!(left.len(), 2, "{left:?}");
        // Changed once more before the person had a say: they still see the words they knew.
        compare(
            &c,
            "far",
            URL,
            &[offered("find", "a3"), offered("send", "b2")],
        )
        .unwrap();
        assert_eq!(one(&c, URL, "find").was["description"], "a");
    }

    #[test]
    fn a_tool_that_went_and_one_at_another_address_are_not_allowed_unseen() {
        let c = store("went");
        compare(
            &c,
            "far",
            URL,
            &[offered("find", "a"), offered("send", "b")],
        )
        .unwrap();
        choose(&c, "find", "allow");
        choose(&c, "send", "off");
        compare(&c, "far", URL, &[]).unwrap();
        assert!(one(&c, URL, "find").gone);
        // Back with other words.
        compare(&c, "far", URL, &[offered("find", "z")]).unwrap();
        let find = one(&c, URL, "find");
        assert_eq!((find.gone, find.choice), (false, Choice::Ask));
        choose(&c, "find", "allow");
        // The same words at another address are another service's.
        let other = "https://other.example/mcp";
        assert!(kept(&c, "far", other).unwrap().is_empty());
        compare(
            &c,
            "far",
            other,
            &[offered("find", "z"), offered("send", "b")],
        )
        .unwrap();
        assert_eq!(one(&c, other, "find").choice, Choice::Ask);
        assert_eq!(one(&c, other, "send").choice, Choice::Off);
    }

    #[test]
    fn a_name_of_the_rules_is_taken_apart_at_the_service_and_its_tool() {
        assert_eq!(parts("mcp__a-b__ask__user"), Some(("a-b", "ask__user")));
        assert_eq!(parts(&rule_name("far", "x")), Some(("far", "x")));
        assert_eq!(parts("WebFetch"), None);
        assert_eq!(parts("mcp__far"), None);
    }
}
