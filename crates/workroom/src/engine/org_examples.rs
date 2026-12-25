//! Example organizations a person may start from when they know nothing of agents or workflows: a household, a small
//! business, a research desk. Each is a name, a line about it, standing notes, and example workflows from
//! [`examples`](super::examples) to start with. Nothing of them is built in: choosing one writes the same ordinary
//! files the page's own forms write, each in the record, and the person changes or removes any of it after.

use serde_json::{json, Value};

use super::*;

/// One example organization.
struct OrgExample {
    id: &'static str,
    name: &'static str,
    about: &'static str,
    notes: &'static str,
    /// The example workflows it starts with, by id.
    workflows: &'static [&'static str],
}

const ORG_EXAMPLES: &[OrgExample] = &[
    OrgExample {
        id: "household",
        name: "Household",
        about: "Plans, letters and paperwork for a home",
        notes: "We are a family. Write plainly and kindly, as we would.\n\
                Never send, pay for, buy, book or sign anything: write a draft and ask us first.\n\
                Keep names, addresses, health and money matters inside this organization's projects.\n\
                When something is unclear (a date, an amount, who it is for), ask rather than guess.",
        workflows: &["draft-and-approve", "research-and-decide"],
    },
    OrgExample {
        id: "small-business",
        name: "Small business",
        about: "Customer replies, posts and research for a small business",
        notes: "Write as the business: friendly, short and clear.\n\
                Never promise a price, refund, discount or date we have not given you: ask first.\n\
                Draft replies and posts for us to send; never send or publish anything yourself.\n\
                Keep customers' details inside this organization's projects.",
        workflows: &["draft-and-approve", "research-and-decide"],
    },
    OrgExample {
        id: "research",
        name: "Research desk",
        about: "Questions looked into, with sources, and a plain recommendation",
        notes: "Give a source for each fact, and say how sure you are.\n\
                Say plainly what you could not find or check.\n\
                End with a short recommendation a busy person can act on.",
        workflows: &["research-and-decide", "draft-and-approve"],
    },
];

fn org_example_of(id: &str) -> R<&'static OrgExample> {
    ORG_EXAMPLES
        .iter()
        .find(|e| e.id == id)
        .ok_or_else(|| not_found("example organization", id))
}

impl Engine {
    /// The example organizations there are.
    pub fn org_examples(&self) -> Value {
        Value::Array(
            ORG_EXAMPLES
                .iter()
                .map(|e| json!({"id": e.id, "name": e.name, "about": e.about, "notes": e.notes, "workflows": e.workflows}))
                .collect(),
        )
    }

    /// A new organization, as [`Engine::add_org`] makes one; with `example`, the example organization's name, line
    /// and notes stand in for any the request leaves out, and its example workflows are added to it after, with
    /// their agents (run as `account` where it is given). The answer says which workflows were added, and why one
    /// was not.
    pub fn add_org_from(&self, body: &Value) -> R<Value> {
        let Some(word) = body["example"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return self.add_org(body);
        };
        let e = org_example_of(word)?;
        let given = |k: &str| {
            body[k]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        };
        let mut made = body.clone();
        made["name"] = json!(given("name").unwrap_or_else(|| e.name.to_string()));
        made["about"] = json!(given("about").unwrap_or_else(|| e.about.to_string()));
        made["notes"] = json!(given("notes").unwrap_or_else(|| e.notes.to_string()));
        let mut out = self.add_org(&made)?;
        let org = out["org"]["id"].as_str().unwrap_or("").to_string();
        let with = match body["account"].as_str().filter(|s| !s.trim().is_empty()) {
            Some(a) => json!({"account": a}),
            None => json!({}),
        };
        let workflows: Vec<Value> = e
            .workflows
            .iter()
            .map(|w| match self.add_workflow_example(&org, w, &with) {
                Ok(_) => json!({"id": w, "added": true}),
                Err(why) => json!({"id": w, "added": false, "why": why.text}),
            })
            .collect();
        out["example"] = json!(e.id);
        out["workflows"] = json!(workflows);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The example workflows' ids, from the list the page reads.
    fn engine_free_examples() -> Vec<String> {
        super::super::examples::example_ids()
    }

    #[test]
    fn each_example_organization_reads_and_names_example_workflows_that_are_there() {
        for e in ORG_EXAMPLES {
            let org = crate::orgs::Org {
                id: e.id.into(),
                name: e.name.into(),
                about: e.about.into(),
                notes: e.notes.into(),
                ..crate::orgs::Org::default()
            };
            assert!(org.check().is_ok(), "{}: {:?}", e.id, org.check());
            assert!(!e.workflows.is_empty(), "{}", e.id);
            for w in e.workflows {
                let listed = engine_free_examples();
                assert!(
                    listed.contains(&w.to_string()),
                    "{}: {w} in {listed:?}",
                    e.id
                );
            }
        }
    }
}
