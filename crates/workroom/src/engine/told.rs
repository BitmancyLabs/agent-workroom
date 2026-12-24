//! Whether Workroom was told to stop (`stopping.rs` listens for that), for whoever waits for a program that may have
//! been told together with it.
//!
//! Area: Base.

use std::sync::atomic::{AtomicI32, Ordering};
use std::time::Duration;

/// The signal that came; 0 for none.
pub(super) static TOLD: AtomicI32 = AtomicI32::new(0);

/// The program of a turn, or of a workflow's command, has ended. When that is because Workroom and its programs were
/// told to stop together (Ctrl+C reaches all of them, and so does a service's stop), it did not end: it is cut, and the
/// next start sees to it. So nothing more is done with it here, and Workroom ends in a moment.
pub(super) fn hold_if_told() {
    while TOLD.load(Ordering::SeqCst) != 0 {
        std::thread::sleep(Duration::from_millis(50));
    }
}
