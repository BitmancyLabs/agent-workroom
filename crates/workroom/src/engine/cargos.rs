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
//!   for a file that is gone would lie in its folder still. Each runs again. Those of packages from elsewhere stay: they
//!   read nothing of the project.
//!
//! Which places those are is read off what Cargo leaves. One that lays them out in another way finds nothing kept, and
//! everything is built.

use std::path::{Path, PathBuf};

use super::check::{remove_tree, top_names};

/// How many folders below the kept one Cargo's may be: a project may keep it with notes of its own beside it.
const DEEPEST: usize = 3;
/// What Cargo has in the folder of a profile (`target/debug`).
const IN_PROFILE: [&str; 5] = [".fingerprint", "build", "deps", "examples", "incremental"];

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

/// Is this folder in `build` of a build script that was built, and of files that all lie outside the project? None when
/// it is not of one that was built, but of one that ran. The compiler's list names the project's files from its top.
fn from_elsewhere(folder: &Path, work: &str) -> Option<bool> {
    let names = top_names(folder);
    let list = names
        .iter()
        .filter_map(|n| n.to_str())
        .find(|n| n.starts_with("build_script") && n.ends_with(".d"))?;
    let list = folder.join(list);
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
        .peekable();
    Some(
        files.peek().is_some()
            && files.all(|f| f.starts_with('/') && !Path::new(f).starts_with(work)),
    )
}

/// Remove what the build scripts of the project's own packages wrote, and what says that they ran.
fn forget_scripts(profile: &Path, work: &str) -> Result<(), String> {
    let build = profile.join("build");
    let (mut ran, mut elsewhere, mut own) = (Vec::new(), Vec::new(), Vec::new());
    for name in top_names(&build) {
        let name = name.to_string_lossy().into_owned();
        match from_elsewhere(&build.join(&name), work) {
            None => ran.push(name),
            Some(true) => elsewhere.push(package(&name).to_string()),
            Some(false) => own.push(package(&name).to_string()),
        }
    }
    let goes = |name: &str| {
        let p = package(name).to_string();
        ran.iter().any(|r| r == name) && (own.contains(&p) || !elsewhere.contains(&p))
    };
    // What says that it ran goes first: without the rest Cargo would run it again, but this is not left to that.
    sweep(&profile.join(".fingerprint"), |n| !goes(n))?;
    sweep(&build, |n| !goes(n))
}

/// Keep of the build in `kept` only what Cargo made and keeps right by itself. `work`: where the project's files lay as
/// it was made.
pub(super) fn keep_only(kept: &Path, work: &str) -> Result<(), String> {
    let cargos = built_in(kept, DEEPEST);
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
            forget_scripts(profile, work)?;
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
                    format!(".fingerprint/ring-{ran}/run-build-script"),
                    format!("build/own-{script}/build_script_build-{script}.d"),
                    format!("build/ring-{script}/build_script_build-{script}.d"),
                    format!("build/ring-{ran}/out/made"),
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
        keep_only(top, WORK).unwrap();
        stays.sort();
        assert_eq!(files(top), stays);
        // Once more changes nothing.
        keep_only(top, WORK).unwrap();
        assert_eq!(files(top), stays);
    }

    #[test]
    fn a_build_script_of_a_package_in_the_project_counts_as_its_own_wherever_it_is_named_from() {
        let dir = testdir::TestDir::new("workroom-cargos", "scripts");
        for (n, (sources, elsewhere)) in [
            ("crates/a/build.rs", false),
            ("/workroom/work/vendor/a/build.rs", false),
            ("/elsewhere/a/build.rs", true),
            ("/elsewhere/a/build.rs /workroom/work/x.rs", false),
            ("/elsewhere/with\\ space/build.rs", false),
            ("", false),
        ]
        .into_iter()
        .enumerate()
        {
            let name = format!("{n}/build_script_build-1.d");
            put(dir.path(), &name, &format!("/x: {sources}\n"));
            let at = dir.path().join(n.to_string());
            assert_eq!(from_elsewhere(&at, WORK), Some(elsewhere), "{sources}");
        }
        assert_eq!(from_elsewhere(dir.path(), WORK), None);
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
