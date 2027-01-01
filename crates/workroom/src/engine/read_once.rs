//! Area: Base.
//!
//! What one look reads, read once. The look along the line for room (`turn_line.rs`) asks a dozen questions of each turn
//! that waits, and each of them reads the same task and the same project for itself: of 29 answers of the database it had
//! been given 20 a moment before.
//!
//! Inside [`reading_once`], on this thread, `Engine::row`, `task`, `project` and `parts_of` give what they gave before in
//! the same look. Nothing is kept from one look to the next: whoever decides under a lock begins its look under that
//! lock. Only for what does not write tasks or projects itself: it would be told what was there before. Who asks something
//! else first, and then needs the task as it is after that, calls [`task_anew`] in between.

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;

use super::R;

/// What was read, by what it is of (a table, or what is asked of it) and the number there.
type Read = HashMap<(&'static str, i64), Box<dyn Any>>;

/// A task's row, as `Engine::row` and as `Engine::task` give it.
pub(super) const TASK: &str = "a task's row";
pub(super) const TASK_TYPED: &str = "a task, typed";

thread_local! {
    static READ: RefCell<Option<Read>> = const { RefCell::new(None) };
}

/// The look under way on this thread: what it read is forgotten as it ends, also when it panics.
struct Look;

impl Drop for Look {
    fn drop(&mut self) {
        READ.set(None);
    }
}

/// Run `f`, a look that reads the same things again and again. Inside another it is part of that one.
pub(super) fn reading_once<T>(f: impl FnOnce() -> T) -> T {
    if READ.with_borrow(Option::is_some) {
        return f();
    }
    READ.set(Some(Read::new()));
    let _look = Look;
    f()
}

/// What `read` gives for `id` of `what`, or gave before in the look under way. An error is not kept. One `what` is
/// always of one type.
pub(super) fn once<T: Clone + 'static>(
    what: &'static str,
    id: i64,
    read: impl FnOnce() -> R<T>,
) -> R<T> {
    let before = READ.with_borrow(|kept| {
        let kept = kept.as_ref()?.get(&(what, id))?;
        kept.downcast_ref::<T>().cloned()
    });
    if let Some(before) = before {
        return Ok(before);
    }
    let got = read()?;
    READ.with_borrow_mut(|kept| {
        if let Some(kept) = kept {
            kept.insert((what, id), Box::new(got.clone()));
        }
    });
    Ok(got)
}

/// From here on the look under way reads the task's row anew.
pub(super) fn task_anew(id: i64) {
    READ.with_borrow_mut(|kept| {
        if let Some(kept) = kept {
            kept.remove(&(TASK, id));
            kept.remove(&(TASK_TYPED, id));
        }
    });
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::super::no;
    use super::*;

    #[test]
    fn a_look_reads_a_thing_once_and_the_next_look_anew() {
        let reads = Cell::new(0);
        let read = |what, id| {
            once(what, id, || {
                reads.set(reads.get() + 1);
                Ok(reads.get())
            })
            .unwrap()
        };
        assert_eq!((read("a", 1), read("a", 1)), (1, 2), "outside a look");
        reading_once(|| {
            assert_eq!((read("a", 1), read("a", 1)), (3, 3));
            assert_eq!((read("a", 2), read("b", 1)), (4, 5), "another thing");
            // A look inside it is part of it, and does not end it.
            reading_once(|| assert_eq!(read("a", 1), 3));
            assert_eq!(read("a", 1), 3);
            let elsewhere = std::thread::spawn(|| once("a", 1, || Ok(0)).unwrap());
            assert_eq!(elsewhere.join().unwrap(), 0, "another thread");
        });
        assert_eq!(read("a", 1), 6);
        reading_once(|| assert_eq!(read("a", 1), 7));
        let cut = std::panic::catch_unwind(|| {
            reading_once(|| once("a", 1, || -> R<i32> { panic!("here") }))
        });
        assert!(cut.is_err() && READ.with_borrow(Option::is_none));
    }

    #[test]
    fn what_could_not_be_read_is_asked_again() {
        reading_once(|| {
            assert!(once("a", 1, || Err::<i32, _>(no(500, "the disk"))).is_err());
            assert_eq!(once("a", 1, || Ok(1)).unwrap(), 1);
        });
    }
}
