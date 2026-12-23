//! How much an agent can work with: the most a sandbox's copy may hold, and how a size is said to a person. Used where a
//! folder is looked at before it is added (`first_project.rs`), and where a task's copy has grown too big
//! (`engine/big_copy.rs`), so both say the same.

use agent::entry;
use fence::copy::Limits;

use crate::test_hooks::number;

/// The limits of an agent's sandbox. A flow check can lower the bytes, so that it need not fill a disk to pass them:
/// `WORKROOM_TEST_COPY_BYTES` (`test_hooks.rs`).
pub fn limits() -> Limits {
    let limits = Limits {
        link_roots: entry::LINK_ROOTS,
        ..Limits::default()
    };
    Limits {
        max_bytes: number(test_hook!("WORKROOM_TEST_COPY_BYTES")).unwrap_or(limits.max_bytes),
        ..limits
    }
}

/// What the sandbox says of a copy over its limits (`fence::copy::Limits`), in or out.
pub fn too_big(why: &str) -> bool {
    [
        "more bytes than this copy may carry",
        "entries in the host folder",
        "entries in the work copy",
        "more entries than the copy may still take",
        "bytes of path text in the",
    ]
    .iter()
    .any(|words| why.contains(words))
}

pub fn bytes_words(bytes: u64) -> String {
    const MB: f64 = (1 << 20) as f64;
    let mb = bytes as f64 / MB;
    if mb >= 1024.0 {
        let gb = format!("{:.1}", mb / 1024.0);
        format!("{} GB", gb.trim_end_matches(".0"))
    } else if mb >= 1.0 {
        format!("{mb:.0} MB")
    } else {
        format!("{} KB", bytes.div_ceil(1024))
    }
}

/// A number with a comma between its thousands: 200,000.
pub fn count_words(n: u64) -> String {
    if n < 1000 {
        n.to_string()
    } else {
        format!("{},{:03}", count_words(n / 1000), n % 1000)
    }
}
