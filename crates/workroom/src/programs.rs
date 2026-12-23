//! The two programs this Workroom started with, kept for as long as it runs.
//!
//! Workroom starts the sandbox program (`workroom-fence`) for every turn, check and command, and shows this very
//! program inside a turn's sandbox (the check before each tool call, `run-check`, the tools' bridge). An update puts new
//! files in the place of both, and only then asks for the restart. From then until the restart, a turn that starts
//! would run the old Workroom with the next version's sandbox program, a pair nobody tested together. So each start
//! copies both into a folder of its own, and what it starts is started from there.
//!
//! What this does not loosen:
//! - The installed sandbox program is held to `fence`'s rule on where it may lie (`check_program_place`) before it is
//!   copied: one named through a link, or lying where a sandbox can write, is not kept. The installed path is then
//!   used as it is, so `fence` refuses it for the start's own trial and for each sandbox as it always did.
//! - The copies are the files the start itself was made from, byte for byte. They lie in the data folder, in a folder
//!   of their own. Sandboxes do write in the data folder, but only in the session, login and scratch folders each is
//!   given there, and this folder is in none of them. `fence` holds the copy to the same rule each time.
//! - Nobody but the person's own user can reach them (the folder is 0700), and nobody can write them (0500).
//! - What a sandbox is made of, where its files are shown and what it may reach stay as they are.
//!
//! When they cannot be kept (that rule, a full disk, a data folder no program may run from), Workroom runs the installed ones as
//! it did before, says so, and has no part of a restart in which new turns start (`engine/restart.rs`).
//!
//! The tests start a Workroom several hundred times in one run, each from a debug build of more than 200 MB. Copied
//! each time, that is tens of gigabytes written beside the tests, enough to make a slower machine's disk hold up
//! everything else that writes. So a debug build that is asked to (`WORKROOM_TEST_PROGRAMS_LINKED`, `test_hooks.rs`)
//! gives the two files a second name in its folder instead of copying them, where the disk allows it. No release build
//! reads that. A second name is the same file: an update that puts a new file in the installed one's place leaves it as
//! it was, and one that wrote into the installed file itself would change it, which is why an installed Workroom copies.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

/// Where they are kept, in the data folder.
const FOLDER: &str = "programs";

struct Kept {
    /// The installed program they are a copy of.
    installed: PathBuf,
    workroom: PathBuf,
    fence: PathBuf,
}

static KEPT: OnceLock<Kept> = OnceLock::new();

/// Whether this Workroom has its own programs, whatever is installed meanwhile.
pub fn kept() -> bool {
    KEPT.get().is_some()
}

/// The file to show in a sandbox for the program at `path`: this Workroom's own copy when that is the installed
/// Workroom, else `path`.
pub fn own(path: &str) -> String {
    match KEPT.get() {
        Some(k) if Path::new(path) == k.installed => k.workroom.to_string_lossy().into_owned(),
        _ => path.to_string(),
    }
}

/// Keep `installed`, the program that runs, and the sandbox program beside it. Gives the sandbox program to use: the
/// copy, or the installed one where none could be kept.
pub fn keep(home: &Path, installed: &Path) -> PathBuf {
    let beside = installed.with_file_name("workroom-fence");
    match copies(home, installed, &beside) {
        Ok(k) => KEPT.get_or_init(|| k).fence.clone(),
        Err(why) => {
            eprintln!(
                "workroom: warning: {why}. An update may replace this Workroom's programs while it runs, so a restart \
                 waits no longer for a turn that was cut before"
            );
            beside
        }
    }
}

/// How a second name for a file is made: `std::fs::hard_link` outside the tests of this file.
type Link = fn(&Path, &Path) -> std::io::Result<()>;

fn copies(home: &Path, installed: &Path, beside: &Path) -> Result<Kept, String> {
    let link: Link = |from, to| std::fs::hard_link(from, to);
    let linked = test_hook!("WORKROOM_TEST_PROGRAMS_LINKED").map(|_| link);
    copies_as(home, installed, beside, linked)
}

/// [`copies`]; with `linked`, each is a second name for the installed file where one can be made, and a copy where not
/// (another disk, a system that forbids it).
fn copies_as(
    home: &Path,
    installed: &Path,
    beside: &Path,
    linked: Option<Link>,
) -> Result<Kept, String> {
    let all = home.join(FOLDER);
    crate::fsutil::private_dir(home)?;
    crate::fsutil::private_dir(&all)?;
    drop_left(&all);
    // Asked of the installed file: the copy follows a link and lies elsewhere, so it would pass whatever this one is.
    // Every folder a sandbox can write lies in the data folder, so the whole of it is asked about.
    fence::bwrap::check_program_place("the fence program", beside, &[home])
        .map_err(|e| format!("the installed programs are not kept: {e}"))?;
    // By its real path: `fence` takes no program that is named through a link.
    let dir = std::fs::canonicalize(&all)
        .map_err(|e| format!("cannot read {}: {e}", all.display()))?
        .join(std::process::id().to_string());
    crate::fsutil::private_dir(&dir)?;
    let copy = |from: &Path, name: &str| {
        let to = dir.join(name);
        if let Some(link) = linked {
            // A second name has the file's own rights, which are the installed program's and stay as they are.
            if link(from, &to).is_ok() {
                return Ok(to);
            }
            // A name that lies here all the same could be the installed file's own: the copy below would write
            // into that file and take its rights away. The name goes, which leaves the file as it is.
            let _ = std::fs::remove_file(&to);
        }
        std::fs::copy(from, &to)
            .and_then(|_| std::fs::set_permissions(&to, std::fs::Permissions::from_mode(0o500)))
            .map(|()| to)
            .map_err(|e| format!("{} could not be kept: {e}", from.display()))
    };
    let made = copy(installed, "workroom")
        .and_then(|workroom| Ok((workroom, copy(beside, "workroom-fence")?)))
        .and_then(|(workroom, fence)| {
            runs(&workroom)?;
            runs(&fence)?;
            Ok(Kept {
                installed: installed.to_path_buf(),
                workroom,
                fence,
            })
        });
    if made.is_err() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    made
}

/// Can the copy be run where it lies? A program that another thread starts while the copy is written holds the file open
/// for a moment, and the system runs no file that is open for writing: tried again for a second.
fn runs(program: &Path) -> Result<(), String> {
    let run = || {
        Command::new(program)
            .arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
    };
    let busy = |r: &std::io::Result<_>| matches!(r, Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy);
    let mut ran = run();
    for _ in 0..50 {
        if !busy(&ran) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        ran = run();
    }
    match ran {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("{} does not run ({s})", program.display())),
        Err(e) => Err(format!("{} does not run: {e}", program.display())),
    }
}

/// Remove what Workrooms that run no more left, this process's own before a restart in place too: its folder is named
/// for its process. One whose process is there may be another Workroom's over the same folder, and stays.
fn drop_left(all: &Path) {
    for entry in std::fs::read_dir(all).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let runs = name.to_str().is_some_and(|pid| {
            pid != std::process::id().to_string() && Path::new("/proc").join(pid).exists()
        });
        if !runs {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINK: Link = |from, to| std::fs::hard_link(from, to);

    #[test]
    fn a_start_keeps_both_and_drops_what_no_running_one_uses() {
        let dir = testdir::TestDir::new("workroom-programs", "keep");
        let (bin, home) = (dir.join("bin"), dir.join("home"));
        std::fs::create_dir_all(&bin).unwrap();
        for name in ["workroom", "workroom-fence"] {
            std::fs::copy("/bin/true", bin.join(name)).unwrap();
        }
        // One of a process that is no more (no pid is that high), one of a process that is there.
        for left in ["4194999", "1"] {
            std::fs::create_dir_all(home.join(FOLDER).join(left)).unwrap();
        }
        let k = copies_as(
            &home,
            &bin.join("workroom"),
            &bin.join("workroom-fence"),
            None,
        )
        .unwrap();
        // The installed ones are replaced: the kept ones are what they were.
        for name in ["workroom", "workroom-fence"] {
            std::fs::write(bin.join(name), "the next version").unwrap();
        }
        let was = std::fs::read("/bin/true").unwrap();
        for one in [&k.workroom, &k.fence] {
            assert_eq!(std::fs::read(one).unwrap(), was);
            let mode = std::fs::metadata(one).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o500);
        }
        let mode = std::fs::metadata(k.fence.parent().unwrap())
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o700, "the folder is the person's alone");
        assert!(!home.join(FOLDER).join("4194999").exists());
        assert!(home.join(FOLDER).join("1").exists());
        // Again in the same process, as after a restart in place: made anew.
        std::fs::copy("/bin/true", bin.join("workroom-fence")).unwrap();
        std::fs::copy("/bin/true", bin.join("workroom")).unwrap();
        copies_as(
            &home,
            &bin.join("workroom"),
            &bin.join("workroom-fence"),
            None,
        )
        .unwrap();
    }

    /// Two installs whose sandbox program `fence` refuses: one named through a link, one in a folder a sandbox can
    /// write. Neither is copied, and the path given to every sandbox is the installed one, which is refused as before.
    #[test]
    fn an_installed_sandbox_program_the_rule_refuses_is_not_run_from_a_copy() {
        use fence::session::{Session, Start};
        use fence::Backend;
        let dir = testdir::TestDir::new("workroom-programs", "refused");
        let (linked, home) = (dir.join("bin"), dir.join("home"));
        let session = home.join("sessions").join("s5");
        for folder in [&linked, &session] {
            crate::fsutil::private_dir(folder).unwrap();
            std::fs::copy("/bin/true", folder.join("workroom")).unwrap();
        }
        std::fs::copy("/bin/true", dir.join("elsewhere")).unwrap();
        std::os::unix::fs::symlink(dir.join("elsewhere"), linked.join("workroom-fence")).unwrap();
        std::fs::copy("/bin/true", session.join("workroom-fence")).unwrap();
        for (bin, why) in [
            (&linked, "with no link in it"),
            (&session, "where the fenced program can write"),
        ] {
            let (installed, beside) = (bin.join("workroom"), bin.join("workroom-fence"));
            let said = copies_as(&home, &installed, &beside, None)
                .err()
                .unwrap_or_default();
            assert!(said.contains(why), "{why:?} in {said:?}");
            assert_eq!(keep(&home, &installed), beside);
            let left = std::fs::read_dir(home.join(FOLDER)).unwrap().count();
            assert_eq!(left, 0, "nothing is copied");
            let start = Start::new(Backend::Bwrap, "claude", &session, &beside);
            let refused = Session::start(start).unwrap_err().to_string();
            assert!(refused.contains(why), "{why:?} in {refused:?}");
        }
    }

    /// What the tests ask for: no copy, and still the programs this start was made from once an update has put new
    /// files in their place.
    #[test]
    fn linked_they_are_the_installed_files_under_a_second_name_and_outlive_an_update() {
        use std::os::unix::fs::MetadataExt;
        let dir = testdir::TestDir::new("workroom-programs", "linked");
        let (bin, home) = (dir.join("bin"), dir.join("home"));
        std::fs::create_dir_all(&bin).unwrap();
        for name in ["workroom", "workroom-fence"] {
            std::fs::copy("/bin/true", bin.join(name)).unwrap();
            std::fs::set_permissions(bin.join(name), std::fs::Permissions::from_mode(0o755))
                .unwrap();
        }
        let file = |p: &Path| std::fs::metadata(p).unwrap();
        if std::fs::hard_link(bin.join("workroom"), dir.join("probe")).is_err() {
            eprintln!("no second name can be made for a file here: only the copies are tested");
            return;
        }
        let k = copies_as(
            &home,
            &bin.join("workroom"),
            &bin.join("workroom-fence"),
            Some(LINK),
        )
        .unwrap();
        for (kept, name) in [(&k.workroom, "workroom"), (&k.fence, "workroom-fence")] {
            let (ours, theirs) = (file(kept), file(&bin.join(name)));
            assert_eq!(
                (ours.dev(), ours.ino()),
                (theirs.dev(), theirs.ino()),
                "{name} was copied"
            );
            assert_eq!(
                theirs.permissions().mode() & 0o777,
                0o755,
                "the installed {name} got other rights"
            );
        }
        assert_eq!(
            file(k.fence.parent().unwrap()).permissions().mode() & 0o777,
            0o700
        );
        // An update: a new file is put in the place of each.
        let was = std::fs::read("/bin/true").unwrap();
        for name in ["workroom", "workroom-fence"] {
            std::fs::write(bin.join(format!("{name}.new")), "the next version").unwrap();
            std::fs::rename(bin.join(format!("{name}.new")), bin.join(name)).unwrap();
        }
        for one in [&k.workroom, &k.fence] {
            assert_eq!(std::fs::read(one).unwrap(), was);
        }
        // The folder goes as a copy's does, and takes nothing of the installed ones with it.
        std::fs::remove_dir_all(k.fence.parent().unwrap()).unwrap();
        assert_eq!(
            std::fs::read(bin.join("workroom")).unwrap(),
            b"the next version"
        );
        // Asked for nothing, it copies, as an installed Workroom always does.
        std::fs::copy("/bin/true", bin.join("workroom")).unwrap();
        std::fs::copy("/bin/true", bin.join("workroom-fence")).unwrap();
        let k = copies_as(
            &home,
            &bin.join("workroom"),
            &bin.join("workroom-fence"),
            None,
        )
        .unwrap();
        assert_ne!(file(&k.workroom).ino(), file(&bin.join("workroom")).ino());
        assert_eq!(file(&k.workroom).permissions().mode() & 0o777, 0o500);
    }

    /// Where no second name can be made (another disk, a system that forbids it) the two are copied, and the installed
    /// files stay as they are: also when the name was made and the making still said no, so that the installed file's
    /// own second name lies where the copy is to go.
    #[test]
    fn linked_where_no_second_name_can_be_made_they_are_copied_and_the_installed_ones_stay() {
        use std::os::unix::fs::MetadataExt;
        let refused: Link = |_, _| Err(std::io::Error::other("no second name here"));
        let made_and_refused: Link = |from, to| {
            std::fs::hard_link(from, to)?;
            Err(std::io::Error::other("made, and said no"))
        };
        for (n, link) in [refused, made_and_refused].into_iter().enumerate() {
            let dir = testdir::TestDir::new("workroom-programs", &format!("unlinked-{n}"));
            let (bin, home) = (dir.join("bin"), dir.join("home"));
            std::fs::create_dir_all(&bin).unwrap();
            let was = std::fs::read("/bin/true").unwrap();
            for name in ["workroom", "workroom-fence"] {
                std::fs::copy("/bin/true", bin.join(name)).unwrap();
                std::fs::set_permissions(bin.join(name), std::fs::Permissions::from_mode(0o755))
                    .unwrap();
            }
            let k = copies_as(
                &home,
                &bin.join("workroom"),
                &bin.join("workroom-fence"),
                Some(link),
            )
            .unwrap();
            for (kept, name) in [(&k.workroom, "workroom"), (&k.fence, "workroom-fence")] {
                let (ours, theirs) = (
                    std::fs::metadata(kept).unwrap(),
                    std::fs::metadata(bin.join(name)).unwrap(),
                );
                assert_ne!(
                    (ours.dev(), ours.ino()),
                    (theirs.dev(), theirs.ino()),
                    "{name} is no copy ({n})"
                );
                assert_eq!(
                    ours.permissions().mode() & 0o777,
                    0o500,
                    "the kept {name} ({n})"
                );
                assert_eq!(
                    theirs.permissions().mode() & 0o777,
                    0o755,
                    "the installed {name} got other rights ({n})"
                );
                assert_eq!(
                    std::fs::read(bin.join(name)).unwrap(),
                    was,
                    "the installed {name} was written ({n})"
                );
                assert_eq!(std::fs::read(kept).unwrap(), was, "the kept {name} ({n})");
            }
        }
    }

    #[test]
    fn a_program_that_cannot_run_is_not_kept() {
        let dir = testdir::TestDir::new("workroom-programs", "broken");
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::copy("/bin/true", bin.join("workroom")).unwrap();
        std::fs::copy("/bin/false", bin.join("workroom-fence")).unwrap();
        let home = dir.join("home");
        assert!(copies_as(
            &home,
            &bin.join("workroom"),
            &bin.join("workroom-fence"),
            None
        )
        .is_err());
        let left = std::fs::read_dir(home.join(FOLDER)).unwrap().count();
        assert_eq!(left, 0, "nothing half made is left");
    }
}
