//! Area: Checks.
//!
//! What one run is given of what was built before it, and what it leaves for the next ([`Kept`]): how far the kept build
//! fits its files, that it has begun, what the command changed in them, and that it has ended.

use super::files::{clock, hash_of, link_hash, next, time_of};
use super::files::{Seen, Time, ANOTHER, OWN, REWRITTEN};
use super::settle::{built_among_packages, holds_packages, is_makefile, settle};
use super::*;

/// How far what was built fits the files as they are.
#[derive(Debug, PartialEq)]
pub(super) enum Fit {
    Whole,
    OnlyCargos(String, cargos::Stays),
    Not(String),
}

/// Has the folder `own` each file, folder and link that `kept` has?
fn has_all_of(own: &Path, kept: &Path) -> std::io::Result<bool> {
    if !std::fs::symlink_metadata(own)?.is_dir() {
        return Ok(false);
    }
    let packages = holds_packages(kept);
    for entry in std::fs::read_dir(kept)? {
        let entry = entry?;
        let name = entry.file_name();
        if packages && name.to_str().is_some_and(built_among_packages) {
            continue;
        }
        let (at, kind) = (own.join(&name), entry.file_type()?);
        let there = std::fs::symlink_metadata(&at).is_ok_and(|m| m.file_type() == kind);
        if !there
            || kind.is_dir() && !has_all_of(&at, &entry.path())?
            || kind.is_symlink() && std::fs::read_link(&at)? != std::fs::read_link(entry.path())?
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Has the agent's work copy `copy` a folder of its own, with something in it, for each of the build's folders `kept`? One
/// that holds nothing and that git leaves out (`ignored`) counts as not there ([`check::nobodys`]).
pub(super) fn built_itself(kept: &[OsString], copy: &Path, ignored: impl Fn(&str) -> bool) -> bool {
    let own = check::top_names(copy);
    !kept.is_empty()
        && kept.iter().all(|name| own.contains(name))
        && check::nobodys(copy, kept, ignored).is_empty()
}

/// A run whose build output is kept in a folder of its own, for [`Engine::check_in_sandbox`].
pub(in crate::engine) struct Kept {
    pub(in crate::engine) folder: PathBuf,
    /// The files the build in it was made from. None only while [`Kept::settle`] has them.
    pub(super) files: Option<Files>,
    /// As [`settle`] takes it.
    pub(super) touched: Option<Time>,
    /// Whose runs these are; none for the ready-made build itself.
    pub(super) task: Option<i64>,
    /// Where [`Kept::waits`] says why the run uses the task's own copy instead of the kept or ready-made build.
    pub(super) tell: Option<Weak<Engine>>,
    /// What was kept could not be used with the files as they are, so the run builds from nothing.
    pub(super) from_nothing: bool,
    /// When the run before this one ended, and when this one began.
    before: Option<Time>,
    began: Option<Time>,
    /// When the copying of the work for this run began: what has a later time was written then or after it.
    copied: Option<Time>,
    /// This is a task's first run, and it is to start from the project's ready-made build, which is here: `folder` has
    /// nothing yet ([`Engine::settle_kept`]).
    pub(super) ready: Option<PathBuf>,
    /// The copy of it that is there already: `ready` is where that is.
    pub(super) ahead: Option<Arc<Copying>>,
    /// Why there is no copy, where it is a first run without one.
    pub(super) no_copy: Option<String>,
    /// Nothing was kept as this run was asked for. What is there later was given meanwhile.
    pub(super) first: bool,
    /// The folders of the agent's work copy that count as if they were not there ([`check::nobodys`]), for this run.
    pub(in crate::engine) nobodys: Vec<OsString>,
    /// What git leaves out of a commit in this run's work, as [`settle`] takes it.
    left_out: Set<String>,
}

impl Kept {
    pub(super) fn at(folder: PathBuf, touched: Option<Time>) -> Kept {
        let files = std::fs::read_to_string(list_of(&folder))
            .ok()
            // A list that cannot be read says of no file that it is as it was.
            .map(|text| Files::read(&text).unwrap_or_default());
        Kept {
            folder,
            // A build of a commit's files is always listed. A task's without a list is from before Workroom listed them.
            files: files.or_else(|| {
                Some(if touched.is_none() {
                    Files::default()
                } else {
                    Files::unknown(Some(clock()))
                })
            }),
            touched,
            task: None,
            tell: None,
            from_nothing: false,
            before: None,
            began: None,
            copied: None,
            ready: None,
            ahead: None,
            no_copy: None,
            first: false,
            nobodys: Vec::new(),
            left_out: Set::new(),
        }
    }

    /// Does the agent's work copy, `copy`, have a folder of its own for each one that is kept? Then it has built there
    /// itself, at its own place. The run finds that build there, with the files' own times, as in a project without a
    /// ready-made build; what is kept waits for a run that needs it, and nothing is added to it. In a folder that holds
    /// nothing and that git leaves out (`ignored`) nobody has built.
    pub(in crate::engine) fn waits(&self, copy: &Path, ignored: impl Fn(&str) -> bool) -> bool {
        if !self.same_place() || self.touched.is_none() {
            return false;
        }
        let from = self.ready.as_ref().unwrap_or(&self.folder);
        let kept = check::top_names(from);
        if !built_itself(&kept, copy, ignored) {
            return false;
        }
        if let (Some(task_id), Some(engine)) =
            (self.task, self.tell.as_ref().and_then(Weak::upgrade))
        {
            engine.tell(task_id, 0, &self.waits_note(&kept));
        }
        true
    }

    fn waits_note(&self, kept: &[OsString]) -> String {
        let mut names: Vec<String> = kept
            .iter()
            .map(|n| format!("`{}/`", n.to_string_lossy()))
            .collect();
        names.sort();
        let (folders, those) = if names.len() == 1 {
            (names[0].clone(), "that folder is")
        } else {
            let last = names.pop().unwrap_or_default();
            (
                format!("{} and {last}", names.join(", ")),
                "those folders are",
            )
        };
        if self.ready.is_some() {
            format!(
                "This test run uses {folders} from the task's own copy instead of the project's ready-made build; \
                 once {those} gone, later runs start from the project's ready-made build."
            )
        } else {
            format!(
                "This test run uses {folders} from the task's own copy instead of the build kept for this task's test \
                 runs, which is put aside meanwhile; once {those} gone, later runs start from it again."
            )
        }
    }

    /// The work is about to be copied for this run.
    pub(in crate::engine) fn copies(&mut self) {
        self.copied = Some(clock());
    }

    /// Does the run find its work at the place the build was made at?
    pub(in crate::engine) fn same_place(&self) -> bool {
        self.files.as_ref().is_some_and(|f| !f.apart)
    }

    /// Do the ignore rules of the work leave out each folder of the build in `from`? Only such a folder is ever kept.
    /// But a ready-made build is by the rules of its commit, and the task may have others.
    pub(super) fn all_ignored(&self, from: &Path, ignored: impl Fn(&str) -> bool) -> bool {
        !self.files.as_ref().is_some_and(|f| f.ready)
            || check::top_names(from)
                .iter()
                .all(|name| name.to_str().is_some_and(|n| ignored(&format!("{n}/"))))
    }

    /// Is this the build of a commit's files, and of no agent's work copy?
    pub(in crate::engine) fn of_a_commit(&self) -> bool {
        self.touched.is_none()
    }

    /// Give the files of `work`, copied from `source`, their times, before the build in `from` is put beside them, and say
    /// how far it can be used with them. `ignored`: what git leaves out of a commit there, or why nobody can say. Where
    /// only what Cargo built can be used, the caller removes the rest.
    pub(super) fn settle(
        &mut self,
        (work, source): (&Path, &Path),
        from: &Path,
        ignored: Result<Vec<String>, String>,
    ) -> Fit {
        let old = self.files.take().unwrap_or_default();
        self.before = old.ended;
        // Files with times nobody can vouch for: nothing that was built is used with them.
        let settled = ignored.and_then(|names| {
            // One that counts as not there is no folder of the task's to list, also where git does not name it.
            let nobodys = self.nobodys.iter().filter_map(|n| n.to_str());
            self.left_out = names
                .into_iter()
                .chain(nobodys.map(|n| format!("{n}/")))
                .collect();
            let cargos = cargos::any_in(from);
            settle(work, source, &old, self.touched, &self.left_out, cargos)
                .map_err(|e| format!("its files cannot be read: {e}"))
        });
        let (mut new, mut why_not, only_cargos) = settled.map_or_else(
            |why| {
                let apart = old.apart;
                let files = Files {
                    apart,
                    ..Files::default()
                };
                (files, Some(why), None)
            },
            |s| (s.files, s.why_not, s.only_cargos),
        );
        // Of a folder that both have, the agent's is used. What is kept was built beside the other one, so the agent's has
        // to have all that was there. What it has besides is new (see `settle`). One that holds nothing is not used.
        if why_not.is_none() && old.ready {
            let lacks = check::top_names(from).into_iter().find(|name| {
                let own = work.join(name);
                !self.nobodys.contains(name)
                    && std::fs::symlink_metadata(&own).is_ok()
                    && !has_all_of(&own, &from.join(name)).unwrap_or(false)
            });
            why_not = lacks.map(|name| {
                let name = name.to_string_lossy();
                format!(
                    "the task has a folder {name} of its own, without all that the build has in it"
                )
            });
        }
        if why_not.is_some() {
            new.ready = false;
        }
        self.began = Some(clock());
        self.files = Some(new);
        if let Some(why) = why_not {
            self.start_anew();
            return Fit::Not(why);
        }
        self.write_begun();
        only_cargos.map_or(Fit::Whole, |(why, stays)| Fit::OnlyCargos(why, stays))
    }

    /// The run builds from nothing, and what the task builds from now on is its own.
    pub(super) fn start_anew(&mut self) {
        self.from_nothing = true;
        self.empty();
        if let Some(files) = &mut self.files {
            files.ready = false;
        }
        self.write_begun();
    }

    /// Until the run has ended nobody can say when it did: a list of a run that was cut off says so.
    pub(super) fn write_begun(&self) {
        if let Some(files) = &self.files {
            self.write(files);
        }
    }

    /// The build of a commit's files has ended, and nothing runs in `work` any more. A file that is not as it was given, or
    /// was written meanwhile and put back, is listed as written by the build: a task has the commit's. A build may give
    /// files older times of its own.
    pub(in crate::engine) fn look_again(&mut self, work: &Path) {
        let Some(files) = &mut self.files else {
            return;
        };
        let began = self.began.unwrap_or(ANOTHER);
        let mut as_given = Set::new();
        let mut left = vec![String::new()];
        while let Some(rel) = left.pop() {
            // Only real folders are entered, and only files that were given are read.
            for entry in std::fs::read_dir(work.join(&rel))
                .into_iter()
                .flatten()
                .flatten()
            {
                let (Ok(name), Ok(kind)) = (entry.file_name().into_string(), entry.file_type())
                else {
                    continue;
                };
                let (at, path) = (entry.path(), format!("{rel}{name}"));
                let (key, sha) = if kind.is_dir() {
                    left.extend(Some(format!("{path}/")).filter(|p| files.files.contains_key(p)));
                    continue;
                } else if kind.is_symlink() {
                    (format!("{path}//"), link_hash(&at))
                } else if let Some(given) = files.files.get(&path).filter(|_| kind.is_file()) {
                    let as_long = entry.metadata().is_ok_and(|m| {
                        m.len() == given.size
                            && (m.mode() & 0o100 != 0) == given.runs
                            && (time_of(&m) == given.given || time_of(&m) < began)
                    });
                    if !as_long {
                        continue;
                    }
                    (path, hash_of(&at))
                } else {
                    continue;
                };
                if files
                    .files
                    .get(&key)
                    .is_some_and(|f| sha.is_ok_and(|s| s == f.sha))
                {
                    as_given.insert(key);
                }
            }
        }
        for (path, seen) in &mut files.files {
            let folder = path.ends_with('/') && !path.ends_with("//");
            if !folder && !as_given.contains(path) {
                seen.sha = REWRITTEN.into();
            }
        }
    }

    /// A task's run has ended, and nothing runs in `work` any more. A file that the command changed there or took away is
    /// new to the next run, which has the agent's: what was built may be from the other content. So its time in the list is
    /// one after the build, and each that was later than it stays so: it may be what the file is made from. It costs a look
    /// at each listed file, and reads only one that was touched and whose hash is listed. Links are not looked at,
    /// and what git leaves out is known by its time, size and run bit alone: put back with those, it is as it was given.
    pub(in crate::engine) fn look_for_changes(&mut self, work: &Path) {
        let Some(files) = &mut self.files else {
            return;
        };
        let began = self.began.unwrap_or(ANOTHER);
        let end = next(clock().max(self.before.unwrap_or(ANOTHER)));
        let package = |p: &String| Some(p.strip_suffix(".cargo-checksum.json")?.to_string());
        let vendored: Vec<String> = files.files.keys().filter_map(package).collect();
        let top = std::fs::canonicalize(work).unwrap_or_default();
        // Each by the time it was given, with the one from which on it is new.
        let mut in_order: BTreeMap<Time, Vec<(&mut Seen, Option<Time>)>> = BTreeMap::new();
        for (path, seen) in files.files.iter_mut().filter(|(p, _)| !p.ends_with("//")) {
            let at = top.join(path);
            let mut new = Some(end);
            let meta = std::fs::symlink_metadata(&at).ok();
            if path.ends_with('/') {
                new = None;
            } else if let Some(m) = meta.filter(|m| m.is_file()) {
                let as_long = m.len() == seen.size && (m.mode() & 0o100 != 0) == seen.runs;
                // The time of its last change of any kind: no command can set that one back, as it can the other.
                let touched = (m.ctime(), m.ctime_nsec() as u32);
                let time = time_of(&m);
                // Nothing is read through a link that the command put on the way there.
                let real = || std::fs::canonicalize(&at).is_ok_and(|a| a == at);
                let same = || real() && hash_of(&at).is_ok_and(|h| h == seen.sha);
                let own = seen.sha == OWN || self.left_out.contains(path);
                if as_long && time == seen.given && (own || touched <= began) {
                    new = None;
                } else if as_long && seen.sha.len() == 64 && same() {
                    // The same content again: what was built before that may be from another, what was built after it is
                    // not. One that only got an older time was not written.
                    new = (time == seen.given || time >= began).then_some(touched);
                }
            } else if seen.sha == OWN && Path::new(path).ancestors().any(holds_packages) {
                // Tools move installed packages out of the way.
                new = None;
            }
            // What no time can tell of (see `settle`) is listed as another one.
            let untold = || {
                files.ready && (is_makefile(path) || cargos::is_settings(path))
                    || vendored.iter().any(|package| path.starts_with(package))
            };
            if new.is_some() && untold() {
                seen.sha = REWRITTEN.into();
            }
            in_order.entry(seen.given).or_default().push((seen, new));
        }
        let mut last: Option<Time> = None;
        for (given, those) in in_order {
            let from = last.map_or(given, |t| given.max(next(t)));
            for (seen, new) in those {
                seen.given = new.map_or(from, |t| t.max(from));
                if new.or(last).is_some() {
                    last = last.max(Some(seen.given));
                }
            }
        }
    }

    /// The run has ended.
    pub(in crate::engine) fn ended(&mut self) {
        if let Some(mut files) = self.files.take() {
            // Never before what it was given, nor before the end of the run before: a clock may be set back meanwhile, and
            // what is built is as new as that.
            let given = files.files.values().map(|f| f.given).max();
            files.ended = Some(clock()).max(self.before).max(given);
            let began = self.copied.or(self.began);
            files.began = began.filter(|_| !files.ready && !self.of_a_commit());
            self.write(&files);
            self.files = Some(files);
        }
    }

    /// Without its list nobody can say what a build was made from: where that cannot be written the build goes.
    fn write(&self, files: &Files) {
        let written = crate::fsutil::write_atomic(
            &list_of(&self.folder),
            files.text().as_bytes(),
            crate::fsutil::WriteOpts::PRIVATE,
        );
        if written.is_err() {
            self.empty();
        }
    }

    pub(super) fn empty(&self) {
        for name in check::top_names(&self.folder) {
            check::remove_tree(&self.folder.join(name));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::settle::tests::{Folder, ENDED, TOUCHED};
    use super::*;

    #[test]
    fn a_file_that_the_build_wrote_anew_is_not_taken_for_the_commits() {
        let (base, task) = (Folder::new("anew"), Folder::new("anew-task"));
        for f in [&base, &task] {
            f.put("version", "one", (10, 0));
            f.put("same", "one", (10, 0));
            f.put("src/deep", "one", (10, 0));
            f.link("current", "same");
        }
        let built = |change: &dyn Fn()| {
            let mut kept = Kept::at(base.0.path().join("none"), None);
            kept.files = Some(base.built(ENDED));
            kept.began = Some((2500, 0));
            change();
            kept.look_again(&base.work());
            kept.files.unwrap()
        };
        // Put back once it was used: only its time says so. One given an older time by the build is as it was.
        let files = built(&|| {
            base.put("version", "one", (3000, 0));
            base.put("same", "one", (9, 0));
        });
        assert!(task.settle(&files, TOUCHED, &[]).1);
        assert!(task.time("version") > ENDED && task.time("same") == (10, 0));
        base.put("same", "one", (10, 0));
        task.put("version", "one", (10, 0));
        // Written again in the same size, with the same time.
        let files = built(&|| base.put("version", "two", (10, 0)));
        assert!(task.settle(&files, TOUCHED, &[]).1);
        assert_eq!(
            (task.time("same"), task.time("src/deep")),
            ((10, 0), (10, 0))
        );
        assert!(task.time("version") > ENDED);
        // Also for the next build, whose commit has the file in the same place, with the same time.
        base.put("version", "one", (10, 0));
        let mut files = files;
        for f in files.files.values_mut() {
            f.was = (10, 0);
        }
        assert!(base.settle(&files, None, &[]).1);
        assert!(base.time("version") > ENDED);
        // A link has no time that could say so.
        let files = built(&|| base.link("current", "version"));
        assert!(!task.settle(&files, TOUCHED, &[]).1);
    }

    #[test]
    fn a_first_run_uses_the_agents_own_folder_only_with_all_that_the_kept_one_has() {
        let t = testdir::TestDir::new("workroom-ready", "both");
        let (base, task) = (Folder::new("both-base"), Folder::new("both-task"));
        for f in [&base, &task] {
            f.put("src/a", "one", (10, 0));
        }
        let used = |n: usize| {
            let keep = t.path().join(format!("a{n}"));
            std::fs::create_dir_all(keep.join("node_modules/a")).unwrap();
            std::fs::create_dir_all(keep.join("node_modules/.cache")).unwrap();
            std::fs::create_dir_all(keep.join("dist")).unwrap();
            std::fs::write(keep.join("node_modules/a/index.js"), "x").unwrap();
            std::fs::write(list_of(&keep), base.built(ENDED).text()).unwrap();
            let mut kept = Kept::at(keep.clone(), TOUCHED);
            kept.settle(
                (&task.work(), &task.work()),
                &keep,
                Ok(vec!["node_modules/".into()]),
            );
            keep.join("dist").is_dir()
        };
        assert!(used(1), "the agent has none");
        std::fs::create_dir_all(task.work().join("node_modules/a")).unwrap();
        assert!(
            !used(2),
            "what is in dist may be from a package that the agent does not have"
        );
        task.put("node_modules/a/index.js", "x", (5, 0));
        assert!(used(3));
    }

    #[test]
    fn a_folder_that_counts_as_not_there_costs_no_build_when_it_comes_or_goes() {
        let t = testdir::TestDir::new("workroom-ready", "nobodys");
        let (base, task) = (Folder::new("nobodys-base"), Folder::new("nobodys-task"));
        for f in [&base, &task] {
            f.put("src/a", "one", (10, 0));
        }
        let keep = t.path().join("a1");
        std::fs::create_dir_all(keep.join("out")).unwrap();
        std::fs::write(keep.join("out/a"), "x").unwrap();
        std::fs::write(list_of(&keep), base.built(ENDED).text()).unwrap();
        // Git may not name it among what it leaves out, as when a file in it is tracked and gone.
        let run = |nobodys: &[&str]| {
            let mut kept = Kept::at(keep.clone(), TOUCHED);
            kept.nobodys = nobodys.iter().map(OsString::from).collect();
            let work = task.work();
            let fit = kept.settle((&work, &work), &keep, Ok(Vec::new()));
            kept.ended();
            fit
        };
        std::fs::create_dir_all(task.work().join("out/deep")).unwrap();
        assert_eq!(run(&["out"]), Fit::Whole);
        std::fs::remove_dir_all(task.work().join("out")).unwrap();
        assert_eq!(run(&[]), Fit::Whole, "it was no folder of the task's");
        std::fs::create_dir_all(task.work().join("out")).unwrap();
        assert!(matches!(run(&[]), Fit::Not(why) if why.contains("a folder out of its own")));
    }

    #[test]
    fn a_clock_that_was_set_back_makes_no_changed_file_old() {
        let t = testdir::TestDir::new("workroom-ready", "clock");
        let (keep, f) = (t.path().join("a1"), Folder::new("clock-task"));
        std::fs::create_dir_all(keep.join("out")).unwrap();
        for name in ["same", "first", "second"] {
            f.put(name, "one", (10, 0));
        }
        // The build ended an hour from now, as the clock says it.
        let ended = (clock().0 + 3600, 0);
        std::fs::write(list_of(&keep), f.built(ended).text()).unwrap();
        let mut built = ended;
        for (name, text) in [
            ("first", "two"),
            ("second", "two"),
            ("first", "six"),
            ("", ""),
        ] {
            if !name.is_empty() {
                f.put(name, text, clock());
            }
            let mut kept = Kept::at(keep.clone(), TOUCHED);
            kept.settle((&f.work(), &f.work()), &keep, Ok(Vec::new()));
            assert!(keep.join("out").is_dir());
            if !name.is_empty() {
                assert!(f.time(name) > built, "{name} {text}");
            }
            kept.ended();
            built = kept.files.unwrap().ended.unwrap();
            assert!(built >= ended);
        }
        // Where git cannot say what it leaves out, nothing that was built is used.
        let why = "nobody knows".to_string();
        let said =
            Kept::at(keep.clone(), TOUCHED).settle((&f.work(), &f.work()), &keep, Err(why.clone()));
        assert_eq!(said, Fit::Not(why));
        assert!(!keep.join("out").exists());
    }

    /// A run of a task in a copy of its files, in which the command does `change`: the list it leaves. Then the next run's
    /// copy is laid out, with the times that one is given: can what was built be used there?
    fn run_that(agent: &Folder, copy: &Folder, old: Files, change: &dyn Fn()) -> (Files, bool) {
        let none = copy.0.path().join("none");
        let mut kept = Kept::at(none.clone(), TOUCHED);
        kept.files = Some(old);
        let settle = |kept: &mut Kept| {
            check::remove_tree(&copy.work());
            let mut cp = Command::new("cp");
            let cp = cp.arg("-a").args([agent.work(), copy.work()]);
            assert!(cp.status().unwrap().success());
            let ignored = Ok(vec!["gen/".to_string(), "ui.js".to_string()]);
            kept.settle((&copy.work(), &agent.work()), &none, ignored)
        };
        settle(&mut kept);
        // The file system's clock goes in steps: go on once it is past the run's beginning.
        copy.put("../probe", "", ENDED);
        while Some(copy.time("../probe")) <= kept.began {
            std::fs::write(copy.work().join("../probe"), "").unwrap();
        }
        change();
        kept.look_for_changes(&copy.work());
        kept.ended();
        let files = kept.files.clone().unwrap();
        (files, settle(&mut kept) == Fit::Whole)
    }

    #[test]
    fn a_file_that_a_run_changed_or_took_away_in_its_copy_is_new_to_the_next() {
        let (f, copy) = (Folder::new("own-edit"), Folder::new("own-edit-copy"));
        std::fs::create_dir_all(f.work().join("gen")).unwrap();
        let names = ["edited", "back", "gone", "src/deep", "gen/own", "gen/gone"];
        f.put("same", "one", (100, 0));
        for name in names {
            f.put(name, "one", (100, 0));
        }
        let first = run_that(&f, &copy, Files::unknown(None), &|| {}).0;
        // Nothing was changed: nothing is new.
        let second = run_that(&f, &copy, first, &|| {}).0;
        for name in names {
            assert_eq!(copy.time(name), (100, 0), "{name}");
        }
        let before = clock();
        run_that(&f, &copy, second, &|| {
            copy.put("edited", "two", (100, 0));
            // Put back with the time it had.
            copy.put("back", "two", (3000, 0));
            copy.put("back", "one", (100, 0));
            copy.put("gen/own", "two", (3000, 0));
            std::fs::remove_file(copy.work().join("gone")).unwrap();
            std::fs::remove_file(copy.work().join("gen/gone")).unwrap();
            check::remove_tree(&copy.work().join("src"));
        });
        for name in names {
            assert!(copy.time(name) > before, "{name}");
        }
        assert_eq!(copy.time("same"), (100, 0));
    }

    #[test]
    fn what_a_run_made_anew_stays_older_than_what_the_agent_changed_after_it() {
        for ready in [false, true] {
            let (f, copy) = (Folder::new("own-order"), Folder::new("own-order-copy"));
            for name in ["made", "back", "Makefile"] {
                f.put(name, "one", (100, 0));
            }
            let mut old = f.built(ENDED);
            (old.ready, old.apart) = (ready, !ready);
            std::fs::create_dir_all(f.work().join("gen")).unwrap();
            f.put("gen/made", "one", (1100, 0));
            f.put("late", "two", (1500, 0));
            let files = run_that(&f, &copy, old, &|| {}).0;
            // Put back with an old time: only the one it is given says that it is the newest.
            f.put("back", "three", (50, 0));
            let files = run_that(&f, &copy, files, &|| {}).0;
            let before = clock();
            let write = |name| copy.put(name, "two", (3000, 0));
            let made = || ["made", "gen/made"].into_iter().for_each(write);
            let (files, fits) = run_that(&f, &copy, files, &made);
            assert!(fits, "{ready}");
            let times = ["made", "gen/made", "late", "back"].map(|n| copy.time(n));
            assert!(before < times[0] && times.is_sorted_by(|a, b| a < b));
            // No time tells of a makefile, where what was built began as a ready-made build.
            assert_eq!(run_that(&f, &copy, files, &|| write("Makefile")).1, !ready);
        }
    }

    /// As this repository's quick check does with the page's built files.
    #[test]
    fn what_git_leaves_out_is_as_it_was_given_once_a_run_put_it_back_with_its_time() {
        // In a folder that git leaves out, and left out by its own name.
        for name in ["gen/own", "ui.js"] {
            let (f, copy) = (Folder::new("own-put"), Folder::new("own-put-copy"));
            std::fs::create_dir_all(f.work().join("gen")).unwrap();
            f.put(name, "one", (100, 0));
            f.put("late", "one", (200, 0));
            let listed = run_that(&f, &copy, Files::unknown(None), &|| {}).0;
            let (files, _) = run_that(&f, &copy, listed.clone(), &|| {
                let given = copy.time(name);
                copy.put(name, "longer", (3000, 0));
                copy.put(name, "one", given);
            });
            assert_eq!(files.files, listed.files);
            let before = clock();
            let longer = || copy.put(name, "longer", (100, 0));
            run_that(&f, &copy, files, &longer);
            assert!(before < copy.time(name) && copy.time(name) < copy.time("late"));
        }
    }

    #[test]
    fn a_file_that_a_run_wrote_anew_with_the_same_content_is_as_new_as_that_writing() {
        let (f, copy) = (Folder::new("own-same"), Folder::new("own-same-copy"));
        for name in ["made", "aged"] {
            f.put(name, "one", (100, 0));
        }
        // As in a task whose build began as a ready-made one: the hashes are listed.
        let (old, before) = (f.built(ENDED), clock());
        let (files, _) = run_that(&f, &copy, old, &|| {
            std::fs::write(copy.work().join("made"), "one").unwrap();
            copy.put("aged", "one", (1, 0));
        });
        // What was built before it was written is older than it, and what was built after it is not.
        let made = copy.time("made");
        assert!(before < made && Some(made) <= files.ended);
        assert_eq!(copy.time("aged"), (100, 0));
        // It stays at that: no later run builds from it again.
        run_that(&f, &copy, files, &|| {});
        assert_eq!(copy.time("made"), made);
    }

    #[test]
    fn a_build_from_before_builds_were_listed_has_every_file_new() {
        let t = testdir::TestDir::new("workroom-ready", "unlisted");
        let (keep, f) = (t.path().join("a1"), Folder::new("unlisted-task"));
        f.put("a", "one", (100, 0));
        std::fs::create_dir_all(keep.join("out")).unwrap();
        let before = clock();
        let mut kept = Kept::at(keep.clone(), TOUCHED);
        assert!(!kept.same_place());
        let fit = kept.settle((&f.work(), &f.work()), &keep, Ok(Vec::new()));
        assert_eq!(fit, Fit::Whole);
        assert!(keep.join("out").is_dir() && f.time("a") > before);
        kept.ended();
        assert!(!Kept::at(keep, TOUCHED).same_place());
    }

    #[test]
    fn an_agents_own_build_is_used_where_it_has_all_that_is_kept() {
        let t = testdir::TestDir::new("workroom-ready", "own");
        let (keep, copy) = (t.path().join("a1"), t.path().join("copy"));
        for dir in ["out", "gen"] {
            std::fs::create_dir_all(keep.join(dir)).unwrap();
        }
        std::fs::create_dir_all(copy.join("out")).unwrap();
        std::fs::write(list_of(&keep), Files::default().text()).unwrap();
        let waits_by =
            |left_out: bool| Kept::at(keep.clone(), Some((1, 0))).waits(&copy, |_| left_out);
        let waits = || waits_by(true);
        std::fs::write(copy.join("out/a"), "x").unwrap();
        assert!(!waits(), "the agent has only a part of it");
        std::fs::create_dir_all(copy.join("gen/deep")).unwrap();
        assert!(!waits(), "in a folder that holds nothing nobody has built");
        assert!(waits_by(false), "git does not leave it out");
        std::fs::write(copy.join("gen/deep/a"), "x").unwrap();
        assert!(waits());
        std::fs::remove_file(list_of(&keep)).unwrap();
        assert!(!waits(), "nobody noted what it was made from");
    }

    #[test]
    fn a_build_goes_when_its_list_cannot_be_written() {
        let t = testdir::TestDir::new("workroom-ready", "no-list");
        let keep = t.path().join("a1");
        std::fs::create_dir_all(keep.join("out")).unwrap();
        let mut kept = Kept::at(keep.clone(), None);
        kept.ended();
        assert!(keep.join("out").is_dir());
        std::fs::remove_file(list_of(&keep)).unwrap();
        std::fs::create_dir_all(list_of(&keep).join("in the way")).unwrap();
        kept.ended();
        assert!(!keep.join("out").exists());
    }
}
