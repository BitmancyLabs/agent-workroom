//! For whom this thread acts: the person or event that set off what it is doing, which every entry it writes to the
//! record names (`Engine::rec_map`), whichever part of the engine writes it.

use std::cell::RefCell;

thread_local! {
    /// The person or event that set off the list of actions this thread is carrying out, while it does.
    static ACTING_FOR: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Who or what set off the workflow's run that this thread is carrying out, when it is carrying one out. Every
/// entry the run writes to the record names it (`Engine::rec_map`), whichever part of the engine writes the
/// entry: the start of a task, a prompt sent, a prompt file kept.
pub(super) fn acting_for() -> Option<String> {
    ACTING_FOR.with(|p| p.borrow().clone())
}

/// Run `f` with `principal` as who set off what it writes to the record, as a workflow's run does: a turn that a
/// message between agents started names that message (`message:N`).
pub(super) fn with_principal<T>(principal: &str, f: impl FnOnce() -> T) -> T {
    let outer = ACTING_FOR.with(|p| p.replace(Some(principal.to_string())));
    let out = f();
    ACTING_FOR.with(|p| *p.borrow_mut() = outer);
    out
}
