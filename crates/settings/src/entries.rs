//! The tables of the file that hold one table per name (`[accounts.work]`, `[projects."/srv/work/game"]`): the one
//! place that lists, reads, writes and takes out such a table. What each kind of table holds is said where it is
//! named (`named.rs`, `projects.rs`).
//!
//! The file is the person's: a table is changed as it is written there (under a header, inline or with dotted
//! keys), and one of the wrong kind is left alone.

use super::*;
use toml_edit::TableLike;

/// The names of the tables in `of`, in the file's order.
pub(super) fn names(doc: &DocumentMut, of: &str) -> Vec<String> {
    doc.get(of)
        .and_then(Item::as_table_like)
        .map(|t| t.iter().map(|(name, _)| name.to_string()).collect())
        .unwrap_or_default()
}

/// The table `name` in `of`.
pub(super) fn entry<'a>(doc: &'a DocumentMut, of: &str, name: &str) -> Option<&'a dyn TableLike> {
    doc.get(of)?.as_table_like()?.get(name)?.as_table_like()
}

/// A string of a table as it is written; an empty one is none.
pub(super) fn word<'a>(table: &'a dyn TableLike, key: &str) -> Option<&'a str> {
    table.get(key)?.as_str().filter(|w| !w.is_empty())
}

/// A string of a table without the blanks around it; empty when it is not set.
pub(super) fn trimmed(table: &dyn TableLike, key: &str) -> String {
    word(table, key).unwrap_or_default().trim().to_string()
}

/// A string to write; an empty one is taken out ([`set`]).
pub(super) fn text(v: &str) -> Item {
    if v.is_empty() {
        Item::None
    } else {
        value(v)
    }
}

/// Write one key of a table, or (`Item::None`) take it out with its line. Of a line that is there only the value changes:
/// what the person wrote above it and beside it stays (an `insert` would drop what is above).
pub(super) fn set(table: &mut dyn TableLike, key: &str, mut new: Item) {
    if new.is_none() {
        table.remove(key);
    } else if let Some(was) = table.get_mut(key) {
        if let (Some(was), Some(new)) = (was.as_value(), new.as_value_mut()) {
            *new.decor_mut() = was.decor().clone();
        }
        *was = new;
    } else {
        table.insert(key, new);
    }
}

/// The table `name` of `parent`, to change. A missing one is made as `missing` says, or (none) stays missing.
pub(super) fn open<'a>(
    parent: &'a mut dyn TableLike,
    name: &str,
    missing: Option<Table>,
) -> Option<&'a mut dyn TableLike> {
    if let Some(table) = missing {
        if !parent.contains_key(name) {
            parent.insert(name, Item::Table(table));
        }
    }
    parent.get_mut(name)?.as_table_like_mut()
}

/// Take the table `name` out of `parent` when nothing is left in it.
pub(super) fn drop_empty(parent: &mut dyn TableLike, name: &str) {
    let empty = parent
        .get(name)
        .and_then(Item::as_table_like)
        .is_some_and(|t| t.is_empty());
    if empty {
        parent.remove(name);
    }
}

/// Change the table `name` in `of` with `write`. With `make`, what is missing is made first: `of` without a header
/// of its own, `name` with one.
pub(super) fn change(
    doc: &mut DocumentMut,
    of: &str,
    name: &str,
    make: bool,
    write: impl FnOnce(&mut dyn TableLike),
) {
    let no_header = || {
        let mut t = Table::new();
        t.set_implicit(true);
        t
    };
    let table = open(doc.as_table_mut(), of, make.then(no_header))
        .and_then(|tables| open(tables, name, make.then(Table::new)));
    if let Some(table) = table {
        write(table);
    }
}

/// Take the table `name` out of `of`, and `of` with the last one.
pub(super) fn take_out(doc: &mut DocumentMut, of: &str, name: &str) {
    if let Some(tables) = open(doc.as_table_mut(), of, None) {
        tables.remove(name);
    }
    drop_empty(doc.as_table_mut(), of);
}

/// Write each of these keys of the table `name` in `of` ([`set`]), in this order, or (none) take the table out.
pub(super) fn put(
    doc: &mut DocumentMut,
    of: &str,
    name: &str,
    new: Option<impl IntoIterator<Item = (&'static str, Item)>>,
) {
    match new {
        Some(keys) => change(doc, of, name, true, |table| {
            for (key, item) in keys {
                set(table, key, item);
            }
        }),
        None => take_out(doc, of, name),
    }
}
