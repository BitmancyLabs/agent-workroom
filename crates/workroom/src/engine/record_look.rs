//! Looking through the record while Workroom runs: a line at a time, keeping only what was asked for.
//!
//! The record grows for as long as Workroom is used, and something looks through it whenever a person opens a task
//! or the Overview. So a look does not hold the record whole: the engine's looks go through these two
//! (`tests/checks/test_record_reading.py` refuses a whole-file read beside the record's file), and what one look
//! takes is what it gives back, so an ask for every entry still holds every entry. Every look still passes over
//! every line. What is read once when Workroom starts (`track/older.rs`) goes line by line too.

use super::*;

impl Engine {
    /// The record's entries that `want` says yes to, oldest first, as their lines read now: at most the last `limit`
    /// of them, and how many there were. The record is read a line at a time, so an ask holds what it gives back
    /// and not the record, which grows for as long as Workroom is used. `want` sees every entry, in the record's
    /// order. A line that does not read as JSON is no entry. A record with bytes that are not text gives an error
    /// and no entries, as it always did.
    pub(crate) fn record_last(
        &self,
        limit: usize,
        want: &mut dyn FnMut(&Value) -> bool,
    ) -> R<(usize, Vec<Value>)> {
        let path = crate::paths::record_file(&self.home);
        let _lock = ledger::record::read_lock(&path);
        ledger::record::last_matching(&path, limit, &mut |line| {
            serde_json::from_str::<Value>(line).ok().filter(|e| want(e))
        })
        .map_err(|e| no(500, format!("the record cannot be read: {e}")))
    }

    /// Every entry of the record, oldest first, shown to `each` one at a time and kept by nobody.
    pub(crate) fn record_each(&self, each: &mut dyn FnMut(&Value)) -> R<()> {
        let none = self.record_last(0, &mut |e| {
            each(e);
            false
        });
        none.map(|_| ())
    }
}
