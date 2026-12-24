//! A look through the record takes the memory of what it gives back, not of the record: the file is read a line at a
//! time, and only the last lines that were asked for are kept. A record grows for as long as Workroom is used and is
//! looked through whenever somebody opens a task or the Overview, so what one look takes must not grow with it. Alone
//! in this file: it counts every byte this program asks for.

use std::alloc::{GlobalAlloc, Layout, System};
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use ledger::record::{each_line, last_matching};

/// The system's allocator, counting what is held now and the most that was held at once.
struct Counting;

static HELD: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call is handed to the system's allocator unchanged; the counters beside it own no memory.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = System.alloc(layout);
        if !p.is_null() {
            MOST.fetch_max(
                HELD.fetch_add(layout.size(), Relaxed) + layout.size(),
                Relaxed,
            );
        }
        p
    }

    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        System.dealloc(p, layout);
        HELD.fetch_sub(layout.size(), Relaxed);
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// What `f` gives, and the most memory held at once while it ran, over what was held when it began.
fn most_held<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let before = HELD.load(Relaxed);
    MOST.store(before, Relaxed);
    let got = f();
    (got, MOST.load(Relaxed).saturating_sub(before))
}

#[test]
fn a_look_through_a_long_record_holds_what_it_gives_back_and_not_the_record() {
    let dir = std::env::temp_dir().join(format!("ledger-lines-memory-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("r.ndjson");
    let about = "what an entry says about itself, as long as a usual one. ".repeat(8);
    let text: String = (1..=12_000)
        .map(|n| {
            format!(
                "{{\"seq\":{n},\"subject\":\"task:{}\",\"detail\":\"{about}\"}}\n",
                n % 40
            )
        })
        .collect();
    let size = text.len();
    fs::write(&path, text).unwrap();
    assert!(size > 5_000_000, "{size}");

    // The count means something: holding the file whole, as a look once did, shows as the file's size.
    let (whole, held) = most_held(|| fs::read_to_string(&path).unwrap().lines().count());
    assert_eq!(whole, 12_000);
    assert!(held >= size, "{held} for {size}");

    let (lines, held) = most_held(|| {
        let mut lines = 0;
        each_line(&path, &mut |_| lines += 1).unwrap();
        lines
    });
    assert_eq!(lines, 12_000);
    assert!(
        held < 200_000,
        "a pass over every line held {held} bytes for a record of {size}"
    );

    // A task's last six entries, as its page asks for them: one line in forty is the task's.
    let of_task = |line: &str| {
        line.contains("\"subject\":\"task:7\"")
            .then(|| line.to_string())
    };
    let ((all, last), held) = most_held(|| last_matching(&path, 6, &mut { of_task }).unwrap());
    assert_eq!((all, last.len()), (300, 6));
    assert!(last[5].starts_with("{\"seq\":11967,"), "{}", &last[5][..20]);
    assert!(
        held < 200_000,
        "a task's last entries held {held} bytes for a record of {size}"
    );

    // Every entry asked for and none kept, as a count does it.
    let ((all, none), held) =
        most_held(|| last_matching(&path, 0, &mut |l| Some(l.to_string())).unwrap());
    assert_eq!((all, none.len()), (12_000, 0));
    assert!(
        held < 200_000,
        "a count held {held} bytes for a record of {size}"
    );
    let _ = fs::remove_dir_all(&dir);
}
