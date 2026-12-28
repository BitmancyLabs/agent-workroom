//! The folder in a work copy where files attached to messages are saved for the agent, and what keeps it out of commits.
//!
//! Area: Base.

use std::path::Path;

/// Where in the work copy attached files are saved, and the change a step showed (`actions/shown_change.rs`). The folder
/// holds an ignore file of its own, so nothing in it is in a task's commit.
pub(super) const SAVED_DIR: [&str; 2] = [".workroom", "attachments"];

const IGNORE: &[u8] =
    b"# Files attached to messages in Workroom, saved here for the agent: never committed.\n*\n";

/// Before the work in `wt` is committed: the folder [`SAVED_DIR`] there has its ignore file as Workroom wrote it, also
/// where the agent took it out or changed it. An error means that a commit could hold an attached file.
pub(super) fn kept_out_of_commits(wt: &Path) -> Result<(), String> {
    use rustix::fs::{openat, unlinkat, AtFlags, Mode, OFlags};
    use std::io::Read;
    // Through a link on the way git takes nothing in.
    if !is_there(wt) {
        return Ok(());
    }
    for _ in 0..2 {
        let dir = saved_dir(wt)?;
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let mut had = Vec::new();
        if let Ok(fd) = openat(&dir, ".gitignore", flags, Mode::empty()) {
            let most = IGNORE.len() as u64 + 1;
            let _ = std::fs::File::from(fd).take(most).read_to_end(&mut had);
        }
        if had == IGNORE {
            return Ok(());
        }
        let _ = unlinkat(&dir, ".gitignore", AtFlags::empty());
    }
    Err("the ignore file of the attached files could not be put back".into())
}

/// Is the folder [`SAVED_DIR`] in `work`, with no link on the way?
pub(super) fn is_there(work: &Path) -> bool {
    let real = |at: &str| std::fs::symlink_metadata(work.join(at)).is_ok_and(|m| m.is_dir());
    real(SAVED_DIR[0]) && real(&SAVED_DIR.join("/"))
}

/// The folder [`SAVED_DIR`] in `work`, made where it is not there, opened without following a link.
pub(super) fn saved_dir(work: &Path) -> Result<std::os::fd::OwnedFd, String> {
    use rustix::fs::{mkdirat, openat, Mode, OFlags, CWD};
    let open = OFlags::DIRECTORY | OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut fd = openat(CWD, work, open, Mode::empty())
        .map_err(|e| format!("the working folder could not be opened ({e})"))?;
    for part in SAVED_DIR {
        match mkdirat(&fd, part, Mode::from_raw_mode(0o755)) {
            Ok(()) | Err(rustix::io::Errno::EXIST) => {}
            Err(e) => return Err(format!("the folder {part} could not be made ({e})")),
        }
        fd = openat(&fd, part, open, Mode::empty())
            .map_err(|e| format!("{part} is not a folder that can be written ({e})"))?;
    }
    // Made where there is none: the agent may change it in its own copy, until `kept_out_of_commits`.
    if let Ok(ignore) = openat(
        &fd,
        ".gitignore",
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::from_raw_mode(0o644),
    ) {
        use std::io::Write;
        let _ = std::fs::File::from(ignore).write_all(IGNORE);
    }
    Ok(fd)
}
