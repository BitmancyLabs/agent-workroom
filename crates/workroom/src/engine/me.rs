//! What the person at hand is called: the page asks once, and they say or change it in Settings at any time.
//!
//! The name is in their row alone (`crate::people`). The record says that they changed it, never what it is or was, and
//! no agent is told it: what an agent reads says "the person", which is all it needs while one person asks.
//!
//! Area: Base.

use super::*;

impl Engine {
    /// Of the person this request is from: `name`, empty when not said, and `ask`, whether the page is to ask for it. In
    /// `GET /api/state`.
    pub fn person_called(&self) -> R<Value> {
        let id = people::at_hand();
        let (name, ask) = self.db(|c| people::name_of(c, &id))?.unwrap_or_default();
        Ok(json!({"name": name, "ask": ask}))
    }

    /// The names of everybody else who has said one, by their ids, also of who was removed: the page puts them to the
    /// record's steps, which have the id alone. In `GET /api/state`, as `others`.
    pub fn others_called(&self) -> R<Value> {
        let id = people::at_hand();
        let named = self.db(|c| people::others(c, &id))?;
        Ok(json!(named.into_iter().collect::<BTreeMap<_, _>>()))
    }

    /// `POST /api/me` with `{"name"}`: what they are called from now on; an empty one takes the name away.
    pub fn say_name(&self, body: &Value) -> R<Value> {
        let text = body["name"]
            .as_str()
            .ok_or_else(|| bad_input("send {\"name\": \"...\"}"))?;
        let name = people::as_name(text).map_err(bad_input)?;
        let changed = self.person_called()?["name"] != json!(name);
        self.keep_name(Some(&name))?;
        if changed {
            self.happened("person", "person.name", "page", json!({}));
        }
        self.me_now()
    }

    /// `POST /api/me/later`: the page does not ask this person again.
    pub fn name_later(&self) -> R<Value> {
        self.keep_name(None)?;
        self.me_now()
    }

    fn keep_name(&self, name: Option<&str>) -> R<()> {
        let id = people::at_hand();
        match self.db(|c| people::keep_name(c, &id, name))? {
            true => Ok(()),
            false => Err(no(
                409,
                "Workroom does not know who you are just now: load the page again",
            )),
        }
    }

    /// The answer to a change, which the other open pages read again.
    fn me_now(&self) -> R<Value> {
        self.emit(0, 0, "state", json!({"me": true}));
        Ok(json!({"me": self.person_called()?}))
    }
}
