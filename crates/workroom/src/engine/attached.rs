//! What goes with a message besides its words ([`Extra`]), kept for later and shown: with a message that waits, with a turn
//! that starts later, with an item that waits for room in its workflow (`actions/room.rs`).

use serde_json::{json, Value};

use super::combining::Told;
use super::composer::{Doc, Extra};

impl Extra {
    /// The attachments as they are kept with a queued message. Not a file a turn has saved already: its bytes are the
    /// item's (`composer/item_files.rs`), and the next turn finds it.
    pub(super) fn stored(&self) -> Value {
        json!({
            "images": self.images.iter().map(|(t, d, n)| json!({"type": t, "data": d, "name": n})).collect::<Vec<_>>(),
            "files": self.files.iter().map(|(n, t)| json!({"name": n, "text": t})).collect::<Vec<_>>(),
            "docs": self.docs.iter().filter(|d| d.at.is_empty()).map(|d| json!({"name": d.name, "type": d.kind, "data": d.data, "size": d.size, "of_item": d.of_item})).collect::<Vec<_>>(),
            "marks": self.marks_stored(),
            "after_turn": self.after_turn,
        })
    }

    /// Everything a turn that starts later is to be started with (`restart.rs`, `turn_line.rs`): the attachments, who
    /// handed them on, and what Workroom tells the agent before the prompt.
    pub(super) fn stored_whole(&self) -> Value {
        let mut v = self.stored();
        v["preface"] = json!(self.preface);
        v["by_lead"] = json!(self.by_lead);
        v["ahead"] = json!(self.ahead);
        if self.server_cuts > 0 {
            v["server_cuts"] = json!(self.server_cuts);
        }
        if self.front || self.goes_on {
            v["goes_on"] = json!(true);
        }
        if self.whole {
            v["whole"] = json!(true);
        }
        if let Some(said) = &self.said {
            let said = said.as_deref();
            v["said"] = json!(said.map(|(text, with)| json!([text, with.stored_whole()])));
        }
        if self.fresh {
            v["fresh"] = json!(true);
        }
        self.ask_stored(&mut v);
        v
    }

    /// What Workroom asks for with the turn, put in what is kept of it, and that its words ask to combine: nothing for any
    /// other turn. And what the person said in it, if anything.
    fn ask_stored(&self, v: &mut Value) {
        if !self.heard.is_empty() {
            v["heard"] = json!(self.heard);
        }
        if self.told_combine == Told::Asked {
            v["told_combine"] = json!(true);
        }
        if self.ask != super::writer::Ask::Nothing {
            v["ask"] = json!(self.ask.word());
            v["not_writer"] = json!(self.not_writer);
            v["for_person"] = json!(self.for_person);
        }
    }

    /// That alone, for a cut turn that starts again: what was attached to it was given already. Empty for a turn
    /// Workroom asked nothing with. What the person said that the turn was told is kept too, where this has it (a turn that
    /// a usage limit cut): dropped, the turn gives that back to the item (`actions::said_goes_back`).
    pub(super) fn stored_ask(&self) -> String {
        let mut v = json!({});
        if let Some(Some(said)) = &self.said {
            v["said"] = json!([said.0, said.1.stored_whole()]);
        }
        self.ask_stored(&mut v);
        if v == json!({}) {
            return String::new();
        }
        v.to_string()
    }

    /// What [`Extra::stored_whole`] kept in a row's `extra`; nothing where the row has none.
    pub(super) fn whole_in(row: &Value) -> Extra {
        row["extra"]
            .as_str()
            .and_then(|s| serde_json::from_str(s).ok())
            .map_or_else(Extra::default, |v| Extra::from_whole(&v))
    }

    fn from_whole(v: &Value) -> Extra {
        Extra {
            preface: v["preface"].as_str().unwrap_or("").to_string(),
            ..Extra::from_stored(v)
        }
    }

    /// At most `n` files and pictures, the newest (last added) kept.
    pub(super) fn keep_newest(&mut self, n: usize) {
        while self.images.len() + self.files.len() + self.docs.len() > n {
            // The oldest of each kind goes first: pictures, then text files, then other files.
            if !self.images.is_empty() {
                self.images.remove(0);
            } else if !self.files.is_empty() {
                self.files.remove(0);
            } else {
                self.docs.remove(0);
            }
        }
    }

    /// Another message's attachments put after this one's.
    pub(super) fn add(&mut self, other: Extra) {
        self.images.extend(other.images);
        self.files.extend(other.files);
        self.docs.extend(other.docs);
        self.marks.extend(other.marks);
        self.by_lead |= other.by_lead;
    }

    /// The attachments of a waiting message's row, as its `extra` column keeps them.
    pub(super) fn stored_in(row: &Value) -> Extra {
        row["extra"]
            .as_str()
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
            .map(|v| Extra::from_stored(&v))
            .unwrap_or_default()
    }

    pub(super) fn from_stored(v: &Value) -> Extra {
        let s = |x: &Value, k: &str| x[k].as_str().unwrap_or("").to_string();
        Extra {
            images: v["images"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|x| (s(x, "type"), s(x, "data"), s(x, "name")))
                .collect(),
            files: v["files"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|x| (s(x, "name"), s(x, "text")))
                .collect(),
            docs: v["docs"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|x| Doc {
                    name: s(x, "name"),
                    kind: s(x, "type"),
                    data: s(x, "data"),
                    size: x["size"].as_u64().unwrap_or(0) as usize,
                    of_item: x["of_item"] == json!(true),
                    ..Doc::default()
                })
                .collect(),
            marks: Extra::marks_from(&v["marks"]),
            mentions: Vec::new(),
            preface: String::new(),
            folders: String::new(),
            messages: String::new(),
            woken: Vec::new(),
            woken_back: Default::default(),
            queued: None,
            after_limit: None,
            after_restart: None,
            after_pause: false,
            anew: false,
            server_cuts: v["server_cuts"].as_u64().unwrap_or(0) as u32,
            request: String::new(),
            after_turn: v["after_turn"] == json!(true),
            message: false,
            from_line: false,
            step: String::new(),
            front: false,
            goes_on: v["goes_on"] == json!(true),
            for_person: v["for_person"] == json!(true),
            by_lead: v["by_lead"] == json!(true),
            ask: super::writer::Ask::of(v["ask"].as_str().unwrap_or("")),
            not_writer: v["not_writer"] == json!(true),
            // Until 2026-12-26 a request was joined to the turn that waited (`first`): such a row may wait still.
            told_combine: if v["told_combine"] == json!(true)
                || v["first"]["ask"] == json!(super::writer::Ask::Combine.word())
            {
                Told::Asked
            } else {
                Told::Nothing
            },
            to_combine: String::new(),
            over_ask: false,
            whole: v["whole"] == json!(true),
            fresh: v["fresh"] == json!(true),
            apart: None,
            has_row: false,
            said: v.get("said").map(|said| {
                let text = said[0].as_str()?.to_string();
                Some(Box::new((text, Extra::from_whole(&said[1]))))
            }),
            heard: v["heard"].as_array().cloned().unwrap_or_default(),
            told_again: String::new(),
            ahead: v["ahead"].as_str().map(str::to_string),
        }
    }

    /// What the conversation and the record show of it: names and sizes, never the contents.
    pub fn shown(&self) -> Value {
        let mut list: Vec<Value> = self
            .images
            .iter()
            .map(|(t, d, n)| json!({"name": n, "type": t, "size": d.len() / 4 * 3}))
            .collect();
        list.extend(
            self.files
                .iter()
                .map(|(n, t)| json!({"name": n, "type": "text/plain", "size": t.len()})),
        );
        list.extend(self.docs.iter().map(|d| {
            let mut v = json!({"name": d.name, "type": d.kind, "size": d.size});
            if !d.at.is_empty() {
                v["path"] = json!(d.at);
            }
            if !d.why.is_empty() {
                v["not_saved"] = json!(d.why);
            }
            v
        }));
        Value::Array(list)
    }
}
