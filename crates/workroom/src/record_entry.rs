//! An entry of the record as this program writes it: its detail with every sign-in token taken out, and one entry
//! appended by a command that runs beside the engine or without it.

use std::path::Path;

use ledger::json::{Map as LMap, Value as LValue};
use ledger::record::{NewEntry, Record};
use serde_json::Value;
use store::Store;

use crate::people;

/// A JSON value as the record keeps it.
pub(crate) fn to_ledger(v: &Value) -> LValue {
    match v {
        Value::Null => LValue::Null,
        Value::Bool(b) => LValue::Bool(*b),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                LValue::Int(i.to_string())
            } else if let Some(u) = n.as_u64() {
                LValue::Int(u.to_string())
            } else {
                match n.as_f64() {
                    Some(f) if f.is_finite() => LValue::Float(f),
                    _ => LValue::Null,
                }
            }
        }
        // The record is kept for good, in every backup, and cannot have a line taken out without the chain showing
        // it: no text goes into it with a sign-in token or key in it, whoever wrote the text (an agent's message, the
        // person's own words).
        Value::String(s) => LValue::Str(agent::guards::redact(s).into_owned()),
        Value::Array(a) => LValue::Array(a.iter().map(to_ledger).collect()),
        Value::Object(o) => {
            LValue::Object(o.iter().map(|(k, x)| (k.clone(), to_ledger(x))).collect())
        }
    }
}

/// Append one entry to a data folder's record as the person, as the program does when it runs: under the record's
/// lock, with its anchor copy. The data folder and its record folder are made, for this user alone, when they are not
/// there.
pub fn append_as_person(
    home: &Path,
    action: &str,
    subject: &str,
    detail: Value,
) -> Result<(), String> {
    append_as(home, "person", action, subject, detail)
}

/// [`append_as_person`], for whoever did it.
pub fn append_as(
    home: &Path,
    actor: &str,
    action: &str,
    subject: &str,
    detail: Value,
) -> Result<(), String> {
    debug_assert!(
        crate::record_actions::find(action).is_some(),
        "{action} is not in the list of the record's actions (record_actions.rs)"
    );
    for sub in ["", "record"] {
        crate::fsutil::private_dir(&home.join(sub))?;
    }
    let mut detail: LMap = match to_ledger(&detail) {
        LValue::Object(m) => m,
        _ => LMap::new(),
    };
    crate::db::refuse_newer(&crate::paths::db_file(home))?;
    let mut store = Store::open(&crate::paths::db_file(home))?;
    // A command in this computer's terminal is given by the person who runs it.
    if actor == "person" {
        let person = people::own_in(&crate::paths::db_file(home))?;
        detail.insert(people::FIELD.into(), LValue::Str(person));
    }
    Record::new(crate::paths::record_file(home))
        .append(
            NewEntry {
                org: "local",
                actor,
                action,
                subject,
                detail,
            },
            &mut store,
        )
        .map(|_| ())
}
