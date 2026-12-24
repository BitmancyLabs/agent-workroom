//! What of a kept build Cargo made, and keeps right by itself.
//!
//! A kept build is not used with files that no time can tell from those it was made from: one that is gone, a makefile
//! that changed (`ready.rs`, `settle`). That rule is for tools that go by the times of the files they are told of, as
//! `make` does. Cargo writes down for each crate which files and variables the compiler read, and builds a crate again
//! when one of them is missing; it goes by its own `Cargo.toml` files, not by a makefile, and runs only the tests that
//! are there. So what it built can be used all the same: but for that, and only that ([`keep_only`]). What goes is
//!
//! - **what Cargo did not make**: anything in the kept folders that is not in a place, and named, as Cargo does it;
//! - **the programs by their plain names** (`target/debug/NAME`): Cargo never removes one whose source is gone, and a
//!   test may start it. It puts back those that are still built, without building them;
//! - **what the project's own build scripts wrote**: such a script may read files without saying so, and what it wrote
//!   for a file that is gone would lie in its folder still. Each runs again. Those of packages from elsewhere stay, but
//!   for one that names a folder of the project (a library that lies in it, say), and for all of them where nobody can
//!   say what they read or wrote ([`scripts_wrote_beside`], [`Stays::scripts`]);
//! - where a file is gone, **all that was built from files in the project** ([`Stays::own`]). Cargo builds that again by
//!   their times, but not packages that are kept in the project (`cargo vendor`): it takes those for unchanged. And what
//!   was built from a file that is gone would lie among the rest, where a test may find it.
//!
//! Which places those are is read off what Cargo leaves. One that lays them out in another way finds nothing kept, and
//! everything is built.

use std::collections::HashSet;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

use super::check::{remove_tree, top_names};

/// How many folders below the kept one Cargo's may be: a project may keep it with notes of its own beside it.
const DEEPEST: usize = 3;
/// What Cargo has in the folder of a profile (`target/debug`).
const IN_PROFILE: [&str; 5] = [".fingerprint", "build", "deps", "examples", "incremental"];

/// What of Cargo's stays, besides what the compiler made of packages from elsewhere.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Stays {
    /// What was built from files in the project: no file of it is gone.
    pub(super) own: bool,
    /// What the build scripts of packages from elsewhere wrote: the project gives them no variables of its own.
    pub(super) scripts: bool,
}

/// Is this a file with Cargo's own settings, which may give build scripts variables (`[env]`)?
pub(super) fn is_settings(path: &str) -> bool {
    let path = path.trim_end_matches('/');
    [".cargo/config.toml", ".cargo/config"].iter().any(|n| {
        path.strip_suffix(n)
            .is_some_and(|rest| rest.is_empty() || rest.ends_with('/'))
    })
}

fn is_dir(at: &Path) -> bool {
    std::fs::symlink_metadata(at).is_ok_and(|m| m.is_dir())
}

fn is_file(at: &Path) -> bool {
    std::fs::symlink_metadata(at).is_ok_and(|m| m.is_file())
}

fn folders_in(at: &Path) -> Vec<PathBuf> {
    let names = top_names(at).into_iter();
    names.map(|n| at.join(n)).filter(|p| is_dir(p)).collect()
}

fn is_profile(at: &Path) -> bool {
    ["build", "deps", ".fingerprint"]
        .iter()
        .all(|n| is_dir(&at.join(n)))
}

/// The folders of profiles in a folder Cargo builds in: right in it, or in one for each target.
fn profiles(cargos: &Path) -> Vec<PathBuf> {
    folders_in(cargos)
        .into_iter()
        .flat_map(|at| {
            if is_profile(&at) {
                vec![at]
            } else {
                folders_in(&at)
                    .into_iter()
                    .filter(|p| is_profile(p))
                    .collect()
            }
        })
        .collect()
}

/// The folders Cargo built in, in the kept folder `at` and `deeper` ones below it.
fn built_in(at: &Path, deeper: usize) -> Vec<PathBuf> {
    if is_file(&at.join(".rustc_info.json")) && !profiles(at).is_empty() {
        return vec![at.to_path_buf()];
    }
    if deeper == 0 {
        return Vec::new();
    }
    let below = folders_in(at).into_iter();
    below.flat_map(|p| built_in(&p, deeper - 1)).collect()
}

/// Did Cargo build any of what is kept here?
pub(super) fn any_in(kept: &Path) -> bool {
    !built_in(kept, DEEPEST).is_empty()
}

/// When the compiler wrote this folder of what it knows of a crate, `s-TIME-NUMBER-HASH`, as the compiler reads it: the
/// time in base 36. None for any other name, and for one it did not finish (`-working`).
fn session(name: &str) -> Option<u64> {
    let parts: Vec<&str> = name.split('-').collect();
    match parts[..] {
        ["s", time, number, hash]
            if !number.is_empty() && !hash.is_empty() && hash != "working" =>
        {
            u64::from_str_radix(time, 36).ok()
        }
        _ => None,
    }
}

/// The lock of such a folder, beside it: its name without the hash.
fn lock_of(session: &Path) -> Option<PathBuf> {
    let (name, _) = session.file_name()?.to_str()?.rsplit_once('-')?;
    Some(session.with_file_name(format!("{name}.lock")))
}

/// Remove what the compiler left of each crate from the time before the last, in the folders of a build that nothing uses
/// yet. It writes what it knows of a crate into a new folder each time, beginning from the newest one it finished, and
/// removes the older ones only when it builds that crate again (`rustc_incremental`, persist/fs.rs, of 1.97.1: "the "old"
/// session directory that we copied our data from [...] has become obsolete"). So a build that goes on from the one before
/// has two of each, and only the newest is ever read. It reads an older one in one case: where it cannot have the newest,
/// as its lock is not there. Then all stay, as does whatever is not surely such an older folder.
pub(super) fn forget_older_sessions(kept: &Path) {
    for profile in built_in(kept, DEEPEST).iter().flat_map(|c| profiles(c)) {
        let of_crates = profile.join("incremental");
        if !is_dir(&of_crates) {
            continue;
        }
        for krate in folders_in(&of_crates) {
            let sessions: Vec<(u64, PathBuf)> = folders_in(&krate)
                .into_iter()
                .filter_map(|p| Some((session(p.file_name()?.to_str()?)?, p)))
                .collect();
            let Some((newest, at)) = sessions.iter().max_by_key(|(time, _)| *time) else {
                continue;
            };
            if !lock_of(at).is_some_and(|l| is_file(&l)) {
                continue;
            }
            for (_, older) in sessions.iter().filter(|(time, _)| time < newest) {
                remove_tree(older);
                crate::test_hooks::wait(test_hook!("WORKROOM_TEST_SLOW_CLEAN"));
                if let Some(lock) = lock_of(older) {
                    remove_tree(&lock);
                }
            }
        }
    }
}

/// Remove all in the folder `at` but the entries that `stays` names. One that cannot be removed is an error: what is left
/// would be used.
fn sweep(at: &Path, stays: impl Fn(&str) -> bool) -> Result<(), String> {
    for name in top_names(at) {
        if name.to_str().is_some_and(&stays) {
            continue;
        }
        let path = at.join(&name);
        remove_tree(&path);
        if std::fs::symlink_metadata(&path).is_ok() {
            return Err(format!("{} cannot be removed", name.to_string_lossy()));
        }
    }
    Ok(())
}

/// Does this name have the number that Cargo gives what it builds: `NAME-0123456789abcdef`, and any ending?
fn numbered(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name);
    stem.rsplit_once('-').is_some_and(|(package, number)| {
        !package.is_empty() && number.len() == 16 && number.bytes().all(|b| b.is_ascii_hexdigit())
    })
}

/// The package of a folder in `build`.
fn package(folder: &str) -> &str {
    folder.rsplit_once('-').map_or(folder, |(name, _)| name)
}

/// The path without its `..`: a package's texts are named from its sources, as in `src/../README.md`.
fn plain(path: &str) -> PathBuf {
    let mut to = PathBuf::new();
    for part in Path::new(path).components() {
        if part == Component::ParentDir {
            to.pop();
        } else {
            to.push(part);
        }
    }
    to
}

/// Do all files that the compiler listed in `list` lie outside the project, but for what build scripts made in `build`?
/// The compiler's list names the project's files from its top. One that cannot be read says no.
fn from_elsewhere(list: &Path, work: &str, build: &Path) -> bool {
    let text = Some(list)
        .filter(|p| is_file(p))
        .and_then(|p| std::fs::read_to_string(p).ok());
    let text = text.unwrap_or_default();
    let mut files = text
        .lines()
        .next()
        .and_then(|l| l.split_once(": "))
        .map(|(_, files)| files.split_whitespace())
        .into_iter()
        .flatten()
        .filter(|f| !Path::new(f).starts_with(build))
        .peekable();
    files.peek().is_some() && files.all(|f| f.starts_with('/') && !plain(f).starts_with(work))
}

/// Is this folder in `build` of a build script that was built, and of files that all lie outside the project? None when
/// it is not of one that was built, but of one that ran.
fn script_from_elsewhere(folder: &Path, work: &str, build: &Path) -> Option<bool> {
    let names = top_names(folder);
    let list = names
        .iter()
        .filter_map(|n| n.to_str())
        .find(|n| n.starts_with("build_script") && n.ends_with(".d"))?;
    Some(from_elsewhere(&folder.join(list), work, build))
}

/// Does what a build script said, or what it wrote itself, name a place in the project other than what build scripts made
/// in `build`?
fn names_the_project(said: &Path, work: &str, build: &Path) -> bool {
    let text = Some(said).filter(|p| is_file(p)).map(std::fs::read);
    let (Some(Ok(text)), Some(build)) = (text, build.to_str()) else {
        return true;
    };
    let text = String::from_utf8_lossy(&text).replace(build, "");
    text.contains(work)
}

/// Did anything but Cargo and the compiler write into the folders of this profile? A build script from elsewhere may put a
/// library there that a test needs, and nobody can say which one did.
fn scripts_wrote_beside(profile: &Path) -> bool {
    let id = |at: &Path| {
        let meta = std::fs::symlink_metadata(at).ok().filter(|m| m.is_file());
        meta.map(|m| (m.dev(), m.ino()))
    };
    let mut built = HashSet::new();
    let folders = ["deps", "examples"].map(|n| profile.join(n));
    for folder in folders.into_iter().filter(|p| is_dir(p)) {
        let names = top_names(&folder);
        let lists: HashSet<&str> = names
            .iter()
            .filter_map(|n| n.to_str()?.strip_suffix(".d"))
            .collect();
        for name in &names {
            let at = folder.join(name);
            // A library that is loaded has no number, and a list all the same.
            let known = name.to_str().is_some_and(|n| {
                let stem = n.split('.').next().unwrap_or(n);
                let bare = stem.strip_prefix("lib").unwrap_or(stem);
                numbered(n) || n.ends_with(".d") || lists.contains(stem) || lists.contains(bare)
            });
            match id(&at).filter(|_| known) {
                Some(id) => built.insert(id),
                // An example has its plain name beside the one with its number.
                None if folder.ends_with("examples") => continue,
                None => return true,
            };
        }
    }
    top_names(profile).iter().any(|name| {
        let (at, name) = (profile.join(name), name.to_string_lossy());
        let cargos =
            IN_PROFILE.contains(&&*name) || name.starts_with(".cargo-") || name.ends_with(".d");
        !cargos && id(&at).is_none_or(|id| !built.contains(&id))
    })
}

/// Remove what the build scripts of the project's own packages wrote, and what says that they ran. So too for those from
/// elsewhere, where they do not stay. `was`: where the profile's folder lay as it was built.
fn forget_scripts(profile: &Path, work: &str, was: &Path, stay: bool) -> Result<(), String> {
    let (build, lay) = (profile.join("build"), was.join("build"));
    let (mut ran, mut elsewhere, mut own) = (Vec::new(), Vec::new(), Vec::new());
    for name in top_names(&build) {
        let name = name.to_string_lossy().into_owned();
        match script_from_elsewhere(&build.join(&name), work, &lay) {
            None => ran.push(name),
            Some(true) => elsewhere.push(package(&name).to_string()),
            Some(false) => own.push(package(&name).to_string()),
        }
    }
    let goes: HashSet<&String> = ran
        .iter()
        .filter(|name| {
            let p = package(name).to_string();
            !stay
                || own.contains(&p)
                || !elsewhere.contains(&p)
                || names_the_project(&build.join(name).join("output"), work, &lay)
        })
        .collect();
    let goes = |name: &str| goes.iter().any(|g| *g == name);
    // What says that it ran goes first: without the rest Cargo would run it again, but this is not left to that.
    sweep(&profile.join(".fingerprint"), |n| !goes(n))?;
    sweep(&build, |n| !goes(n))
}

/// Remove what the compiler built from files in the project: all that has no list of files that says otherwise.
fn forget_own(profile: &Path, work: &str, was: &Path) -> Result<(), String> {
    let lay = was.join("build");
    for folder in ["deps", "examples"].map(|n| profile.join(n)) {
        let lists = top_names(&folder).into_iter();
        let elsewhere: HashSet<String> = lists
            .filter_map(|n| Some(n.to_str()?.strip_suffix(".d")?.to_string()))
            .filter(|n| from_elsewhere(&folder.join(format!("{n}.d")), work, &lay))
            .collect();
        sweep(&folder, |n| {
            let stem = n.split('.').next().unwrap_or(n);
            let bare = stem.strip_prefix("lib").unwrap_or(stem);
            elsewhere.contains(stem) || elsewhere.contains(bare)
        })?;
    }
    Ok(())
}

/// Keep of the build in `kept` only what Cargo made and keeps right by itself, and of that what `stays`. `work`: where the
/// project's files lay as it was made.
pub(super) fn keep_only(kept: &Path, work: &str, stays: Stays) -> Result<(), String> {
    let cargos = built_in(kept, DEEPEST);
    let beside = cargos
        .iter()
        .flat_map(|c| profiles(c))
        .any(|p| scripts_wrote_beside(&p));
    sweep_around(kept, &cargos)?;
    for folder in cargos {
        let profiles = profiles(&folder);
        let on_the_way = |at: &Path| profiles.iter().any(|p| p.starts_with(at));
        sweep(&folder, |n| {
            n == ".rustc_info.json" || n == "CACHEDIR.TAG" || on_the_way(&folder.join(n))
        })?;
        for target in folders_in(&folder) {
            if !profiles.contains(&target) {
                sweep(&target, |n| on_the_way(&target.join(n)))?;
            }
        }
        for profile in &profiles {
            sweep(profile, |n| {
                IN_PROFILE.contains(&n) && is_dir(&profile.join(n))
            })?;
            for name in IN_PROFILE.iter().filter(|n| **n != "incremental") {
                sweep(&profile.join(name), numbered)?;
            }
            let was = Path::new(work).join(profile.strip_prefix(kept).unwrap_or(profile));
            forget_scripts(profile, work, &was, stays.scripts && !beside)?;
            if !stays.own {
                forget_own(profile, work, &was)?;
            }
        }
    }
    Ok(())
}

/// Remove all in `at` that is neither one of `these` folders nor on the way to one.
fn sweep_around(at: &Path, these: &[PathBuf]) -> Result<(), String> {
    if these.iter().any(|t| t == at) {
        return Ok(());
    }
    sweep(at, |n| these.iter().any(|t| t.starts_with(at.join(n))))?;
    for below in folders_in(at) {
        sweep_around(&below, these)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: &str = "/workroom/work";
    const ALL: Stays = Stays {
        own: true,
        scripts: true,
    };

    fn put(top: &Path, name: &str, text: &str) {
        let at = top.join(name);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    }

    /// The files below `top`, sorted.
    fn files(top: &Path) -> Vec<String> {
        let (mut found, mut left) = (Vec::new(), vec![top.to_path_buf()]);
        while let Some(dir) = left.pop() {
            for name in top_names(&dir) {
                let at = dir.join(name);
                if is_dir(&at) {
                    left.push(at);
                } else {
                    let rel = at.strip_prefix(top).unwrap();
                    found.push(rel.to_str().unwrap().to_string());
                }
            }
        }
        found.sort();
        found
    }

    #[test]
    fn of_what_the_compiler_knows_of_a_crate_the_newest_stays() {
        let dir = testdir::TestDir::new("workroom-cargos", "sessions");
        let top = dir.path();
        let profile = "target/debug";
        put(top, "target/.rustc_info.json", "{}");
        for name in ["build/x", "deps/x", ".fingerprint/x"] {
            put(top, &format!("{profile}/{name}"), "");
        }
        let at = |krate: &str| format!("{profile}/incremental/{krate}-1abc");
        let session = |krate: &str, name: &str, locked: bool| {
            put(top, &format!("{}/{name}/dep-graph.bin", at(krate)), "");
            if locked {
                let lock = name.rsplit_once('-').unwrap().0;
                put(top, &format!("{}/{lock}.lock", at(krate)), "");
            }
        };
        // The time is a number in base 36, so a longer one is later. One that was not finished counts for nothing.
        for name in [
            "s-zz-1a-aa",
            "s-100-1b-bb",
            "s-101-0a-cc",
            "s-102-1c-working",
        ] {
            session("many", name, true);
        }
        session("one", "s-zz-1a-aa", true);
        // The compiler cannot have the newest here, and goes on from the other.
        session("unlocked", "s-100-1a-aa", true);
        session("unlocked", "s-101-1a-aa", false);
        // Written at the same time: neither is surely the older. And names that are none of the compiler's.
        for name in [
            "s-100-1a-aa",
            "s-100-1b-bb",
            "s-1-aa",
            "s-1-2-3-4",
            "s-!-2-3",
            "other",
        ] {
            put(top, &format!("{}/{name}/x", at("unsure")), "");
        }
        for lock in ["s-100-1a.lock", "s-100-1b.lock"] {
            put(top, &format!("{}/{lock}", at("unsure")), "");
        }
        // No folder of Cargo's, whatever it is called.
        for name in ["s-1-1-a/x", "s-2-1-a/x", "s-1-1.lock", "s-2-1.lock"] {
            put(top, &format!("mine/incremental/two-1abc/{name}"), "");
        }
        // Links to what lies elsewhere: a crate's folder, one session, and all of it for another profile.
        let outside = testdir::TestDir::new("workroom-cargos", "sessions-outside");
        for name in ["s-1-1-a/x", "s-2-1-a/x", "s-1-1.lock", "s-2-1.lock"] {
            put(outside.path(), name, "");
        }
        let link =
            |from: PathBuf, to: &str| std::os::unix::fs::symlink(from, top.join(to)).unwrap();
        link(outside.path().to_path_buf(), &at("linked"));
        link(
            outside.path().join("s-1-1-a"),
            &format!("{}/s-1-1-a", at("one")),
        );
        for name in ["build/x", "deps/x", ".fingerprint/x"] {
            put(top, &format!("target/release/{name}"), "");
        }
        std::fs::create_dir(outside.path().join("all")).unwrap();
        for name in ["s-1-1-a/x", "s-2-1-a/x", "s-1-1.lock", "s-2-1.lock"] {
            put(outside.path(), &format!("all/two-1abc/{name}"), "");
        }
        link(outside.path().join("all"), "target/release/incremental");

        let (before, beyond) = (files(top), files(outside.path()));
        forget_older_sessions(top);
        let left = files(top);
        let gone: Vec<&String> = before.iter().filter(|f| !left.contains(f)).collect();
        let many = at("many");
        assert_eq!(
            gone,
            [
                &format!("{many}/s-100-1b-bb/dep-graph.bin"),
                &format!("{many}/s-100-1b.lock"),
                &format!("{many}/s-zz-1a-aa/dep-graph.bin"),
                &format!("{many}/s-zz-1a.lock"),
            ]
        );
        assert_eq!(files(outside.path()), beyond);
    }

    #[test]
    fn only_what_cargo_keeps_right_by_itself_stays() {
        let dir = testdir::TestDir::new("workroom-cargos", "stays");
        let top = dir.path();
        assert!(!any_in(top));
        let (script, ran) = ("0123456789abcdef", "fedcba9876543210");
        let mut stays = vec![
            "built/target/.rustc_info.json".to_string(),
            "built/target/CACHEDIR.TAG".to_string(),
        ];
        for profile in ["built/target/debug", "built/target/some-target/release"] {
            let before = stays.len();
            stays.extend(
                [
                    format!(".fingerprint/own-{script}/x"),
                    format!("build/own-{script}/build_script_build-{script}.d"),
                    format!("build/ring-{script}/build_script_build-{script}.d"),
                    format!("deps/libown-{script}.rlib"),
                    format!("deps/own-{script}"),
                    format!("deps/own-{script}.own.1-cgu.0.rcgu.o"),
                    format!("examples/shown-{script}"),
                    "incremental/own-3abc/s-1/x".to_string(),
                ]
                .map(|n| format!("{profile}/{n}")),
            );
            for name in &stays[before..] {
                put(top, name, "x");
            }
            let of = |package: &str, sources: &str| {
                let at = format!("{profile}/build/{package}-{script}");
                let name = format!("{at}/build_script_build-{script}.d");
                put(top, &name, &format!("{WORK}/{name}: {sources}\n\nx:\n"));
            };
            of(
                "own",
                "crates/own/build.rs /elsewhere/cargo/registry/src/i/x.rs",
            );
            of("ring", "/elsewhere/cargo/registry/src/i/ring-1/build.rs");
            // What goes.
            for name in [
                "own".to_string(),
                "own.d".to_string(),
                ".cargo-lock".to_string(),
                "by-make/x".to_string(),
                "deps/libown.so".to_string(),
                "deps/helper.o".to_string(),
                "examples/shown".to_string(),
                format!(".fingerprint/own-{ran}/run-build-script"),
                format!("build/own-{ran}/output"),
                format!("build/own-{ran}/out/list"),
                // As something lies beside what Cargo built, nobody can say which script needs it.
                format!(".fingerprint/ring-{ran}/run-build-script"),
                format!("build/ring-{ran}/output"),
                format!("build/ring-{ran}/out/made"),
                // A script nobody knows the source of.
                format!("build/lost-{ran}/out/list"),
            ] {
                put(top, &format!("{profile}/{name}"), "x");
            }
        }
        for name in [
            "built/stamps.json",
            "built/target/.rustc_info.json",
            "built/target/CACHEDIR.TAG",
            "built/target/tmp/kept-by-a-test",
            "built/target/doc/index.html",
            "built/target/some-target/x",
            "dist/page.js",
        ] {
            put(top, name, "x");
        }
        std::os::unix::fs::symlink("/", top.join("built/target/debug/link")).unwrap();
        assert!(any_in(top));
        keep_only(top, WORK, ALL).unwrap();
        stays.sort();
        assert_eq!(files(top), stays);
        // Once more changes nothing.
        keep_only(top, WORK, ALL).unwrap();
        assert_eq!(files(top), stays);
    }

    /// A folder of Cargo's with one package of the project's and one from elsewhere, whose script said `said`.
    fn two_packages(top: &Path, said: &str) {
        let (script, ran) = ("0123456789abcdef", "fedcba9876543210");
        let source = "/elsewhere/ring-1/src/lib.rs";
        let made = format!("{WORK}/target/debug/build/ring-{ran}/out/made.rs");
        for (name, text) in [
            (".rustc_info.json".into(), "{}".into()),
            (format!("debug/.fingerprint/ring-{ran}/x"), "x".into()),
            (format!("debug/.fingerprint/own-{script}/x"), "x".into()),
            (
                format!("debug/build/ring-{script}/build_script_build-{script}.d"),
                format!("x: {source}\n"),
            ),
            (format!("debug/build/ring-{ran}/output"), said.into()),
            (format!("debug/build/ring-{ran}/out/made.rs"), "x".into()),
            (
                format!("debug/deps/ring-{script}.d"),
                format!("x: {source} {made}\n"),
            ),
            (format!("debug/deps/libring-{script}.rlib"), "x".into()),
            (
                format!("debug/deps/own-{script}.d"),
                format!("x: crates/own/src/lib.rs {source}\n"),
            ),
            (format!("debug/deps/libown-{script}.rlib"), "x".into()),
            (format!("debug/deps/own-{script}.1.rcgu.o"), "x".into()),
            (format!("debug/deps/unlisted-{script}"), "x".into()),
            (
                "debug/deps/own.d".into(),
                "x: crates/own/src/lib.rs\n".into(),
            ),
            ("debug/deps/libown.so".into(), "x".into()),
            ("debug/libown.d".into(), "x".into()),
            ("debug/.cargo-lock".into(), String::new()),
        ] {
            put(&top.join("target"), &name, &text);
        }
        let debug = top.join("target/debug");
        for (from, to) in [
            (format!("deps/libown-{script}.rlib"), "libown.rlib"),
            ("deps/libown.so".into(), "libown.so"),
        ] {
            std::fs::hard_link(debug.join(from), debug.join(to)).unwrap();
        }
    }

    #[test]
    fn a_script_from_elsewhere_stays_unless_it_names_the_project_or_wrote_beside_its_folder() {
        let in_its_own = format!("cargo::rustc-link-search={WORK}/target/debug/build/ring-1/out\n");
        for (n, (said, beside, scripts, stays)) in [
            (in_its_own.clone(), None, true, true),
            (in_its_own.clone(), None, false, false),
            (in_its_own.clone(), Some("debug/libmade.so"), true, false),
            (in_its_own.clone(), Some("debug/made/x"), true, false),
            (
                in_its_own.clone(),
                Some("debug/deps/libmade.so"),
                true,
                false,
            ),
            (
                format!("{in_its_own}cargo::rustc-link-search={WORK}/native"),
                None,
                true,
                false,
            ),
            (
                format!("cargo::rustc-link-search={WORK}/target/debug/made"),
                None,
                true,
                false,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let dir = testdir::TestDir::new("workroom-cargos", &format!("script{n}"));
            two_packages(dir.path(), &said);
            if let Some(name) = beside {
                put(&dir.path().join("target"), name, "x");
            }
            keep_only(dir.path(), WORK, Stays { own: true, scripts }).unwrap();
            let left = files(dir.path());
            for part in ["build", ".fingerprint"] {
                let at = format!("target/debug/{part}/ring-fedcba9876543210/");
                assert_eq!(
                    left.iter().any(|f| f.starts_with(&at)),
                    stays,
                    "{n}: {left:?}"
                );
            }
            assert!(left.contains(&"target/debug/deps/libown-0123456789abcdef.rlib".into()));
        }
    }

    #[test]
    fn where_a_file_is_gone_nothing_that_was_built_from_the_projects_files_stays() {
        let dir = testdir::TestDir::new("workroom-cargos", "gone");
        two_packages(dir.path(), "");
        keep_only(dir.path(), WORK, Stays { own: false, ..ALL }).unwrap();
        let mut left = files(&dir.path().join("target/debug"));
        left.retain(|f| f.starts_with("deps/"));
        let ring = ["libring-0123456789abcdef.rlib", "ring-0123456789abcdef.d"];
        assert_eq!(left, ring.map(|n| format!("deps/{n}")));
    }

    #[test]
    fn a_list_with_one_file_of_the_project_is_the_projects_wherever_it_is_named_from() {
        let dir = testdir::TestDir::new("workroom-cargos", "lists");
        let build = Path::new("/workroom/work/target/debug/build");
        for (sources, elsewhere) in [
            ("crates/a/build.rs", false),
            ("/workroom/work/vendor/a/build.rs", false),
            ("/elsewhere/a/build.rs", true),
            ("/elsewhere/a/build.rs /workroom/work/x.rs", false),
            (
                "/elsewhere/a.rs /workroom/work/target/debug/build/a-1/out/b.rs",
                true,
            ),
            ("/workroom/work/target/debug/build/a-1/out/b.rs", false),
            ("/elsewhere/../workroom/work/x.rs", false),
            ("/elsewhere/a/src/../README.md", true),
            ("/elsewhere/with\\ space/build.rs", false),
            ("", false),
        ] {
            put(dir.path(), "x.d", &format!("/x: {sources}\n"));
            let list = dir.path().join("x.d");
            assert_eq!(from_elsewhere(&list, WORK, build), elsewhere, "{sources}");
        }
        assert!(!from_elsewhere(&dir.path().join("none.d"), WORK, build));
        assert_eq!(script_from_elsewhere(dir.path(), WORK, build), None);
    }

    #[test]
    fn cargos_settings_are_known_by_their_place() {
        for (path, is) in [
            (".cargo/config.toml", true),
            ("crates/a/.cargo/config", true),
            (".cargo/config.toml//", true),
            ("x.cargo/config.toml", false),
            ("config.toml", false),
        ] {
            assert_eq!(is_settings(path), is, "{path}");
        }
    }

    #[test]
    fn a_folder_laid_out_in_another_way_is_not_cargos() {
        let dir = testdir::TestDir::new("workroom-cargos", "other");
        put(dir.path(), "target/.rustc_info.json", "{}");
        put(dir.path(), "target/debug/build/p/0123/out/x", "x");
        assert!(!any_in(dir.path()));
        put(dir.path(), "target/debug/deps/p", "x");
        put(dir.path(), "target/debug/.fingerprint/p", "x");
        assert!(any_in(dir.path()));
        std::fs::remove_file(dir.path().join("target/.rustc_info.json")).unwrap();
        assert!(!any_in(dir.path()));
    }
}
