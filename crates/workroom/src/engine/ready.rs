//! A project's ready-made build: what the project's own build command makes from the newest commit of its base branch,
//! kept so that a new task's first test run (`run_check`, the quick check) starts from it and builds only what the task
//! changed, instead of everything from nothing.
//!
//! Workroom knows nothing of what is built. The person gives one command (`projects.ready_build`); what it leaves in
//! folders at the top of the work that the project's ignore rules leave out is the build, as it is for an agent's run
//! ([`super::check`], `built_out`). With no command nothing here does anything.
//!
//! **Where it comes from.** Only from here: the files of a commit of the base branch, in the check's sandbox, by the
//! person's command. It is never taken from a folder that an agent's run wrote into, or one task could hand its build to
//! the next. It may start from the ready-made build before it, which came from here too.
//!
//! **Who gets it.** A task's first run gets a copy, files of its own (with cloned blocks where the file system can), so
//! nothing a task writes reaches the kept build or another task. The sandbox is not shown the kept one. The project's
//! check never uses any of it.
//!
//! **Times and places.** Most build tools go by a file's time, and a new task's files are all newer than any build. So
//! the files a build saw are listed with their content's hash and their time ([`Files`]), and in the copy of the work
//! that a run is given, which is thrown away afterwards, a file that is as it was gets the time it had, and one that
//! changed a time after the build ([`settle`]). Where no time can tell, the build is not used: a test must never try what
//! was built before a change. Many tools also write whole paths into what they build, so the build and
//! the runs that start from it find their work at the same place (`fence::bwrap::SANDBOX_WORK`).
//!
//! **When.** When the base branch has moved (or the command has), one at a time for all projects, at the lowest priority
//! and in the line of heavy commands behind every other (`check_line.rs`), until it has waited for some minutes. A new one takes the place of the one before
//! once it is whole; one that failed or was cut off changes nothing. In `check-builds`: `sP` for project P, `sP.new`
//! while it is made, `aN` for task N's copy. A task keeps at most one, as it did before, and it goes with the task.
//!
//! **An older one fits, a newer one often does not.** A task can always start from the build of the commit it began from,
//! or of one before it, unless a file went between them. But nearly every change adds a file, and a build made after that
//! saw one that the task does not have. So before a build is replaced, each task at work that could use it and not the
//! next is given it ([`Engine::left_behind`]). What Cargo built is of use all the same (`cargos.rs`).
//!
//! **Before it is needed.** Copying takes as long as much of what it saves, and an agent reads before it runs anything. So
//! where a task is likely to make a run, its copy is made while its agent works, at the lowest priority (`ahead.rs`,
//! [`Engine::copy_ahead`]), as `aN.aheadK` with its list beside it once it is whole. The task's first run takes it over, and
//! only then, with the files as they are, is it asked whether it can be used. A turn that ends without a run leaves none.
//!
//! **A task without one.** Its runs go on from each other too, at the place of its own copy (`Files::apart`). They are given
//! their files' times by the same list, since a file that the agent put back, or wrote while a run went, may be older than
//! what was built from another content of it.

use std::collections::{BTreeMap, HashSet as Set};
use std::os::fd::OwnedFd;
use std::os::unix::fs::MetadataExt;
use std::sync::mpsc::RecvTimeoutError;
use std::sync::Weak;
use std::time::{Instant, SystemTime};

use super::ahead::{self, Copier, Copying, Start};
use super::cargos;
use super::check::tail;
use super::*;

/// The longest a build made ahead may take where a check has no end (`machine.command_minutes` is 0): nobody watches one,
/// and the builds of the other projects wait for it.
const WITH_NO_END: Duration = Duration::from_secs(6 * 60 * 60);
/// The longest command taken, as a check's.
const MAX_COMMAND: usize = 2000;
/// How much of the end of a failed build's output is kept to show.
const SAID: usize = 4000;
/// A build that starts from the one before leaves what nothing uses any more. Once it takes this many times what the
/// last one made from nothing took, the next is made from nothing.
const GROWN: f64 = 1.5;
/// For how long after a turn has ended its task still counts as at work, in seconds ([`Engine::left_behind`]).
const STILL_AT_WORK: i64 = 3600;
/// How long a run waits for its copy before that is said, and the call that asked for it comes back.
const SAID_AFTER: Duration = Duration::from_secs(2);
/// How many of a task's turns may end without a test run and still have the next one's copy made ahead.
const TURNS_WITHOUT: i64 = 2;
/// How many of a project's last tasks say whether its agents run tests, how few of them say nothing yet, and which part
/// of them must have made a run: one in so many.
const TASKS_ASKED: i64 = 10;
const TOO_FEW: usize = 3;
const ONE_IN: usize = 3;
/// In the name of a copy that is made before a task's first run, after the task's own folder and before a number.
pub(super) const AHEAD: &str = ".ahead";
/// In `sP`: the build itself, beside [`ABOUT`]. Its list of files is beside it too ([`list_of`]).
const BUILD: &str = "build";
/// In `sP`: what is in the build, with a hash of each file ([`ahead::contents`]).
const CONTENTS: &str = "contents";
/// In `sP`, written last: what it was made from and how big it is.
const ABOUT: &str = "about.json";
/// In [`ABOUT`]: it was made in place of a damaged one of the same commit. In a project's `ready_said`: that commit, until
/// the one in its place is made.
const IN_PLACE: &str = "in_place_of_damaged";
const DAMAGED: &str = "damaged";
/// Why no copy is made, or goes on, where the disk is short.
pub(super) const NO_ROOM: &str = "the disk has too little room for it";
/// Why none is made for a run with no sandbox: no place is the same in two of those, so the build is of no use there.
const OPEN: &str = "when this run was asked for it was to have no sandbox";
/// How long after a build failed that was to take a damaged one's place it is made again from the same commit, in seconds.
/// Until then the project has none, unlike after any other that failed, where the one before stays. It may fail each
/// time, so each pause is twice the one before, up to [`AGAIN_AT_MOST`].
const AGAIN_AFTER: i64 = 3600;
const AGAIN_AT_MOST: i64 = 24 * 3600;
/// In a project's `ready_said`, of such a one that failed: the pause until the next, in seconds. The page reads it.
const AGAIN_IN: &str = "again_in";

/// A time as the file system has it: seconds and nanoseconds.
type Time = (i64, u32);

/// The time a listed file had in the folder it was copied from, when that is another folder than the one it is compared
/// with next: no time there says anything of it.
const ANOTHER: Time = (i64::MIN, 0);
/// The hash of a file that the build itself wrote anew: what was built may be from that content, which no commit has.
const REWRITTEN: &str = "!";
/// What the first line of a list says of the build besides its end ([`Files`]).
const READY: &str = " ready";
const APART: &str = " apart";
const BEGAN: &str = " began ";
/// Why nothing is used where a file cannot be listed.
const UNLISTED: &str = "a file has a name that is no text";
/// In place of a hash: a file in a folder that git leaves out in the agent's copy, known by its time and size alone.
const OWN: &str = "own";

/// A file (or folder) as a run was given it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Seen {
    size: u64,
    /// May its owner run it? A change of that changes no time of the file.
    runs: bool,
    /// The time it had in the folder the work was copied from.
    was: Time,
    /// The time the run was given.
    given: Time,
    /// The SHA-256 of its content (of a folder's names), or `-` when it was not read.
    sha: String,
}

/// A link's, by the text of where it leads.
fn link_hash(at: &Path) -> std::io::Result<String> {
    let text = std::fs::read_link(at)?;
    Ok(ledger::hex::sha256_hex(text.as_os_str().as_encoded_bytes()))
}

/// What the runs that made a kept build were given: each file by its path, a folder with a `/` at its end.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Files {
    /// When the last of those runs had ended; none while one goes, or when it was cut off.
    ended: Option<Time>,
    /// Did a task's build begin as a ready-made one? Until the task builds from nothing there may be things in it that
    /// were built from what only the base branch has.
    ready: bool,
    /// Was it made at the place of the task's own copy, as every build of a task that had no ready-made one?
    apart: bool,
    /// From when on a time before `ended` is one that the file was written at, and so says what came before what: the work
    /// was copied for the last run from then on. None in a build that began as a ready-made one, where nobody asks.
    began: Option<Time>,
    files: BTreeMap<String, Seen>,
}

impl Files {
    /// Those of a task's build that began as no ready-made one, and of which nobody noted what it was made from: every file
    /// is new to it, in the order of their times. `ended` as there: none where there is no build.
    fn unknown(ended: Option<Time>) -> Files {
        Files {
            ended,
            apart: true,
            began: ended.and(Some(ANOTHER)),
            ..Files::default()
        }
    }

    /// A line for each. No name holds a line break: a file with one goes into no sandbox.
    fn text(&self) -> String {
        use std::fmt::Write;
        let at = |t: Time| format!("{}.{:09}", t.0, t.1);
        let ended = self.ended.map_or("-".into(), at);
        let word = |it: bool, word: &'static str| if it { word } else { "" };
        let (ready, apart) = (word(self.ready, READY), word(self.apart, APART));
        let began = self
            .began
            .map_or(String::new(), |t| format!("{BEGAN}{}", at(t)));
        let mut out = format!("{ended}{ready}{apart}{began}\n");
        for (path, f) in &self.files {
            let _ = writeln!(
                out,
                "{} {} {} {} {} {path}",
                f.size,
                if f.runs { 'x' } else { '-' },
                at(f.was),
                at(f.given),
                f.sha
            );
        }
        out
    }

    fn read(text: &str) -> Option<Files> {
        let at = |t: &str| -> Option<Time> {
            let (s, n) = t.split_once('.')?;
            Some((s.parse().ok()?, n.parse().ok()?))
        };
        let mut lines = text.lines();
        let first = lines.next()?;
        let (first, began) = match first.split_once(BEGAN) {
            Some((first, t)) => (first, Some(at(t)?)),
            None => (first, None),
        };
        let apart = first.strip_suffix(APART);
        let first = apart.unwrap_or(first);
        let ready = first.strip_suffix(READY);
        let ended = match ready.unwrap_or(first) {
            "-" => None,
            t => Some(at(t)?),
        };
        let mut files = BTreeMap::new();
        for line in lines {
            let mut parts = line.splitn(6, ' ');
            let seen = Seen {
                size: parts.next()?.parse().ok()?,
                runs: parts.next()? == "x",
                was: at(parts.next()?)?,
                given: at(parts.next()?)?,
                sha: parts.next()?.to_string(),
            };
            files.insert(parts.next()?.to_string(), seen);
        }
        Some(Files {
            ended,
            ready: ready.is_some(),
            apart: apart.is_some(),
            began,
            files,
        })
    }
}

/// Where the list of the files of the build kept in `keep` is: beside it.
pub(super) fn list_of(keep: &Path) -> PathBuf {
    let mut name = keep.file_name().unwrap_or_default().to_os_string();
    name.push(".files");
    keep.with_file_name(name)
}

/// Where a copy that is to become `keep` is made: beside it.
fn part_of(keep: &Path) -> PathBuf {
    let mut name = keep.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    keep.with_file_name(name)
}

fn clock() -> Time {
    let d = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    (d.as_secs() as i64, d.subsec_nanos())
}

fn time_of(meta: &std::fs::Metadata) -> Time {
    (meta.mtime(), meta.mtime_nsec() as u32)
}

fn set_time(at: &Path, time: Time) -> std::io::Result<()> {
    fence::sys::set_mtime(std::fs::File::open(at)?, time)
}

fn hash_of(at: &Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    let (mut file, mut part) = (std::fs::File::open(at)?, vec![0; 1 << 16]);
    loop {
        match file.read(&mut part)? {
            0 => break,
            n => hasher.update(&part[..n]),
        }
    }
    Ok(ledger::hex::hex(&hasher.finalize()))
}

/// The files of the work as a run is given them, and what is said of them ([`settle`]).
struct Settled {
    files: Files,
    /// Why what was built before cannot be used with them; none when it can.
    why_not: Option<String>,
    /// Why only what Cargo built can be, and what of that ([`cargos::keep_only`]); none when all of it can.
    only_cargos: Option<(String, cargos::Stays)>,
}

/// How far what was built fits the files as they are.
#[derive(Debug, PartialEq)]
enum Fit {
    Whole,
    OnlyCargos(String, cargos::Stays),
    Not(String),
}

/// Give each file and folder of `work`, a copy of the work made for one run in which nothing has run yet, the time it is
/// to have there beside what was built before, and list them for the next run.
///
/// - **One that is as `old` lists it** gets the time it had then.
/// - **Any other** is new to the build, and its time must be later than the last run's end, or the tools would take what
///   they built before for built from it: a task's files may well be older than a ready-made build. One that is later
///   keeps its time. The others get times right after that end, in the order they had, so that nothing is turned round
///   between a source and what the agent built from it.
/// - **What git leaves out** (`ignored`, as `git ls-files --directory` names it) is the agent's own: no build of a commit
///   saw any of it. So in a task whose build began as a ready-made one it is new as well ([`Walk::own`]).
/// - **A link** has no time a tool would look at, as they go by the file it leads to. So with one that leads elsewhere,
///   or that was not there, nothing that was built can be used. Where it leads is never looked up here: the agent chose
///   it, and its sandbox must not learn what this machine has.
/// - **One that is gone** has no time either, and what was built from it is still there. So nothing is used when a build
///   of a commit saw a file that this commit, or the task, does not have.
/// - **A makefile** has a time, but `make` does not look at it. Any change of one is as that of a link.
/// - **Cargo** (`cargos`: some of what is kept is its) knows by itself what it built from a file that is gone, and goes by
///   no makefile. So for those two what it built is used, and nothing else ([`cargos::keep_only`]). As a macro may read a
///   whole folder and tell nobody, all files are new to it where one is gone, and what it built from the project's files
///   is not used: the project's own packages are built again, and only those from elsewhere, which are most of the work,
///   are not. A package that is kept in the project (`cargo vendor`) has no times that Cargo looks at: another content
///   of one of its files is as a file that is gone.
///
/// Once a task has built from nothing, and in one that had no ready-made build, its own runs go on from each other, as
/// builds in one folder do: the rules for files that are gone, for makefiles and for what is older than the task are not
/// asked there. What is still looked for is a file that no time gives away: one put back with its old time, or written
/// while the run before went. One put back is the newest of all, for the agent may also have built from what it was between.
/// Those written while a run went keep their order, what git leaves out among them: a tool that finds what was installed or
/// generated older than what it was made from makes it again, in every run, or cannot. A link that leads elsewhere is no
/// matter where all that is there now is new itself ([`Walk::all_new`]), as with one that leads to the latest of some logs.
///
/// `source` is the folder the work was copied from, for its folders' times: a copy's have the time of the copying. No
/// link in it is followed either, as the agent may be at work in there. `touched`: from when on the agent may have
/// written in it; none where no agent does. What has a later time is new also when its content is as listed: the agent
/// may have changed it, built in that folder itself, and put it back, and what it built is in the work too, made from
/// the content between. The list of such a folder's files is only compared with; the one of a commit's files is read
/// whole (`-` for no file), so that another folder can be compared with it.
fn settle(
    work: &Path,
    source: &Path,
    old: &Files,
    touched: Option<Time>,
    ignored: &Set<String>,
    cargos: bool,
) -> std::io::Result<Settled> {
    struct Walk<'a> {
        top: &'a Path,
        old: &'a Files,
        touched: Option<Time>,
        ignored: &'a Set<String>,
        /// When the last run ended. With none nobody knows what the kept build was made from.
        ended: Time,
        new: BTreeMap<String, Seen>,
        /// What is new, by its own time.
        changed: BTreeMap<Time, Vec<String>>,
        /// What git leaves out: its time, and whether it is of a folder of installed packages.
        own: Vec<(Time, String, bool)>,
        /// The latest time a file that is as listed has in the folder the work was copied from.
        begun: Time,
        /// The latest time of what git leaves out and is new, where that is after the last run's end.
        latest: Time,
        /// The links that lead elsewhere than they did, and where to, in a build that is not `strict`.
        links: Vec<(String, PathBuf)>,
        /// The first thing found that no time can tell.
        why_not: Option<String>,
        /// Did Cargo build some of what is kept? And the first thing found that no time can tell, but Cargo can.
        cargos: bool,
        only_cargos: Option<String>,
        /// What Cargo built from the project's files is not used either: a package kept in it has changed.
        all_again: bool,
        /// Cargo's settings are as they were, and give build scripts no variables.
        same_settings: bool,
    }
    impl Walk<'_> {
        /// Nothing that was built can be used, and why, unless `fine`.
        fn need(&mut self, fine: bool, why: impl FnOnce() -> String) {
            if !fine && self.why_not.is_none() {
                self.why_not = Some(why());
            }
        }

        /// The same for what Cargo finds out by itself.
        fn need_but_for_cargo(&mut self, fine: bool, why: impl FnOnce() -> String) {
            if !self.cargos {
                self.need(fine, why);
            } else if !fine && self.only_cargos.is_none() {
                self.only_cargos = Some(why());
            }
        }

        fn see(&mut self, rel: String, at: &Path, mut found: Seen) -> std::io::Result<()> {
            let old = self.old.files.get(&rel);
            let mut same = false;
            let alike =
                |o: &&Seen| o.size == found.size && o.runs == found.runs && o.sha != REWRITTEN;
            if let Some(o) = old.filter(alike) {
                if o.was == found.was {
                    // A folder's names were read, a file with the time it had was not.
                    same = found.sha == "-" || found.sha == o.sha;
                    if same {
                        found.sha = o.sha.clone();
                    }
                } else if self.touched.is_none_or(|from| found.was < from) {
                    if found.sha == "-" && o.sha != "-" {
                        found.sha = hash_of(at)?;
                    }
                    same = found.sha != "-" && o.sha == found.sha;
                }
            }
            if self.touched.is_none() && found.sha == "-" {
                found.sha = hash_of(at)?;
            }
            match old {
                Some(o) if same => {
                    found.given = o.given;
                    if !rel.ends_with('/') {
                        self.begun = self.begun.max(found.was);
                    }
                }
                _ => {
                    self.need_but_for_cargo(!self.strict() || !is_makefile(&rel), || {
                        format!("{rel} is new or has changed")
                    });
                    if (self.strict() || self.cargos) && self.is_vendored(&rel) {
                        let why = format!(
                            "{rel}, of a package kept in the project, is new or has changed"
                        );
                        self.all_again = true;
                        if self.strict() {
                            self.need_but_for_cargo(false, || why);
                        } else {
                            self.need(false, || why);
                        }
                    }
                    self.same_settings &= !cargos::is_settings(&rel);
                    if self.ignored.contains(&rel) {
                        self.own.push((found.was, rel.clone(), false));
                    } else {
                        self.changed.entry(found.was).or_default().push(rel.clone());
                    }
                }
            }
            self.new.insert(rel, found);
            Ok(())
        }

        /// Is this a file of a package that `cargo vendor` put into the project? Each has a list of its files' sums.
        fn is_vendored(&self, rel: &str) -> bool {
            let folders = Path::new(rel).ancestors().skip(1);
            !rel.ends_with('/')
                && folders
                    .map(|f| self.top.join(f).join(".cargo-checksum.json"))
                    .any(|p| std::fs::symlink_metadata(p).is_ok())
        }

        /// May what is kept have been built from files of a commit that are not here?
        fn strict(&self) -> bool {
            self.old.ready || self.touched.is_none()
        }

        /// One that cannot be listed, so nobody could say that it changed: a file is new each time.
        fn unlisted(&mut self, entry: &std::fs::DirEntry) -> std::io::Result<()> {
            if self.strict() || !entry.file_type()?.is_file() {
                self.need(false, || UNLISTED.into());
                return Ok(());
            }
            set_time(&entry.path(), clock().max(next(self.ended)))
        }

        /// A link is listed with a `//` at its end, and by the text of where it leads.
        fn link(&mut self, rel: &str, at: &Path) -> std::io::Result<()> {
            let sha = link_hash(at)?;
            let key = format!("{rel}//");
            let as_it_was = self.old.files.get(&key).is_some_and(|o| o.sha == sha);
            if !as_it_was && !self.strict() {
                self.links.push((rel.into(), std::fs::read_link(at)?));
            } else {
                self.need(as_it_was, || {
                    format!("the link {rel} is new or leads elsewhere")
                });
            }
            self.new.insert(key, seen(0, (0, 0), sha));
            Ok(())
        }

        /// Is all that the link `rel` leads to, by its text `to`, newer than the last run's end? Only the list is asked, and
        /// only for a place in the work that no other link is on the way to, or in.
        fn all_new(&self, rel: &str, to: &Path) -> bool {
            let mut at: Vec<&str> = rel.split('/').collect();
            at.pop();
            for part in to.components() {
                match part {
                    std::path::Component::CurDir => {}
                    std::path::Component::ParentDir if at.pop().is_some() => {}
                    std::path::Component::Normal(name) => match name.to_str() {
                        Some(name) => at.push(name),
                        None => return false,
                    },
                    _ => return false,
                }
                if self.new.contains_key(&format!("{}//", at.join("/"))) {
                    return false;
                }
            }
            if at.is_empty() {
                return false;
            }
            let (at, mut any) = (at.join("/"), false);
            let below = format!("{at}/");
            let there = self.new.range(below.clone()..);
            let there = there.take_while(|(path, _)| path.starts_with(&below));
            for (path, seen) in self.new.get_key_value(&at).into_iter().chain(there) {
                if path.ends_with("//") || seen.given <= self.ended {
                    return false;
                }
                any |= !path.ends_with('/');
            }
            any
        }

        /// Note the files of a folder that git leaves out, `depth` folders below the topmost such one. A link has to
        /// stay in that one: what is there is looked at, and what is elsewhere has no time that says it is new.
        fn own(&mut self, rel: &str, depth: usize, packages: bool) -> std::io::Result<()> {
            let at = self.top.join(rel);
            let top_of_packages = !packages && holds_packages(&at);
            for entry in std::fs::read_dir(&at)? {
                let entry = entry?;
                let Ok(name) = entry.file_name().into_string() else {
                    self.unlisted(&entry)?;
                    continue;
                };
                // What tools keep among the packages, such as `node_modules/.cache`, they built.
                let packages = packages || top_of_packages && !built_among_packages(&name);
                let (rel, meta) = (format!("{rel}{name}"), entry.metadata()?);
                if meta.is_dir() {
                    self.own(&format!("{rel}/"), depth + 1, packages)?;
                } else if meta.is_file() {
                    let mut found = seen(meta.len(), time_of(&meta), OWN.into());
                    found.runs = meta.mode() & 0o100 != 0;
                    match self.old.files.get(&rel) {
                        Some(o)
                            if (o.size, o.runs, o.was) == (found.size, found.runs, found.was)
                                && o.sha == OWN =>
                        {
                            found.given = o.given
                        }
                        _ => {
                            let fine = !self.strict() || packages || !is_makefile(&rel);
                            self.need_but_for_cargo(fine, || {
                                format!("{rel} is new or has changed")
                            });
                            self.own.push((found.was, rel.clone(), packages));
                        }
                    }
                    self.new.insert(rel, found);
                } else if meta.is_symlink() && !self.strict() {
                    self.link(&rel, &entry.path())?;
                } else if meta.is_symlink() {
                    let stays = stays(&std::fs::read_link(entry.path())?, depth);
                    self.need(stays, || format!("the link {rel} leads out of its folder"));
                }
            }
            Ok(())
        }

        fn folder(&mut self, rel: &str, source: Option<OwnedFd>) -> std::io::Result<()> {
            let mut names = Vec::new();
            for entry in std::fs::read_dir(self.top.join(rel))? {
                let entry = entry?;
                let Ok(name) = entry.file_name().into_string() else {
                    self.unlisted(&entry)?;
                    continue;
                };
                let below = format!("{rel}{name}/");
                if fence::copy::is_git_folder(&name) {
                    continue;
                }
                if !self.ignored.contains(&below) {
                    names.push(name);
                } else if self.touched.is_some() {
                    self.own(&below, 0, false)?;
                }
            }
            names.sort();
            for name in &names {
                let (rel, at) = (format!("{rel}{name}"), self.top.join(rel).join(name));
                let meta = std::fs::symlink_metadata(&at)?;
                if meta.is_dir() {
                    let source = source.as_ref();
                    let source = source.and_then(|s| fence::sys::pin_at(s, name.as_ref()).ok());
                    self.folder(&format!("{rel}/"), source)?;
                } else if meta.is_file() {
                    let mut found = seen(meta.len(), time_of(&meta), "-".into());
                    found.runs = meta.mode() & 0o100 != 0;
                    self.see(rel, &at, found)?;
                } else if meta.is_symlink() {
                    self.link(&rel, &at)?;
                }
            }
            // A tool that looks at a whole folder goes by the folder's time too. The top one is left alone: the kept
            // build is moved into it after this.
            if !rel.is_empty() {
                let was = source
                    .and_then(|s| fence::sys::meta_of(s).ok())
                    .map_or(clock(), |m| m.mtime);
                let sha = ledger::hex::sha256_hex(names.join("\0"));
                self.see(rel.to_string(), &self.top.join(rel), seen(0, was, sha))?;
            }
            Ok(())
        }
    }
    fn seen(size: u64, was: Time, sha: String) -> Seen {
        Seen {
            size,
            runs: false,
            was,
            given: was,
            sha,
        }
    }
    let mut walk = Walk {
        top: work,
        old,
        touched,
        ignored,
        ended: old.ended.unwrap_or_default(),
        new: BTreeMap::new(),
        changed: BTreeMap::new(),
        own: Vec::new(),
        begun: ANOTHER,
        latest: ANOTHER,
        links: Vec::new(),
        why_not: None,
        cargos,
        only_cargos: None,
        all_again: false,
        same_settings: true,
    };
    walk.need(old.ended.is_some(), || {
        "the run that built last was cut off".into()
    });
    let from = std::fs::canonicalize(source)
        .and_then(|s| fence::sys::open_dir_no_links(&s))
        .ok();
    walk.folder("", from)?;
    if !walk.strict() && walk.cargos {
        let listed = |path: &str| walk.new.contains_key(path);
        let gone = old.files.iter().filter(|(path, _)| !listed(path));
        let vendored = gone.map(|(path, _)| path).find(|p| walk.is_vendored(p));
        if let Some(path) = vendored.cloned() {
            walk.need(false, || {
                format!("{path}, of a package kept in the project, is gone")
            });
        }
    }
    if walk.strict() {
        // What the agent built goes and comes. A file it had there and has not any more is as without a ready-made build.
        let gone: Vec<&str> = old
            .files
            .iter()
            .filter(|(path, o)| o.sha != OWN && !walk.new.contains_key(*path))
            .map(|(path, _)| path.trim_end_matches('/'))
            .collect();
        if let Some(first) = gone.first() {
            walk.need_but_for_cargo(false, || {
                format!("{first} was there and is not in this task")
            });
            walk.all_again = true;
            walk.same_settings &= !gone.iter().any(|g| cargos::is_settings(g));
        }
        if walk.all_again {
            walk.changed.clear();
            for (path, seen) in &walk.new {
                if seen.sha != OWN && !path.ends_with("//") {
                    walk.changed.entry(seen.was).or_default().push(path.clone());
                }
            }
        }
    }
    // One that is new gets a time after the files that are as they were. That turns nothing round only where it was later
    // than they are: one from before may have been built from another content of theirs, unless it was installed.
    let strict = walk.strict();
    // A time that is still to come is no time to go by: all that changes later would have to be newer than that.
    let now = if strict { (i64::MAX, 0) } else { clock() };
    let mut own: BTreeMap<Time, Vec<String>> = BTreeMap::new();
    for (was, path, packages) in std::mem::take(&mut walk.own) {
        if was <= walk.ended || was > now {
            walk.need(!strict || packages || was > walk.begun, || {
                format!("{path}, which git leaves out, is older than the task's other files")
            });
            let of = if strict { &mut walk.changed } else { &mut own };
            of.entry(was).or_default().push(path);
        } else {
            walk.latest = walk.latest.max(was);
        }
    }
    let mut last = walk.ended;
    let mut give = |was: Time, paths: &[String], last: &mut Time| {
        // One that is just later than the end may come before the last that was put there.
        *last = if was > *last { was } else { next(*last) };
        for path in paths {
            if let Some(seen) = walk.new.get_mut(path) {
                seen.given = *last;
            }
        }
    };
    if strict {
        for (was, paths) in &walk.changed {
            give(*was, paths, &mut last);
        }
    } else {
        // First those written while the last run went, in their order, then those after it.
        let began = old.began.unwrap_or(walk.ended).min(walk.ended);
        let mut real = walk.changed.split_off(&began);
        let to_come = real.split_off(&next(now));
        for (was, paths) in own.split_off(&began) {
            let into = if was > now { &mut own } else { &mut real };
            into.entry(was).or_default().extend(paths);
        }
        for (was, paths) in &real {
            give(*was, paths, &mut last);
        }
        // Those with a time that says nothing come after all that has one, and the project's own files after what git
        // leaves out: that may have been built from them.
        last = last.max(walk.latest);
        for paths in own
            .values()
            .chain(walk.changed.values())
            .chain(to_come.values())
        {
            give(ANOTHER, paths, &mut last);
        }
    }
    for (rel, to) in std::mem::take(&mut walk.links) {
        let fine = walk.all_new(&rel, &to);
        walk.need(fine, || format!("the link {rel} is new or leads elsewhere"));
    }
    for (path, seen) in &walk.new {
        // A folder's time in the copy is that of the copying; a file's is already the one it was copied with.
        if !path.ends_with("//") && (path.ends_with('/') || seen.given != seen.was) {
            set_time(&work.join(path), seen.given)?;
        }
    }
    let stays =
        cargos::Stays {
            own: !walk.all_again,
            scripts: walk.same_settings
                && walk.new.keys().filter(|p| cargos::is_settings(p)).all(|p| {
                    std::fs::read_to_string(work.join(p)).is_ok_and(|t| !t.contains("env"))
                }),
        };
    Ok(Settled {
        files: Files {
            ended: None,
            ready: old.ready && walk.why_not.is_none(),
            apart: old.apart,
            began: None,
            files: walk.new,
        },
        why_not: walk.why_not,
        only_cargos: walk.only_cargos.map(|why| (why, stays)),
    })
}

/// Does a link with this text, `depth` folders below a folder, lead to a place in that folder, whatever else is a link
/// there?
fn stays(text: &Path, depth: usize) -> bool {
    use std::path::Component;
    let up = text
        .components()
        .take_while(|c| *c == Component::ParentDir)
        .count();
    up <= depth
        && text
            .components()
            .skip(up)
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

/// Is this a folder of installed packages whose files have the times their makers gave them? Other installers give each
/// the time of the installing.
fn holds_packages(folder: &Path) -> bool {
    let name = folder.file_name().and_then(|n| n.to_str());
    name.is_some_and(|n| ["node_modules", "bower_components"].contains(&n))
}

/// Is this a file with `make`'s own rules, or one that such a file takes in?
fn is_makefile(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    ["Makefile", "makefile", "GNUmakefile"].iter().any(|m| {
        name.strip_prefix(m)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    }) || name.ends_with(".mk")
}

/// Is this name at the top of a folder of installed packages a tool's own, and not a package or how to find one?
fn built_among_packages(name: &str) -> bool {
    name.starts_with('.') && ![".bin", ".pnpm", ".package-lock.json"].contains(&name)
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

/// The time right after another.
fn next((secs, nanos): Time) -> Time {
    if nanos >= 999_999_999 {
        (secs + 1, 0)
    } else {
        (secs, nanos + 1)
    }
}

/// The bytes a folder takes, a file with several names once.
fn bytes_of(top: &Path) -> u64 {
    let (mut sum, mut once, mut left) = (0, Set::new(), vec![top.to_path_buf()]);
    while let Some(dir) = left.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                left.push(entry.path());
            } else if meta.nlink() < 2 || once.insert((meta.dev(), meta.ino())) {
                sum += meta.blocks() * 512;
            }
        }
    }
    sum
}

/// Copy the kept build in `from` to `to`, which is not there, as it was made: times, links and files of several names. The
/// files are new ones: a write to one side is not seen on the other. What a copy that fails leaves is removed.
fn copy_whole(from: &Path, to: &Path) -> Result<(), String> {
    let copied = fence::sys::open_dir_readable(from)
        .map_err(|e| e.to_string())
        .and_then(|top| Copier::new(top, to, contents_of(from)?))
        .and_then(|mut copier| copier.whole());
    if copied.is_err() {
        check::remove_tree(to);
    }
    copied
}

/// What is to be in the kept build `build` (`sP/build`), as it was noted beside it when it was made. None for one from
/// before Workroom noted that; an error where the note is gone or cannot be read, and then the build is not to be used.
fn contents_of(build: &Path) -> Result<Option<ahead::Contents>, String> {
    let kept = build.parent().unwrap_or(build);
    if about(kept).is_some_and(|a| a["noted"] != json!(true)) {
        return Ok(None);
    }
    std::fs::read(kept.join(CONTENTS))
        .ok()
        .and_then(|text| ahead::read_contents(&text))
        .map(Some)
        .ok_or_else(|| "the note of what is in it cannot be read".into())
}

/// Has the agent's work copy `copy` a folder of its own, with something in it, for each of the build's folders `kept`? One
/// that holds nothing and that git leaves out (`ignored`) counts as not there ([`check::nobodys`]).
fn built_itself(kept: &[OsString], copy: &Path, ignored: impl Fn(&str) -> bool) -> bool {
    let own = check::top_names(copy);
    !kept.is_empty()
        && kept.iter().all(|name| own.contains(name))
        && check::nobodys(copy, kept, ignored).is_empty()
}

/// A run whose build output is kept in a folder of its own, for [`Engine::check_in_sandbox`].
pub(super) struct Kept {
    pub(super) folder: PathBuf,
    /// The files the build in it was made from. None only while [`Kept::settle`] has them.
    files: Option<Files>,
    /// As [`settle`] takes it.
    touched: Option<Time>,
    /// Whose runs these are; none for the ready-made build itself.
    task: Option<i64>,
    /// What was kept could not be used with the files as they are, so the run builds from nothing.
    from_nothing: bool,
    /// When the run before this one ended, and when this one began.
    before: Option<Time>,
    began: Option<Time>,
    /// When the copying of the work for this run began: what has a later time was written then or after it.
    copied: Option<Time>,
    /// This is a task's first run, and it is to start from the project's ready-made build, which is here: `folder` has
    /// nothing yet ([`Engine::settle_kept`]).
    ready: Option<PathBuf>,
    /// The copy of it that is there already: `ready` is where that is.
    ahead: Option<Arc<Copying>>,
    /// Why there is no copy, where it is a first run without one.
    no_copy: Option<String>,
    /// Nothing was kept as this run was asked for. What is there later was given meanwhile.
    first: bool,
    /// The folders of the agent's work copy that count as if they were not there ([`check::nobodys`]), for this run.
    pub(super) nobodys: Vec<OsString>,
    /// What git leaves out of a commit in this run's work, as [`settle`] takes it.
    left_out: Set<String>,
}

impl Kept {
    fn at(folder: PathBuf, touched: Option<Time>) -> Kept {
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
    pub(super) fn waits(&self, copy: &Path, ignored: impl Fn(&str) -> bool) -> bool {
        if !self.same_place() || self.touched.is_none() {
            return false;
        }
        let from = self.ready.as_ref().unwrap_or(&self.folder);
        built_itself(&check::top_names(from), copy, ignored)
    }

    /// The work is about to be copied for this run.
    pub(super) fn copies(&mut self) {
        self.copied = Some(clock());
    }

    /// Does the run find its work at the place the build was made at?
    pub(super) fn same_place(&self) -> bool {
        self.files.as_ref().is_some_and(|f| !f.apart)
    }

    /// Do the ignore rules of the work leave out each folder of the build in `from`? Only such a folder is ever kept.
    /// But a ready-made build is by the rules of its commit, and the task may have others.
    fn all_ignored(&self, from: &Path, ignored: impl Fn(&str) -> bool) -> bool {
        !self.files.as_ref().is_some_and(|f| f.ready)
            || check::top_names(from)
                .iter()
                .all(|name| name.to_str().is_some_and(|n| ignored(&format!("{n}/"))))
    }

    /// Is this the build of a commit's files, and of no agent's work copy?
    pub(super) fn of_a_commit(&self) -> bool {
        self.touched.is_none()
    }

    /// Give the files of `work`, copied from `source`, their times, before the build in `from` is put beside them, and say
    /// how far it can be used with them. `ignored`: what git leaves out of a commit there, or why nobody can say. Where
    /// only what Cargo built can be used, the caller removes the rest.
    fn settle(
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
    fn start_anew(&mut self) {
        self.from_nothing = true;
        self.empty();
        if let Some(files) = &mut self.files {
            files.ready = false;
        }
        self.write_begun();
    }

    /// Until the run has ended nobody can say when it did: a list of a run that was cut off says so.
    fn write_begun(&self) {
        if let Some(files) = &self.files {
            self.write(files);
        }
    }

    /// The build of a commit's files has ended, and nothing runs in `work` any more. A file that is not as it was given, or
    /// was written meanwhile and put back, is listed as written by the build: a task has the commit's. A build may give
    /// files older times of its own.
    pub(super) fn look_again(&mut self, work: &Path) {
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
    pub(super) fn look_for_changes(&mut self, work: &Path) {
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
    pub(super) fn ended(&mut self) {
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

    fn empty(&self) {
        for name in check::top_names(&self.folder) {
            check::remove_tree(&self.folder.join(name));
        }
    }
}

/// The command of a project that makes its ready-made build, when it has one and its agents run anything that would use
/// it: they have no `run_check` in a project with neither a check nor a quick one.
fn command_of(project: &Value) -> Option<&str> {
    let word = |key: &str| project[key].as_str().unwrap_or("").trim();
    let c = word("ready_build");
    let used = !word("check_command").is_empty() || !word("quick_check").is_empty();
    (!c.is_empty() && used).then_some(c)
}

/// What the person set that decides what the command makes: another of these, and it is made anew.
fn made_by(project: &Value) -> String {
    let word = |key: &str| project[key].as_str().unwrap_or("").trim().to_string();
    [
        word("ready_build"),
        word("check_prepare"),
        word("check_needs"),
    ]
    .join("\n")
}

/// The pause after one that failed in a damaged one's place, by what was said before it: the first, or twice the last
/// that the same command (`made_by`) had.
fn pause_after(before: &Value, made_by: &str) -> i64 {
    let last = before[AGAIN_IN]
        .as_i64()
        .filter(|_| before["made_by"].as_str() == Some(made_by));
    let first = || crate::test_hooks::number(test_hook!("WORKROOM_TEST_READY_AGAIN_SECS"));
    last.map_or_else(
        || first().unwrap_or(AGAIN_AFTER),
        |s| s.saturating_mul(2).min(AGAIN_AT_MOST),
    )
}

/// The command at the lowest priority the machine has. On its own first line, so that the numbers of the lines a shell
/// names stay the command's.
fn at_low_priority(command: &str) -> String {
    format!(
        "renice -n 19 -p $$ >/dev/null 2>&1 || :; ionice -c 3 -p $$ >/dev/null 2>&1 || :; {command}"
    )
}

/// What stands here for [`verdict::MAY_FAIL`]: every part of this command has always counted.
const MAY_FAIL: &str = ". If this part may fail, say so in the command with `|| true` after it";

/// Marks that a ready-made build is being made, and takes the mark away however that ends.
struct Making(Arc<Engine>);

impl Drop for Making {
    fn drop(&mut self) {
        self.0.making_ready.store(false, Ordering::SeqCst);
    }
}

impl Engine {
    /// The command a request sets, checked before anything is changed; none when it says nothing of it.
    pub(super) fn ready_build_sent(body: &Value) -> R<Option<String>> {
        match &body["ready"] {
            Value::Null => Ok(None),
            Value::String(t) if t.trim().len() <= MAX_COMMAND && !t.contains('\0') => {
                Ok(Some(t.trim().to_string()))
            }
            _ => Err(no(
                400,
                format!("a build made ready is one shell command of at most {MAX_COMMAND} bytes"),
            )),
        }
    }

    /// Set or clear a project's build command, when that changes it. The next look (`ready_tick`) does the rest.
    pub(super) fn set_ready_build(&self, project: &Value, command: &str) -> R<()> {
        if project["ready_build"].as_str().unwrap_or("") == command {
            return Ok(());
        }
        let id = project["id"].as_i64().unwrap_or(0);
        self.save_project_setting(
            id,
            &project_folder::set("ready_build = ?1, ready_said = ''", 2),
            params![command, id],
            "project.ready_build",
            json!({"project": id, "command": command}),
        )
        .map(|_| ())
    }

    fn builds(&self) -> PathBuf {
        self.home.join("check-builds")
    }

    /// The folder of a project's ready-made build.
    fn ready_dir(&self, project_id: i64) -> PathBuf {
        self.builds().join(format!("s{project_id}"))
    }

    /// The build a task's runs keep. Its first run is to start from a copy of the project's ready-made build, where there
    /// is one and the disk has room for it. `no_copy`: why it has none, as [`Engine::copy_for_run`] said.
    pub(super) fn kept_for_runs(
        &self,
        task_id: i64,
        project: &Value,
        no_copy: Option<&str>,
    ) -> Kept {
        let keep = self.builds().join(format!("a{task_id}"));
        let mut ready = None;
        // An empty one is left of a first run that was cut off before it had its copy.
        let _ = std::fs::remove_dir(&keep);
        let first = std::fs::symlink_metadata(&keep).is_err();
        let (mut ahead, mut why) = (None, None);
        if first {
            match self.ahead_for_run(task_id) {
                Ok(copy) => {
                    ready = Some(copy.folder.clone());
                    ahead = Some(copy);
                }
                Err(e) => {
                    ready = self.ready_for(task_id, project);
                    why = Some(no_copy.unwrap_or(e).to_string());
                }
            }
        }
        // The first second of the first turn still counts as before it: the work was often laid out in that second, and no
        // agent changes a file, builds, and puts it back in one.
        let began: i64 = self
            .db(|c| {
                c.query_row(
                    "SELECT COALESCE(MIN(t.started_ts), 0) FROM turns t JOIN sessions s ON s.id = t.session_id \
                     WHERE s.task_id = ?1",
                    [task_id],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())
            })
            .unwrap_or(0);
        let mut kept = Kept::at(keep, Some((began + 1, 0)));
        kept.task = Some(task_id);
        kept.first = first;
        if first {
            // A list that is there without a build is left from a removal that was cut off, or belongs to one that is being
            // given right now: `settle_kept` looks, once nothing is given any more.
            kept.files = Some(match ready {
                Some(_) => Files::default(),
                None => Files::unknown(None),
            });
            kept.ready = ready;
            kept.ahead = ahead;
            kept.no_copy = why;
        }
        kept
    }

    /// The ready-made build that a task's first run starts from.
    fn ready_for(&self, task_id: i64, project: &Value) -> Option<PathBuf> {
        command_of(project)?;
        let ready = self.ready_dir(project["id"].as_i64()?);
        let bytes = about(&ready)?["bytes"].as_u64().unwrap_or(0);
        if crate::disk::disk_short(&self.home, bytes) {
            self.tell(
                task_id,
                0,
                &format!(
                    "The disk has too little room for a copy of the project's ready-made build ({}), so this test run \
                     does not start from it and builds what it needs itself.",
                    crate::copy_size::bytes_words(bytes)
                ),
            );
            return None;
        }
        Some(ready.join(BUILD))
    }

    /// Before a run: give the files of `work`, copied from `copy`, their times, and for
    /// a task's first run copy the ready-made build, once it is sure that it can be used. That may take a while: the call
    /// that asked for the run stays open until the work is copied, so this comes after that. What cannot be used is not
    /// there, and the run builds from nothing.
    pub(super) fn settle_kept(&self, kept: &mut Kept, work: &Path, copy: &Path, repo: &Path) {
        let mut first = kept.ready.take();
        // The task's own copy, which is there since before this run had its place ([`Engine::copy_for_run`]).
        let own = kept.ahead.take();
        // From here on the task is given none: its folder is there. One that is being given right now is waited for. With a
        // copy of its own a task has no part in that.
        drop((kept.first && own.is_none()).then(|| lock(&self.ready)));
        if kept.first {
            // The task may have been given one since this run was asked for ([`Engine::give_ready`]). A run that was not to
            // start from one has its work at another place, so it cannot use it.
            let given = Some(!check::top_names(&kept.folder).is_empty() && kept.same_place())
                .filter(|there| *there)
                .and_then(|_| Kept::at(kept.folder.clone(), kept.touched).files)
                .filter(|files| !files.apart);
            if given.is_some() {
                first = None;
                kept.files = given;
            } else {
                kept.empty();
                let _ = std::fs::remove_file(list_of(&kept.folder));
            }
        }
        if let Some(build) = &first {
            kept.files = Some(files_for_a_copy(build).unwrap_or_default());
        }
        let from = first.clone().unwrap_or_else(|| kept.folder.clone());
        let ignored = if kept.of_a_commit() {
            // A commit's files are all its own.
            Ok(Vec::new())
        } else if kept.all_ignored(&from, |name| worktree::ignores_in(repo, work, name)) {
            worktree::ignored_in(repo, work)
        } else {
            Err("the task keeps what was built among its own files".into())
        };
        let was_ready = kept.files.as_ref().is_some_and(|f| f.ready);
        let fit = kept.settle((work, copy), &from, ignored);
        let keep_only_cargos =
            |kept: &Kept, stays| cargos::keep_only(&kept.folder, fence::bwrap::SANDBOX_WORK, stays);
        let said = match (first, fit) {
            (None, Fit::Whole) => return,
            // It goes on from what is there, as Cargo does in any folder: nothing that the person has to know.
            (None, Fit::OnlyCargos(_, stays)) => {
                if keep_only_cargos(kept, stays).is_err() {
                    kept.start_anew();
                }
                return;
            }
            (Some(build), fit @ (Fit::Whole | Fit::OnlyCargos(..))) => {
                let mut only = String::new();
                // This run has a place on the machine: nothing is copied any more, which could take minutes.
                let mut copied = match &own {
                    Some(_) => Self::move_build(&build, &kept.folder),
                    None => Err(clip(kept.no_copy.as_deref().unwrap_or("none was made"), 300)),
                };
                if let Fit::OnlyCargos(why, stays) = &fit {
                    only = format!(" Only what Cargo built in it is used: {}.", clip(why, 300));
                    copied = copied.and_then(|()| keep_only_cargos(kept, *stays));
                }
                match copied {
                    Ok(()) => {
                        kept.write_begun();
                        let how = own.as_ref().map_or(String::new(), |copy| {
                            let waited = copy.waited_secs();
                            match copy.early {
                                true if waited < 0.5 => "copied while the agent worked".to_string(),
                                true => format!(
                                    "copied while the agent worked; this run waited {waited:.0} s for the rest"
                                ),
                                false => format!("copied in {waited:.0} s"),
                            }
                        });
                        format!(
                            "This task's test runs start from a copy of the project's ready-made build ({}, {how}).{only}",
                            crate::copy_size::bytes_words(bytes_of(&kept.folder)),
                        )
                    }
                    Err(why) => {
                        kept.start_anew();
                        format!(
                            "The project's ready-made build could not be copied ({why}), so this test run does not \
                             start from it and builds what it needs itself."
                        )
                    }
                }
            }
            // Not always the task's first run: one after which nothing was kept is followed by another that asks. Nor does
            // it always build everything: the agent may have built some of it in its own copy.
            (Some(_), Fit::Not(why)) => format!(
                "The project's ready-made build does not fit this task, so this test run does not start from it and \
                 builds what it needs itself: {}.",
                clip(&why, 300)
            ),
            (None, Fit::Not(why)) if was_ready => format!(
                "The build kept for this task's test runs does not fit its files as they are now, so this test run does \
                 not start from it and builds what it needs again: {}.",
                clip(&why, 300)
            ),
            (None, Fit::Not(_)) => return,
        };
        if let Some(task_id) = kept.task {
            // What is left of the copy: all of it where it could not be used.
            if let Some(copy) = &own {
                self.drop_this(task_id, copy);
            }
            self.tell(task_id, 0, &said);
        }
    }

    /// A task's agent begins to work: where the task has made no test run yet and is likely to make one, its copy of the
    /// ready-made build is made meanwhile, at the lowest priority. `floor`: how many bytes of the disk Workroom wants to keep free.
    /// The caller sees to it that the turn's end comes after this ([`Engine::drop_unused_ahead`]).
    pub(super) fn copy_ahead(&self, ctx: &TurnCtx, floor: u64) {
        let (task_id, turn_id, head) = (ctx.task_id, ctx.turn_id, ctx.head.clone());
        let project = self.checked_project(task_id);
        let keeps = !ctx.access.keeps_nothing();
        let Some(project) = project.filter(|p| keeps && command_of(p).is_some()) else {
            return;
        };
        let Some(engine) = self.me.get().and_then(Weak::upgrade) else {
            return;
        };
        let Some(copy) = self.new_copy(task_id, true) else {
            return;
        };
        let (then, own) = (Arc::clone(&engine), Arc::clone(&copy));
        copy.go(
            move |copy| engine.begin_ahead(copy, (task_id, turn_id), &project, &head, floor),
            move |whole| {
                if !whole {
                    then.no_copy_of_it(task_id, &own);
                }
            },
        );
    }

    /// The copy `copy` of a task did not become whole: what is there of it goes, and where the ready-made build is to
    /// blame, that does too. Never another copy, which a run may have begun meanwhile.
    fn no_copy_of_it(&self, task_id: i64, copy: &Arc<Copying>) {
        self.forget_damaged(task_id, copy);
        self.drop_this(task_id, copy);
    }

    /// A copy for the task, not begun yet; none when it has one, or keeps a build of its own runs. None ahead (`early`)
    /// either while a run of the task goes or waits, which can outlast its turn: what the task keeps is in that run's
    /// sandbox then, and its folder here is empty. Asked before the folder is looked at: a run has put it back once it is over.
    fn new_copy(&self, task_id: i64, early: bool) -> Option<Arc<Copying>> {
        let mut ahead = lock(&self.ahead);
        if (early && self.check_line.busy(task_id))
            || ahead.contains_key(&task_id)
            || self.keeps_a_build(task_id)
        {
            return None;
        }
        // Never a name that was used: what is left of one before may still be on its way out.
        static NUMBERS: AtomicI64 = AtomicI64::new(1);
        let n = NUMBERS.fetch_add(1, Ordering::SeqCst);
        let folder = self.builds().join(format!("a{task_id}{AHEAD}{n}"));
        let list = list_of(&folder);
        let copy = Arc::new(Copying::new(folder, list, early));
        ahead.insert(task_id, Arc::clone(&copy));
        Some(copy)
    }

    /// Whether a task gets a copy ahead, and what of. Asked on the copy's own thread. An error says why not: nobody is told,
    /// since its first run looks again, and says what is to be said.
    fn begin_ahead(
        &self,
        copy: &Copying,
        (task_id, turn_id): (i64, i64),
        project: &Value,
        head: &str,
        floor: u64,
    ) -> Result<Start, String> {
        // Asked here, on a thread that acts for nobody, as the run asks it.
        if self.with_no_sandbox(task_id, "workroom").is_some() {
            return Err(OPEN.into());
        }
        let project_id = project["id"].as_i64().unwrap_or(0);
        if !self.likely_to_run(project_id, task_id, turn_id)? {
            return Err("this task is not likely to run a test".into());
        }
        let least = free_beside_ahead(floor);
        let repo = Path::new(project.folder());
        self.open_ready(copy, project_id, least, |build, commit, _| {
            // Its run would refuse it, unless the task gets another version of the project before.
            goes_on_to(repo, commit, head, cargos::any_in(build))
        })
    }

    /// The project's ready-made build, opened to be copied to `copy`, where `fits` says that this may be of use, by the
    /// build, its commit and the list of its files, and where `least` bytes of the disk stay free beside it and beside what
    /// the other copies under way still write. Once a run waits for it, it goes on down to [`crate::disk::LOW_SPACE`].
    fn open_ready(
        &self,
        copy: &Copying,
        project_id: i64,
        least: u64,
        fits: impl FnOnce(&Path, &str, &Files) -> bool,
    ) -> Result<Start, String> {
        // Only until the build is open: it may be replaced while it is copied.
        let _held = lock(&self.ready);
        let ready = self.ready_dir(project_id);
        let about = about(&ready).ok_or("there is no ready-made build")?;
        let build = ready.join(BUILD);
        let list = files_for_a_copy(&build).ok_or("its list of files cannot be read")?;
        if !fits(&build, about["commit"].as_str().unwrap_or(""), &list) {
            return Err("it does not fit the task".into());
        }
        let bytes = about["bytes"].as_u64().unwrap_or(0);
        // Under `ready`, so of two that ask at once the second counts the first.
        let under_way = lock(&self.ahead)
            .values()
            .fold(0u64, |sum, c| sum.saturating_add(c.still_to_write()));
        let free = crate::disk::free_now(&self.home).unwrap_or(0);
        if free < least.saturating_add(bytes).saturating_add(under_way) {
            return Err(NO_ROOM.into());
        }
        copy.takes(bytes);
        let from = fence::sys::open_dir_readable(&build).map_err(|e| e.to_string())?;
        copy.reads_from(&from).map_err(|e| e.to_string())?;
        let contents = contents_of(&build).inspect_err(|_| copy.say_damaged())?;
        let home = self.home.clone();
        Ok(Start {
            copier: Copier::new(from, &copy.folder, contents)?,
            list: list.text(),
            bytes,
            room: Box::new(move |a_run_waits| {
                let least = if a_run_waits {
                    crate::disk::LOW_SPACE
                } else {
                    least
                };
                crate::disk::free_now(&home).is_some_and(|free| free >= least)
            }),
        })
    }

    /// May a run of the task that builds something begin with a copy of the ready-made build ([`Engine::copy_for_run`])?
    pub(super) fn may_want_copy(&self, task_id: i64, project: &Value) -> bool {
        command_of(project).is_some() && !self.keeps_a_build(task_id)
    }

    /// A task's run that may build something is about to ask for its place on the machine. Where it is the first, its copy
    /// of the ready-made build is made before that, or the rest of it, at ordinary priority: a copy holds no place that
    /// another command could have. `says` is called when that takes longer than a moment. It ends too when the agent's turn
    /// does, as `gone` says then. Whether the copy fits is said for sure only once the run has its files
    /// ([`Engine::settle_kept`]); what surely does not is not copied. The copy that is there for the run, for the caller to
    /// drop once the run is over ([`Engine::drop_this`]), or why there is none ([`Engine::kept_for_runs`] takes it).
    pub(super) fn copy_for_run(
        &self,
        task_id: i64,
        project: &Value,
        (repo, work): (&Path, &Path),
        gone: &dyn Fn() -> bool,
        says: &(dyn Fn() + Sync),
    ) -> Result<Option<Arc<Copying>>, String> {
        // Left of a run that was cut off, or that used the agent's own build.
        let _ = std::fs::remove_dir(self.builds().join(format!("a{task_id}")));
        if command_of(project).is_none() || !self.no_run_yet(task_id) {
            return Ok(None);
        }
        if self.with_no_sandbox(task_id, "workroom").is_some() {
            return Err(OPEN.into());
        }
        let build = self.ready_dir(project["id"].as_i64().unwrap_or(0));
        let kept = check::top_names(&build.join(BUILD));
        if built_itself(&kept, work, |n| worktree::ignores_in(repo, work, n)) {
            return Ok(lock(&self.ahead).get(&task_id).cloned());
        }
        // Counted from here: also whether there is to be a copy may take long to say, while others are made.
        let (over, waits) = std::sync::mpsc::channel::<()>();
        std::thread::scope(|threads| {
            let tells = move || {
                if waits.recv_timeout(SAID_AFTER) == Err(RecvTimeoutError::Timeout) {
                    says();
                }
            };
            let told = std::thread::Builder::new().spawn_scoped(threads, tells);
            if told.is_err() {
                says();
            }
            let went = self.wait_for_copy(task_id, project, work, gone);
            drop(over);
            went.map(Some)
        })
    }

    /// The copy a run is to have, whole: the one that was begun ahead, or else a new one.
    fn wait_for_copy(
        &self,
        task_id: i64,
        project: &Value,
        work: &Path,
        gone: &dyn Fn() -> bool,
    ) -> Result<Arc<Copying>, String> {
        let clock = Instant::now();
        let before = lock(&self.ahead).get(&task_id).cloned();
        let before = before.filter(|copy| {
            copy.want();
            let there = copy.is_there();
            if !there {
                // None was made ahead, for a reason that may not hold for a run.
                self.no_copy_of_it(task_id, copy);
            }
            there
        });
        let copy = match before {
            Some(copy) => copy,
            None => {
                let copy = self.new_copy(task_id, false).ok_or("the task has one")?;
                copy.want();
                // One that was stopped, or whose turn is over, needs none. Asked once the new copy can be found: what ends
                // a run says so first and drops the task's copy after it.
                if gone() {
                    self.drop_this(task_id, &copy);
                    return Err("it was not needed any more".into());
                }
                copy.begin(|copy| {
                    self.open_ready(
                        copy,
                        project["id"].as_i64().unwrap_or(0),
                        crate::disk::LOW_SPACE,
                        |build, _, list| may_fit(list, work, cargos::any_in(build)),
                    )
                });
                copy
            }
        };
        copy.hurry();
        let went = copy.wait();
        copy.waited(clock.elapsed());
        if went.is_err() {
            self.no_copy_of_it(task_id, &copy);
        }
        went.map(|()| copy)
    }

    /// Is a run of this task waiting for its copy of the ready-made build right now, or for the word whether it gets one?
    pub(super) fn waits_for_copy(&self, task_id: i64) -> bool {
        lock(&self.ahead)
            .get(&task_id)
            .is_some_and(|copy| copy.is_waited_for())
    }

    /// What was to be copied is not what was made: the project's ready-made build is not used any more, and the next look
    /// makes one from nothing, but only one ([`Engine::give_up_ready`]). The task whose copy found it is told.
    fn forget_damaged(&self, task_id: i64, copy: &Copying) {
        let Err(why) = copy.wait() else {
            return;
        };
        let project = self
            .row("tasks", task_id)
            .and_then(|t| self.row("projects", t["project_id"].as_i64().unwrap_or(0)));
        let (true, Ok(project)) = (copy.is_damaged(), project) else {
            return;
        };
        let project_id = project["id"].as_i64().unwrap_or(0);
        let Some(again) = self.give_up_ready(project_id, &why, |build| copy.is_of(build)) else {
            return;
        };
        let why = clip(&why, 300);
        let words = if again {
            format!(
                "The project's ready-made build is damaged ({why}), so nothing of it is used. It was made in place of \
                 another damaged one, so Workroom makes no third from the same version of the project: the next is made \
                 when the project's base branch moves, or its build command changes. Until then a task's first test run \
                 builds everything itself. The disk may have a fault, or something may change files in Workroom's folder."
            )
        } else {
            format!(
                "The project's ready-made build is damaged ({why}), so nothing of it is used. Workroom makes a new one \
                 from nothing. Until that is there, a task's first test run builds everything itself."
            )
        };
        self.tell(task_id, 0, &words);
    }

    /// The kept build is damaged, when it is the one that `is_it` says: it is of no use from now on, and nothing goes on
    /// from it. One is made in its place, but none after that from the same commit by the same command: something other
    /// than chance is wrong then, and it would be made without end. `Some(true)` for such a second one; none when the build
    /// was given up already, or replaced.
    fn give_up_ready(
        &self,
        project_id: i64,
        why: &str,
        is_it: impl FnOnce(&Path) -> bool,
    ) -> Option<bool> {
        let ready = self.ready_dir(project_id);
        let about = {
            let _held = lock(&self.ready);
            let about = about(&ready).filter(|_| is_it(&ready.join(BUILD)))?;
            let _ = std::fs::remove_file(ready.join(ABOUT));
            about
        };
        let again = about[IN_PLACE] == json!(true);
        let why = clip(why, 300);
        let (why, said) = if again {
            let why = format!(
                "the one that was kept is damaged ({why}), and so was the one before it from the same version of the \
                 project, so no third is made from that"
            );
            // The next look takes what has its commit and its command for tried.
            let said = json!({"state": "failed", "why": why, "ts": now(), "commit": about["commit"],
                "made_by": about["made_by"]});
            (why, said)
        } else {
            // With no commit in it the next look makes one, and after one that failed that is from nothing.
            let why = format!("the one that was kept is damaged: {why}");
            let said =
                json!({"state": "failed", "why": why, "ts": now(), DAMAGED: about["commit"]});
            (why, said)
        };
        let _ = self.db(|c| {
            db::exec(
                c,
                &project_folder::set("ready_said = ?1", 2),
                params![said.to_string(), project_id],
            )
        });
        self.happened(
            "workroom",
            "project.ready_made",
            &format!("project/{project_id}"),
            json!({"project": project_id, "state": "damaged", "why": why}),
        );
        self.emit(0, 0, "state", json!({"project": project_id}));
        Some(again)
    }

    /// Is a run of tests to be expected of this task? Not once two of its turns that could change the work ended without
    /// one; and not where the last tasks of its project say that hardly any makes one. A project with too few of those to
    /// say anything gets the copy: somebody has given it a command for it, and a check.
    fn likely_to_run(&self, project_id: i64, task_id: i64, turn_id: i64) -> Result<bool, String> {
        let number = |sql: &str, with: &[&dyn rusqlite::ToSql]| {
            self.db(|c| {
                c.query_row(sql, with, |r| r.get::<_, i64>(0))
                    .map_err(|e| e.to_string())
            })
            .map_err(|e| e.text)
        };
        let without = number(
            "SELECT COUNT(*) FROM turns t JOIN sessions s ON s.id = t.session_id \
             WHERE s.task_id = ?1 AND t.id != ?2 AND t.state = 'done' AND t.read_only = 0",
            &[&task_id, &turn_id],
        )?;
        if without >= TURNS_WITHOUT {
            return Ok(false);
        }
        // Newest first, those with a turn that ended well and could change the work. Only the note that a run goes counts: it
        // alone says whether the command only reads, and one that waits may never go.
        let last = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT EXISTS (SELECT 1 FROM events e WHERE e.kind = 'note' AND e.task_id = k.id \
                       AND (e.data LIKE '%\"check_try\":\"running\"%' OR e.data LIKE '%\"check_quick\":\"running\"%') \
                       AND e.data NOT LIKE '%\"reads\":true%') AS ran \
                     FROM seen_tasks k WHERE k.project_id = ?1 AND k.id != ?2 AND EXISTS (SELECT 1 FROM turns t \
                       JOIN sessions s ON s.id = t.session_id \
                       WHERE s.task_id = k.id AND t.state = 'done' AND t.read_only = 0) \
                     ORDER BY k.id DESC LIMIT ?3",
                    params![project_id, task_id, TASKS_ASKED],
                )
            })
            .map_err(|e| e.text)?;
        let ran = last.iter().filter(|t| t["ran"] == json!(1)).count();
        Ok(last.len() < TOO_FEW || ran * ONE_IN >= last.len())
    }

    /// The whole copy that is there for a task's first run, or why there is none.
    fn ahead_for_run(&self, task_id: i64) -> Result<Arc<Copying>, &'static str> {
        const NOT_BEGUN: &str =
            "when this run was asked for the task had folders of its own in its place";
        let copy = lock(&self.ahead).get(&task_id).cloned();
        let copy = copy.ok_or(NOT_BEGUN)?;
        let whole = copy.is_whole();
        if whole && list_of(&copy.folder).exists() {
            return Ok(copy);
        }
        self.drop_this(task_id, &copy);
        // `disk_room.rs` clears a task's folders without a word to this.
        Err(if whole {
            "it was cleared away for want of room on the disk"
        } else {
            NOT_BEGUN
        })
    }

    /// The turn has ended: a copy that no run came for goes. One that a run waits for right now is that run's.
    pub(super) fn drop_unused_ahead(&self, task_id: i64) {
        let Some(copy) = lock(&self.ahead).get(&task_id).cloned() else {
            return;
        };
        if !(copy.is_taken() && self.check_line.busy(task_id)) {
            self.drop_this(task_id, &copy);
        }
    }

    /// Whatever is there of a task's copy made ahead goes, also in the middle of the copying.
    pub(super) fn drop_ahead(&self, task_id: i64) {
        let copy = lock(&self.ahead).remove(&task_id);
        if let Some(copy) = copy {
            self.clear_ahead(task_id, copy);
        }
    }

    /// The copy `copy` of the task goes, and never another that has taken its place.
    pub(super) fn drop_this(&self, task_id: i64, copy: &Arc<Copying>) {
        {
            let mut ahead = lock(&self.ahead);
            if !ahead.get(&task_id).is_some_and(|c| Arc::ptr_eq(c, copy)) {
                return;
            }
            ahead.remove(&task_id);
        }
        self.clear_ahead(task_id, Arc::clone(copy));
    }

    /// Stop a copy that is no task's any more. Its files go after, so that nobody waits for them, nor for the piece that is
    /// being copied.
    fn clear_ahead(&self, task_id: i64, copy: Arc<Copying>) {
        copy.stop();
        let me = self.me.get().and_then(Weak::upgrade);
        let gone = move |engine: &Engine| {
            copy.is_over();
            engine.remove_kept(&copy.folder, &format!("t{task_id}-ahead"));
            let _ = std::fs::remove_file(list_of(&copy.folder));
        };
        if let Some(engine) = me {
            std::thread::spawn(move || gone(&engine));
        }
    }

    /// Does a copy that is being made still read the build in `kept` (`sP`, or `sP.old`)?
    fn is_read(&self, kept: &Path) -> bool {
        let build = kept.join(BUILD);
        lock(&self.ahead).values().any(|copy| copy.reads(&build))
    }

    /// Copy a kept build and its list to `to`, where nothing is until all of it is there. The new folder's files are
    /// compared by their content the first time: the times of two folders' files say nothing about each other.
    fn copy_build(from: &Path, to: &Path) -> Result<(), String> {
        let files = files_for_a_copy(from).ok_or("its list of files cannot be read")?;
        let part = part_of(to);
        check::remove_tree(&part);
        copy_whole(from, &part)?;
        Self::put_build(&part, &files, to)
    }

    /// The same, but the build is taken from where it is.
    fn move_build(from: &Path, to: &Path) -> Result<(), String> {
        let files = files_for_a_copy(from).ok_or("its list of files cannot be read")?;
        Self::put_build(from, &files, to)
    }

    fn put_build(part: &Path, files: &Files, to: &Path) -> Result<(), String> {
        crate::fsutil::write_atomic(
            &list_of(to),
            files.text().as_bytes(),
            crate::fsutil::WriteOpts::PRIVATE,
        )
        .and_then(|_| std::fs::rename(part, to))
        .map_err(|e| {
            check::remove_tree(part);
            let _ = std::fs::remove_file(list_of(to));
            e.to_string()
        })
    }

    /// Remove the build a task's runs kept, with its task's other copies.
    pub(super) fn drop_run_builds(&self, task_id: i64) {
        let keep = self.builds().join(format!("a{task_id}"));
        self.remove_kept(&keep, &format!("t{task_id}-check-build"));
        let _ = std::fs::remove_file(list_of(&keep));
        check::remove_tree(&part_of(&keep));
        self.drop_ahead(task_id);
    }

    /// Look whether a project's base branch has moved since its ready-made build, and make the next one on a thread of
    /// its own. One at a time, for all projects.
    pub(super) fn ready_tick(self: &Arc<Self>) {
        if self.making_ready.swap(true, Ordering::SeqCst) {
            return;
        }
        let mark = Making(Arc::clone(self));
        let (unwanted, due) = (self.ready_unwanted(), self.ready_due());
        if unwanted.is_empty() && due.is_empty() {
            return;
        }
        // On a thread of its own, the removing too: it waits for a copy that is being made. One that cannot be started
        // takes the mark with it: the next look tries again.
        let _ = std::thread::Builder::new()
            .name("ready-build".into())
            .spawn(move || {
                for name in unwanted {
                    mark.0.drop_ready(&name);
                }
                for project_id in due {
                    mark.0.make_ready(project_id);
                }
            });
    }

    /// The projects whose ready-made build is to be made now.
    fn ready_due(&self) -> Vec<i64> {
        self.db(|c| {
            project_folder::rows(
                c,
                "WHERE ready_build != '' AND archived_ts = 0 AND paused_ts = 0 ORDER BY id",
                [],
            )
        })
        .unwrap_or_default()
        .iter()
        .filter(|p| self.ready_wanted(p).is_some())
        .filter_map(|p| p["id"].as_i64())
        .collect()
    }

    /// The commit a project's ready-made build is to be made from, when it is not made or tried already.
    fn ready_wanted(&self, project: &Value) -> Option<String> {
        command_of(project)?;
        let id = project["id"].as_i64()?;
        let tip = worktree::head_of(Path::new(project.folder()), project.base_branch()).ok()?;
        let said: Value =
            serde_json::from_str(project["ready_said"].as_str().unwrap_or("")).unwrap_or_default();
        let tried = said["commit"].as_str() == Some(&tip)
            && said["made_by"].as_str() == Some(&made_by(project));
        let gone = said["state"] == "made" && about(&self.ready_dir(id)).is_none();
        // One in place of a damaged one that merely failed does not count as tried for good.
        let again = said[DAMAGED].as_str() == Some(&tip)
            && now() - said["ts"].as_i64().unwrap_or(0)
                >= said[AGAIN_IN].as_i64().unwrap_or(AGAIN_AFTER);
        (!tried || gone || again).then_some(tip)
    }

    /// The tasks at work that have made no test run yet, and could start from the build of the commit `old` but not from
    /// the one of `new` that is to take its place: most often because that saw a file which the task does not have. One
    /// that works with no sandbox could start from neither.
    fn left_behind(&self, project_id: i64, repo: &Path, old: &str, new: &str) -> Vec<i64> {
        self.db(|c| {
            db::rows(
                c,
                "SELECT k.id, k.base_sha FROM seen_tasks k WHERE k.project_id = ?1 AND k.state NOT IN ('merged', 'done', 'discarded') \
                 AND (EXISTS (SELECT 1 FROM turn_line l WHERE l.task_id = k.id) OR EXISTS (SELECT 1 FROM turns t \
                 JOIN sessions s ON s.id = t.session_id WHERE s.task_id = k.id AND (t.state = 'running' OR t.ended_ts > ?2))) \
                 ORDER BY k.id",
                params![project_id, now() - STILL_AT_WORK],
            )
        })
        .unwrap_or_default()
        .iter()
        .filter_map(|t| Some((t["id"].as_i64()?, t["base_sha"].as_str()?)))
        // One with a copy made ahead has the build it could start from.
        .filter(|(id, _)| self.no_run_yet(*id) && !lock(&self.ahead).contains_key(id))
        .filter(|(_, base)| !goes_on_to(repo, new, base, false) && goes_on_to(repo, old, base, false))
        .filter(|(id, _)| self.with_no_sandbox(*id, "workroom").is_none())
        .map(|(id, _)| id)
        .collect()
    }

    /// A task's first run makes the folder, whatever becomes of it: nothing is put there for the task any more, as a run may
    /// be using it.
    fn no_run_yet(&self, task_id: i64) -> bool {
        std::fs::symlink_metadata(self.builds().join(format!("a{task_id}"))).is_err()
    }

    /// Is there a build that the task's runs go on from? Not after a run that kept nothing, which leaves its folder empty:
    /// the next run that builds asks for the ready-made build again.
    pub(super) fn keeps_a_build(&self, task_id: i64) -> bool {
        !check::top_names(&self.builds().join(format!("a{task_id}"))).is_empty()
    }

    /// The folders of the project's ready-made build, by name; none where it has none.
    pub(super) fn built_folders(&self, project: &Value) -> Vec<String> {
        let ready = self.ready_dir(project["id"].as_i64().unwrap_or(0));
        let names = about(&ready).map(|_| check::top_names(&ready.join(BUILD)));
        let names = names.unwrap_or_default().into_iter();
        names.map(|n| n.to_string_lossy().into_owned()).collect()
    }

    /// Give a task the ready-made build in `from` before its first run, as that would have taken it: `put` copies or moves
    /// it. Called with `ready` held.
    fn give_ready(
        &self,
        task_id: i64,
        from: &Path,
        put: impl FnOnce(&Path, &Path) -> Result<(), String>,
    ) {
        let bytes = about(from.parent().unwrap_or(from))
            .and_then(|a| a["bytes"].as_u64())
            .unwrap_or(0);
        let own = lock(&self.ahead).contains_key(&task_id);
        if own
            || !self.no_run_yet(task_id)
            || put(from, &self.builds().join(format!("a{task_id}"))).is_err()
        {
            return;
        }
        // One that ended meanwhile has had its copies dropped, and nobody would drop this one.
        let ended = self
            .row("tasks", task_id)
            .map_or(true, |t| TaskState::is_closed(&t));
        if ended {
            return self.drop_run_builds(task_id);
        }
        self.tell(
            task_id,
            0,
            &format!(
                "This task got a copy of the project's ready-made build for its test runs ({}), as the next one is made \
                 from files that it does not have.",
                crate::copy_size::bytes_words(bytes)
            ),
        );
    }

    /// What is kept for the ready-made builds of projects that want none any more, and what a cut-off left of one, by
    /// name: `s3`, `s3.new` and `s3.old` in `check-builds`, `b3` (the files of the commit) in `check-copies`. None of it
    /// is in use: nothing is being made now (`making_ready`), a copy of `s3` holds `ready`, and what a copy made ahead
    /// still reads is left out.
    fn ready_unwanted(&self) -> Vec<String> {
        let Ok(projects) = self.db(|c| project_folder::rows(c, "WHERE archived_ts = 0", [])) else {
            return Vec::new();
        };
        let wanted: Vec<i64> = projects
            .iter()
            .filter(|p| command_of(p).is_some())
            .filter_map(|p| p["id"].as_i64())
            .collect();
        let of = |dir: PathBuf, letter: char| {
            check::top_names(&dir).into_iter().filter_map(move |name| {
                let name = name.into_string().ok()?;
                let (id, rest) = name
                    .strip_prefix(letter)
                    .map(|n| n.split_once('.').unwrap_or((n, "")))?;
                let id: i64 = id.parse().ok()?;
                Some((id, letter == 's' && !rest.is_empty(), name))
            })
        };
        of(self.builds(), 's')
            .chain(of(self.home.join("check-copies"), 'b'))
            .filter(|(id, left, _)| *left || !wanted.contains(id))
            .map(|(_, _, name)| name)
            .filter(|name| !self.is_read(&self.builds().join(name)))
            .collect()
    }

    fn drop_ready(&self, name: &str) {
        if name.starts_with('b') {
            return self.drop_check_copy(name.trim_end_matches(".index"));
        }
        let _held = lock(&self.ready);
        if self.is_read(&self.builds().join(name)) {
            return;
        }
        self.remove_kept(&self.builds().join(name), &format!("ready-{name}"));
    }

    /// Make a project's ready-made build, once the machine has room and nothing else waits for it.
    fn make_ready(&self, project_id: i64) {
        // A restart that waits does not wait for this: it is made after it.
        let gone = || self.starts_no_turns();
        if gone() {
            return;
        }
        // What it goes on from is copied before it has a place on the machine, which a copy never holds.
        let from = self
            .row("projects", project_id)
            .ok()
            .and_then(|p| self.copy_of_the_one_before(&p));
        let place = self.last_heavy_place("The project's ready-made build", &gone);
        let Some(place) = place else {
            return self.drop_begun(project_id);
        };
        // As it is now: the wait may have been long, and the branch moved on.
        let Ok(project) = self.row("projects", project_id) else {
            return self.drop_begun(project_id);
        };
        let Some(commit) = self.ready_wanted(&project) else {
            return self.drop_begun(project_id);
        };
        let started = Instant::now();
        let mut said = self.make_ready_now(&project, &commit, from, place);
        // Cut off by a restart: not tried, so it is made after it.
        if gone() && said["state"] != "made" {
            return;
        }
        let before: Value =
            serde_json::from_str(project["ready_said"].as_str().unwrap_or("")).unwrap_or_default();
        if said["state"] != "made" && before[DAMAGED].as_str() == Some(&commit) {
            // Still to be made in place of the damaged one ([`Engine::ready_wanted`]), and known as such once it is.
            said[DAMAGED] = json!(commit);
            said[AGAIN_IN] = json!(pause_after(&before, &made_by(&project)));
        }
        said["commit"] = json!(commit);
        said["made_by"] = json!(made_by(&project));
        said["ts"] = json!(now());
        said["ms"] = json!(started.elapsed().as_millis() as i64);
        let _ = self.db(|c| {
            db::exec(
                c,
                &project_folder::set("ready_said = ?1", 2),
                params![said.to_string(), project_id],
            )
        });
        self.happened(
            "workroom",
            "project.ready_made",
            &format!("project/{project_id}"),
            json!({"project": project_id, "commit": commit, "command": project["ready_build"], "state": said["state"],
                "why": clip(said["why"].as_str().unwrap_or(""), 600), "bytes": said["bytes"], "duration_ms": said["ms"]}),
        );
        self.emit(0, 0, "state", json!({"project": project_id}));
    }

    /// Where a project's next ready-made build is made, until it is whole.
    fn next_ready(&self, project_id: i64) -> PathBuf {
        self.builds().join(format!("s{project_id}.new"))
    }

    fn drop_begun(&self, project_id: i64) {
        check::remove_tree(&self.next_ready(project_id));
    }

    /// Can the next one be made on from the one before, `before`?
    fn goes_on(&self, project: &Value, before: &Value, commit: &str) -> bool {
        let id = project["id"].as_i64().unwrap_or(0);
        let of = |key: &str| before[key].as_u64().unwrap_or_default() as f64;
        // After one that failed the next is made from nothing: what was kept may be what it failed on.
        let said: Value =
            serde_json::from_str(project["ready_said"].as_str().unwrap_or("")).unwrap_or_default();
        said["state"] != "failed"
            && before["made_by"].as_str() == Some(&made_by(project))
            && of("bytes") <= GROWN * of("first_bytes")
            && before["commit"].as_str().is_some_and(|c| {
                let cargos = cargos::any_in(&self.ready_dir(id).join(BUILD));
                goes_on_to(Path::new(project.folder()), c, commit, cargos)
            })
    }

    /// Lay out a copy of the ready-made build where the next is to be made on from it. What it was made from is given, when
    /// the copy is there.
    fn copy_of_the_one_before(&self, project: &Value) -> Option<Value> {
        let id = project["id"].as_i64()?;
        self.drop_begun(id);
        let commit = self.ready_wanted(project)?;
        let ready = self.ready_dir(id);
        let before = about(&ready)?;
        let bytes = before["bytes"].as_u64().unwrap_or(0);
        if crate::disk::disk_short(&self.home, bytes) || !self.goes_on(project, &before, &commit) {
            return None;
        }
        let new = self.next_ready(id);
        crate::fsutil::private_dir(&new).ok()?;
        match Self::copy_build(&ready.join(BUILD), &new.join(BUILD)) {
            Ok(()) => Some(before),
            // Whatever the reason, the next is made from nothing.
            Err(_) => {
                self.drop_begun(id);
                None
            }
        }
    }

    /// The build itself: `state` is `made` or `failed`, with `why` and the end of what it printed.
    /// `from`: what was laid out to go on from ([`Engine::copy_of_the_one_before`]). `place`: its place on the machine, given
    /// back once the command has ended.
    fn make_ready_now(
        &self,
        project: &Value,
        commit: &str,
        from: Option<Value>,
        place: check_line::Place,
    ) -> Value {
        let failed = |why: String, output: &str| json!({"state": "failed", "why": why, "output": tail(&redact(output), SAID)});
        let id = project["id"].as_i64().unwrap_or(0);
        let repo = PathBuf::from(project.folder());
        let ready = self.ready_dir(id);
        let (new, mut old) = (
            self.next_ready(id),
            self.builds().join(format!("s{id}.old")),
        );
        // The branch may have moved on while this waited for its place.
        let goes_on = from.is_some_and(|b| self.goes_on(project, &b, commit));
        if !goes_on {
            check::remove_tree(&new);
        }
        let before = about(&ready);
        let of = |key: &str| {
            before
                .as_ref()
                .and_then(|b| b[key].as_u64())
                .unwrap_or_default()
        };
        // While it is made the disk holds the one before as well. A copy of that is there already.
        let more = if goes_on { 0 } else { of("bytes") };
        if crate::disk::disk_short(&self.home, more) {
            check::remove_tree(&new);
            // After a damaged one there is none.
            let stays = before.as_ref().map_or("", |_| "; the one before stays");
            return failed(format!("{NO_ROOM}{stays}"), "");
        }
        if let Err(e) = crate::fsutil::private_dir(&new) {
            return failed(e, "");
        }
        let build = new.join(BUILD);
        // The files of the commit and nothing else: never a task's worktree, nor what is not committed in the project.
        let copy = match self.check_copy(&format!("b{id}"), &repo, commit, false) {
            Ok(copy) => copy,
            Err(e) => {
                check::remove_tree(&new);
                return failed(format!("the commit could not be laid out: {e}"), "");
            }
        };
        let low = |key: &str| {
            let c = project[key].as_str().unwrap_or("").trim();
            if c.is_empty() {
                String::new()
            } else {
                at_low_priority(c)
            }
        };
        let mut kept = Kept::at(build.clone(), None);
        let end = self.check_in_sandbox(
            (
                &format!("ready-{id}"),
                check::Keeps::Folder(&mut kept),
                self.command_limit().unwrap_or(WITH_NO_END),
            ),
            &self.project_agent(project),
            &copy,
            (&repo, commit),
            (
                &low("check_prepare"),
                &low("ready_build"),
                &check_fix::check_needs(project),
                true,
            ),
            (None, &|| {}),
        );
        drop(place);
        let goes_on = goes_on && !kept.from_nothing;
        // Nothing has used this one yet, and it is noted as it is after this.
        cargos::forget_older_sessions(&build);
        let bytes = bytes_of(&build);
        let why = match end.state {
            "passed" | "unsure" if check::top_names(&build).is_empty() => {
                "it ended well and left nothing to keep: only folders at the top of the project that its ignore rules \
                 leave out are kept"
                    .to_string()
            }
            // Not sure that every part went well is no reason to build it all in each task: what a task's own run
            // finds missing, it builds.
            "passed" | "unsure" => String::new(),
            _ => end.why.replace(verdict::MAY_FAIL, MAY_FAIL),
        };
        if !why.is_empty() {
            check::remove_tree(&new);
            return failed(why, &end.output);
        }
        let first = if goes_on { of("first_bytes") } else { bytes };
        let said: Value =
            serde_json::from_str(project["ready_said"].as_str().unwrap_or("")).unwrap_or_default();
        let words = json!({"commit": commit, "made_by": made_by(project), "bytes": bytes, "first_bytes": first, "noted": true,
            IN_PLACE: said[DAMAGED].as_str() == Some(commit)});
        // The disk has it now as it was made: what is read later is held against this.
        let noted = ahead::contents(&build)
            .map_err(|e| e.to_string())
            .and_then(|text| {
                let private = crate::fsutil::WriteOpts::PRIVATE;
                crate::fsutil::write_atomic(&new.join(CONTENTS), &text, private)
                    .map_err(|e| e.to_string())
            });
        if let Err(why) = noted {
            check::remove_tree(&new);
            return failed(format!("what is in it could not be noted: {why}"), "");
        }
        // First the tasks at work that could use this one and not the next: a copy for each, and the last gets it as it is.
        let mut behind = before
            .as_ref()
            .and_then(|b| b["commit"].as_str())
            .map(|old| self.left_behind(id, &repo, old, commit))
            .unwrap_or_default();
        let last = behind.pop();
        for task_id in behind {
            let _held = lock(&self.ready);
            if !crate::disk::disk_short(&self.home, of("bytes")) {
                self.give_ready(task_id, &ready.join(BUILD), Self::copy_build);
            }
        }
        // Last of all: one without it is not whole, and is never used.
        let swapped = crate::fsutil::write_atomic(
            &new.join(ABOUT),
            words.to_string().as_bytes(),
            crate::fsutil::WriteOpts::PRIVATE,
        )
        .and_then(|_| {
            let _held = lock(&self.ready);
            // One that a slow copy still reads stays under its name; this one gets another, and both go at a later look.
            let mut n = 1;
            while self.is_read(&old) {
                n += 1;
                old = self.builds().join(format!("s{id}.old{n}"));
            }
            check::remove_tree(&old);
            if ready.exists() {
                std::fs::rename(&ready, &old)?;
            }
            std::fs::rename(&new, &ready).inspect_err(|_| {
                let _ = std::fs::rename(&old, &ready);
            })?;
            if let Some(task_id) = last.filter(|_| !crate::disk::disk_short(&self.home, 0)) {
                let put = if self.is_read(&old) {
                    Self::copy_build
                } else {
                    Self::move_build
                };
                self.give_ready(task_id, &old.join(BUILD), put);
            }
            Ok(())
        });
        // Nothing begins to read it here any more. What still does ends before the look that removes it.
        if !self.is_read(&old) {
            check::remove_tree(&old);
        }
        if let Err(e) = swapped {
            check::remove_tree(&new);
            return failed(format!("it could not be put in its place: {e}"), "");
        }
        json!({"state": "made", "bytes": bytes, "from_nothing": !goes_on})
    }
}

/// The list of the files of the build in `from`, as a copy of that build has it.
fn files_for_a_copy(from: &Path) -> Option<Files> {
    let mut files = Files::read(&std::fs::read_to_string(list_of(from)).ok()?)?;
    for f in files.files.values_mut() {
        f.was = ANOTHER;
    }
    files.ready = true;
    Some(files)
}

/// How many bytes of the disk stay free beside a copy made ahead, where Workroom wants to keep `floor` free: a quarter of
/// that. The first run would make the same copy down to [`crate::disk::LOW_SPACE`] a little later, so waiting for more room
/// saves none; it only leaves some for a copy that no run comes for.
fn free_beside_ahead(floor: u64) -> u64 {
    (floor / 4).max(crate::disk::LOW_SPACE)
}

/// May what was built with the files in `list` be of use with those in `work`? No where it is plain that [`settle`] will say
/// no, by the same rules: a file is gone, a link leads elsewhere, a makefile is another one. The times of all files and what
/// is new are looked at only there.
fn may_fit(list: &Files, work: &Path, cargos: bool) -> bool {
    list.files.iter().all(|(path, seen)| {
        if let Some(link) = path.strip_suffix("//") {
            return link_hash(&work.join(link)).is_ok_and(|sha| sha == seen.sha);
        }
        if path.ends_with('/') || cargos {
            return true;
        }
        let at = work.join(path);
        std::fs::symlink_metadata(&at).is_ok_and(|m| m.is_file())
            && (!is_makefile(path)
                || seen.sha == REWRITTEN
                || hash_of(&at).is_ok_and(|sha| sha == seen.sha))
    })
}

/// Can what was built from the commit `from` be the start of a build of the commit `to`, or of a task that began there,
/// as far as the two commits tell? The same rules as [`settle`]'s, with `cargos` those for what Cargo built.
fn goes_on_to(repo: &Path, from: &str, to: &str, cargos: bool) -> bool {
    worktree::files_between(repo, from, to).is_ok_and(|changes| {
        changes.iter().all(|c| {
            !c.link
                && (cargos || !c.gone && !is_makefile(&c.path))
                && !c.path.contains(char::REPLACEMENT_CHARACTER)
        })
    })
}

/// What a whole ready-made build says of itself; none for one that is not there, or not whole.
fn about(ready: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(ready.join(ABOUT)).ok()?;
    serde_json::from_str(&text).ok()
}

#[cfg(test)]
#[path = "ready_cargo_tests.rs"]
mod cargo_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of a test, with files whose time is what the test says.
    struct Folder(testdir::TestDir);

    impl Folder {
        fn new(name: &str) -> Folder {
            let f = Folder(testdir::TestDir::new("workroom-ready", name));
            std::fs::create_dir_all(f.work().join("src")).unwrap();
            f
        }

        fn work(&self) -> PathBuf {
            self.0.path().join("work")
        }

        fn put(&self, name: &str, text: &str, time: Time) {
            std::fs::write(self.work().join(name), text).unwrap();
            set_time(&self.work().join(name), time).unwrap();
        }

        fn link(&self, name: &str, to: &str) {
            let _ = std::fs::remove_file(self.work().join(name));
            std::os::unix::fs::symlink(to, self.work().join(name)).unwrap();
        }

        fn mode(&self, name: &str, mode: u32) {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::Permissions::from_mode(mode);
            std::fs::set_permissions(self.work().join(name), mode).unwrap();
        }

        fn time(&self, name: &str) -> Time {
            time_of(&std::fs::metadata(self.work().join(name)).unwrap())
        }

        fn settle(&self, old: &Files, touched: Option<Time>, ignored: &[&str]) -> (Files, bool) {
            let ignored = ignored.iter().map(|s| s.to_string()).collect();
            let settled =
                settle(&self.work(), &self.work(), old, touched, &ignored, false).unwrap();
            (settled.files, settled.why_not.is_none())
        }

        /// The list that a ready-made build of these files has that ended at `ended`, as the copy for a task has it.
        fn built(&self, ended: Time) -> Files {
            let mut files = self.settle(&Files::default(), None, &[]).0;
            for f in files.files.values_mut() {
                f.was = ANOTHER;
            }
            files.ready = true;
            files.ended = Some(ended);
            files
        }
    }

    const ENDED: Time = (1000, 0);
    const TOUCHED: Option<Time> = Some((2000, 0));

    #[test]
    fn a_file_has_its_old_time_only_when_nothing_can_have_been_built_from_another_content() {
        let (base, task) = (Folder::new("base"), Folder::new("task"));
        for name in ["same", "older", "later", "back", "src/deep"] {
            base.put(name, "one", (10, 0));
        }
        let built = base.built(ENDED);
        assert_eq!(
            base.time("same"),
            (10, 0),
            "a build from nothing changes no time"
        );

        task.put("same", "one", (1500, 7));
        task.put("src/deep", "one", (900, 7));
        task.put("older", "two", (20, 0)); // another commit's, of the same size and from before the build
        task.put("later", "two", (3000, 0));
        task.put("back", "one", (3001, 0)); // as it was, but written since the agent began
        task.put("new", "one", (20, 0));
        let (mut first, usable) = task.settle(&built, TOUCHED, &[]);
        assert!(usable);
        assert_eq!(
            (task.time("same"), task.time("src/deep")),
            ((10, 0), (10, 0))
        );
        assert!(task.time("older") > ENDED && task.time("new") > ENDED);
        assert_eq!(
            (task.time("later"), task.time("back")),
            ((3000, 0), (3001, 0))
        );

        // The next run gives each file what it had, but for one that changed again, also to what the build had.
        first.ended = Some((4000, 0));
        let before = task.time("older");
        task.put("same", "one", (1500, 7));
        task.put("older", "two", (20, 0));
        task.put("later", "one", (3500, 0)); // during the last run
        let (second, usable) = task.settle(&first, TOUCHED, &[]);
        assert!(usable);
        assert_eq!((task.time("same"), task.time("older")), ((10, 0), before));
        assert!(task.time("later") > (4000, 0));

        // After a run that was cut off nobody knows what the kept build was made from.
        assert!(!task.settle(&second, TOUCHED, &[]).1);
    }

    #[test]
    fn a_file_that_may_be_run_now_has_changed_though_its_time_has_not() {
        let f = Folder::new("runs");
        for name in ["tool", "same"] {
            f.put(name, "one", (10, 0));
            f.mode(name, 0o644);
        }
        let mut built = f.built(ENDED);
        f.mode("tool", 0o755);
        f.mode("same", 0o664);
        for touched in [TOUCHED, None] {
            assert!(f.settle(&built, touched, &[]).1);
            assert!(f.time("tool") > ENDED && f.time("same") == (10, 0));
            // As the next commit's files are compared: in the same place, with the time they had.
            f.put("tool", "one", (10, 0));
            for seen in built.files.values_mut() {
                seen.was = (10, 0);
            }
        }
    }

    #[test]
    fn what_the_agent_built_itself_stays_older_than_what_it_changed_after() {
        let (base, task) = (Folder::new("order"), Folder::new("order-task"));
        for f in [&base, &task] {
            f.put("src/a", "one", (10, 0));
            f.put("src/b", "one", (10, 0));
            f.put("same", "one", (10, 0));
        }
        let built = base.built(ENDED);
        std::fs::create_dir_all(task.work().join("target")).unwrap();
        task.put("target/out", "from one", (500, 0));
        task.put("made", "from one", (501, 0)); // no rule leaves it out
        task.put("src/a", "two", (502, 0));
        task.put("src/b", "two", (1000, 3)); // hard on the heels of the build
        let (_, usable) = task.settle(&built, TOUCHED, &["target/"]);
        assert!(usable);
        let times = ["target/out", "made", "src/a", "src/b"].map(|n| task.time(n));
        assert!(
            ENDED < times[0] && times.is_sorted_by(|a, b| a < b),
            "{times:?}"
        );

        // One from before the files that are as they were: it may have been built from another content of theirs.
        task.put("target/out", "from one", (9, 0));
        assert!(!task.settle(&built, TOUCHED, &["target/"]).1);
    }

    #[test]
    fn what_git_leaves_out_is_new_to_a_ready_made_build() {
        let (base, task) = (Folder::new("left-out"), Folder::new("left-out-task"));
        for f in [&base, &task] {
            f.put("src/a", "one", (10, 0));
        }
        let built = base.built(ENDED);
        let ignored = ["local/", "web/node_modules/", ".env"];
        let times = || ["local/x", ".env", "local/y"].map(|n| task.time(n));
        std::fs::create_dir_all(task.work().join("local")).unwrap();
        std::fs::create_dir_all(task.work().join("web/node_modules/a/b")).unwrap();
        task.put("local/x", "x", (400, 0));
        task.put(".env", "x", (401, 0));
        task.put("local/y", "y", (1400, 0));
        let (mut first, usable) = task.settle(&built, TOUCHED, &ignored);
        assert!(usable);
        let [x, env, y] = times();
        assert!(ENDED < x && x < env && y == (1400, 0), "{:?}", times());
        // Also for the runs after it, whatever the first one was: what is there already is as it was, and what comes is new.
        first.ended = Some((4000, 0));
        task.put("local/x", "x", (400, 0));
        task.put(".env", "x", (401, 0));
        task.put("local/came", "x", (402, 0));
        let (mut second, usable) = task.settle(&first, TOUCHED, &ignored);
        assert!(usable && second.ready);
        assert_eq!(times(), [x, env, y]);
        assert!(task.time("local/came") > (4000, 0));
        // One of them that goes again was the agent's own.
        std::fs::remove_file(task.work().join("local/came")).unwrap();
        second.ended = Some((5000, 0));
        assert!(task.settle(&second, TOUCHED, &ignored).1);
        // Also once the task has built from nothing.
        second.ready = false;
        task.put("local/x", "x", (400, 0));
        assert!(task.settle(&second, TOUCHED, &ignored).1);
        assert_eq!(task.time("local/x"), x);

        // Packages have the time their makers gave them, often from before everything here. Nobody builds one from the
        // project's files, but for what tools keep there.
        for name in ["a/index.js", "a/b/c.js", ".package-lock.json"] {
            task.put(&format!("web/node_modules/{name}"), "x", (5, 0));
        }
        std::fs::create_dir_all(task.work().join("web/node_modules/.bin")).unwrap();
        task.link("web/node_modules/.bin/a", "../a/index.js");
        let usable = || task.settle(&built, TOUCHED, &ignored).1;
        assert!(usable());
        assert!(task.time("web/node_modules/a/b/c.js") > ENDED);
        std::fs::create_dir_all(task.work().join("web/node_modules/.cache")).unwrap();
        task.put("web/node_modules/.cache/built", "x", (5, 0));
        assert!(!usable());
        task.put("web/node_modules/.cache/built", "x", (1400, 0));
        assert!(usable());
        // A link that leads out of such a folder: what is there may be as old as the build.
        for (to, stays) in [
            ("../../src", false),
            ("/usr/lib", false),
            ("a/../../../src", false),
            ("a/b", true),
        ] {
            task.link("web/node_modules/linked", to);
            assert_eq!(usable(), stays, "{to}");
        }
    }

    #[test]
    fn what_was_built_is_not_used_once_a_file_it_saw_is_gone() {
        let (base, task) = (Folder::new("gone"), Folder::new("gone-task"));
        for f in [&base, &task] {
            f.put("a", "one", (10, 0));
            f.put(".gitattributes", "one", (10, 0));
            f.put("src/b", "one", (10, 0));
        }
        let built = base.built(ENDED);
        // One that git goes by is a file like any other.
        task.put(".gitattributes", "two", (10, 0));
        let (mut first, usable) = task.settle(&built, TOUCHED, &[]);
        assert!(usable && task.time(".gitattributes") > ENDED);
        // The next commit, and a task, may each lack one.
        std::fs::remove_file(base.work().join("src/b")).unwrap();
        assert!(!base.settle(&built, None, &[]).1);
        std::fs::remove_file(task.work().join("src/b")).unwrap();
        assert!(!task.settle(&built, TOUCHED, &[]).1);
        // Also after a first run that built nothing of it. Once the task has built from nothing, its own runs go on from
        // each other, as they do without a ready-made build.
        first.ended = Some((4000, 0));
        assert!(!task.settle(&first, TOUCHED, &[]).1);
        first.ready = false;
        assert!(task.settle(&first, TOUCHED, &[]).1);
    }

    #[test]
    fn what_was_built_is_not_used_with_another_makefile() {
        let (base, task) = (Folder::new("make"), Folder::new("make-task"));
        for f in [&base, &task] {
            f.put("Makefile", "one", (10, 0));
            f.put("src/rules.mk", "one", (10, 0));
            f.put("src/Makefiles.md", "one", (10, 0));
        }
        let built = base.built(ENDED);
        for f in [&base, &task] {
            let touched = TOUCHED.filter(|_| std::ptr::eq(f, &task));
            let usable = || f.settle(&built, touched, &[]).1;
            f.put("src/Makefiles.md", "two", (3000, 0));
            assert!(usable());
            for name in ["Makefile", "src/rules.mk"] {
                f.put(name, "two", (3000, 0));
                assert!(!usable(), "{name}");
                f.put(name, "one", (11, 0));
                assert!(usable());
            }
            f.put("src/Makefile.inc", "one", (3000, 0));
            assert!(!usable());
            std::fs::remove_file(f.work().join("src/Makefile.inc")).unwrap();
        }
        // Also one that git leaves out, as `configure` writes it, but for a package's.
        std::fs::create_dir_all(task.work().join("local/node_modules/a")).unwrap();
        let usable = || {
            let ignored = ["config.mk", "local/"];
            task.settle(&built, TOUCHED, &ignored).1
        };
        task.put("local/node_modules/a/Makefile", "one", (3000, 0));
        assert!(usable());
        for name in ["config.mk", "local/Makefile"] {
            task.put(name, "one", (3000, 0));
            assert!(!usable(), "{name}");
            std::fs::remove_file(task.work().join(name)).unwrap();
        }
    }

    #[test]
    fn a_file_that_cannot_be_listed_counts_as_changed() {
        use std::os::unix::ffi::OsStrExt;
        let (base, task) = (Folder::new("bytes"), Folder::new("bytes-task"));
        let mut built = base.built(ENDED);
        assert!(task.settle(&built, TOUCHED, &[]).1);
        let name = std::ffi::OsStr::from_bytes(b"src/\xff");
        std::fs::write(task.work().join(name), "x").unwrap();
        assert!(!task.settle(&built, TOUCHED, &[]).1);
        built.ready = false;
        assert!(task.settle(&built, TOUCHED, &[]).1);
    }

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
    fn a_folder_is_new_when_it_got_or_lost_a_name_and_goes_by_the_time_it_has_where_it_was_copied_from(
    ) {
        let (base, task, from) = (
            Folder::new("names"),
            Folder::new("names-task"),
            Folder::new("names-from"),
        );
        for f in [&base, &task, &from] {
            f.put("src/a", "a", (10, 0));
            set_time(&f.work().join("src"), (20, 0)).unwrap();
        }
        let built = base.built(ENDED);
        // The copy's own folder is as new as the copying; the one it was copied from is old.
        let one = |old: &Files, at: Time| {
            set_time(&from.work().join("src"), at).unwrap();
            settle(&task.work(), &from.work(), old, TOUCHED, &Set::new(), false)
                .unwrap()
                .files
        };
        let first = one(&built, (1500, 0));
        assert_eq!(task.time("src"), (20, 0));
        one(&built, (3000, 0));
        assert_eq!(task.time("src"), (3000, 0), "the agent has written in it");
        task.put("src/b", "b", (10, 0));
        for old in [&built, &first] {
            let old = Files {
                ended: Some(ENDED),
                ..old.clone()
            };
            one(&old, (1500, 0));
            assert!(task.time("src") > ENDED, "it holds another name");
        }
        // A link in its place is not followed, or the time of a folder of this machine would show in the sandbox.
        let host = Folder::new("names-host");
        std::fs::create_dir_all(host.work().join("src/deep")).unwrap();
        std::fs::create_dir_all(task.work().join("src/deep")).unwrap();
        set_time(&host.work().join("src/deep"), (5000, 5)).unwrap();
        std::fs::remove_dir_all(from.work().join("src")).unwrap();
        from.link("src", host.work().join("src").to_str().unwrap());
        one(&built, (1500, 0));
        assert!(task.time("src/deep") != (5000, 5));
    }

    #[test]
    fn what_was_built_is_not_used_with_a_link_that_leads_elsewhere_or_was_not_there() {
        let (base, task) = (Folder::new("links"), Folder::new("links-task"));
        for f in [&base, &task] {
            f.put("one", "one", (10, 0));
            f.put("two", "two", (10, 0));
            f.link("current", "one");
            f.link("src/up", "../two");
        }
        let built = base.built(ENDED);
        let usable = || task.settle(&built, TOUCHED, &["packages"]).1;
        assert!(usable(), "the same links");
        // Also on the base branch, whose next build goes on from the one before.
        base.link("current", "two");
        assert!(!base.settle(&built, None, &[]).1);
        // In place of a file or a folder that was there.
        task.link("two", "one");
        assert!(!usable());
        std::fs::remove_file(task.work().join("two")).unwrap();
        task.put("two", "two", (10, 0));
        assert!(usable());
        task.link("added", "src");
        assert!(!usable());
        std::fs::remove_file(task.work().join("added")).unwrap();
        // Also one of the agent's own that git leaves out: it may stand where the build had a folder.
        task.link("packages", "/usr/lib");
        assert!(!usable());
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

    /// A task that had no ready-made build: the list of its last run, which ended at [`ENDED`].
    fn of_a_task(f: &Folder, ignored: &[&str]) -> Files {
        let mut files = f.settle(&Files::unknown(None), TOUCHED, ignored).0;
        files.ended = Some(ENDED);
        files
    }

    #[test]
    fn in_a_task_without_a_ready_made_build_a_file_put_back_or_written_during_a_run_is_new() {
        let f = Folder::new("plain");
        std::fs::create_dir_all(f.work().join("gen")).unwrap();
        for name in ["same", "back", "during", "gen/same", "gen/back"] {
            f.put(name, "one", (100, 0));
        }
        let ran = of_a_task(&f, &["gen/"]);
        assert!(ran.apart && !ran.ready);
        // Its old time, or one from before; while the run went; after it.
        f.put("back", "two", (90, 0));
        f.put("gen/back", "two", (90, 0));
        f.put("during", "two", (900, 0));
        f.put("after", "two", (1100, 0));
        let (files, usable) = f.settle(&ran, TOUCHED, &["gen/"]);
        assert!(usable && files.apart);
        for name in ["same", "gen/same"] {
            assert_eq!(f.time(name), (100, 0), "{name}");
        }
        assert_eq!(f.time("after"), (1100, 0));
        assert!(ENDED < f.time("gen/back") && f.time("gen/back") < f.time("back"));
        assert!(f.time("back") < f.time("during"));
        // The next run gives each what it had.
        let given = ["back", "gen/back", "during"].map(|n| f.time(n));
        f.put("back", "two", (90, 0));
        f.put("gen/back", "two", (90, 0));
        f.put("during", "two", (900, 0));
        let mut again = files;
        again.ended = Some((1200, 0));
        assert!(f.settle(&again, TOUCHED, &["gen/"]).1);
        assert_eq!(["back", "gen/back", "during"].map(|n| f.time(n)), given);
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
    fn what_was_installed_or_generated_while_a_run_went_stays_newer_than_what_it_was_made_from() {
        let f = Folder::new("plain-order");
        std::fs::create_dir_all(f.work().join("deps")).unwrap();
        let put = |at: i64, text: &str| {
            f.put("deps.txt", text, (at, 0));
            f.put("deps/stamp", text, (at + 10, 0));
        };
        put(100, "one");
        let mut ran = of_a_task(&f, &["deps/"]);
        ran.began = Some((800, 0));
        put(850, "two");
        f.put("back", "two", (90, 0));
        let now = |f: &Folder| ["deps.txt", "deps/stamp", "back"].map(|n| f.time(n));
        assert!(f.settle(&ran, TOUCHED, &["deps/"]).1);
        let [list, stamp, back] = now(&f);
        assert!(ENDED < list && list < stamp && stamp < back);
        // So it is for a build that nobody listed: a run that cannot install would fail each time.
        put(100, "one");
        assert!(
            f.settle(&Files::unknown(Some(ENDED)), TOUCHED, &["deps/"])
                .1
        );
        let [list, stamp, _] = now(&f);
        assert!(ENDED < list && list < stamp);
    }

    #[test]
    fn a_time_still_to_come_makes_nothing_else_wait_for_it() {
        let f = Folder::new("plain-to-come");
        std::fs::create_dir_all(f.work().join("env")).unwrap();
        let soon = (clock().0 + 7200, 0);
        for name in ["a", "zone", "env/zone"] {
            f.put(name, "one", soon);
        }
        let ran = of_a_task(&f, &["env/"]);
        assert!(ran.files.values().all(|seen| seen.given < clock()));
        f.put("a", "two", (1100, 0));
        let (files, usable) = f.settle(&ran, TOUCHED, &["env/"]);
        assert!(usable && f.time("a") == (1100, 0));
        assert!(files.files.values().all(|seen| seen.given < clock()));
    }

    #[test]
    fn a_link_to_what_is_all_new_costs_no_build() {
        let f = Folder::new("plain-latest");
        for name in ["r1", "r2"] {
            std::fs::create_dir_all(f.work().join("logs").join(name)).unwrap();
        }
        f.put("logs/r1/x", "one", (100, 0));
        f.link("logs/latest", "r1");
        let ran = of_a_task(&f, &["logs/"]);
        let usable = |to: &str| {
            f.link("logs/latest", to);
            f.settle(&ran, TOUCHED, &["logs/"]).1
        };
        assert!(!usable("r2"), "nothing is there");
        f.put("logs/r2/x", "two", (1100, 0));
        for to in ["r2", "./r2/x", "../logs/r2"] {
            assert!(usable(to), "{to}");
        }
        // What was there before, all of it or some; what is elsewhere; and what another link leads on to.
        f.put("logs/r2/old", "two", (90, 0));
        assert!(usable("r2"), "it is new too, whatever its time says");
        for to in ["../logs", "..", "../..", "/etc/hosts", "gone"] {
            assert!(!usable(to), "{to}");
        }
        f.link("logs/r2/on", "../r1");
        assert!(!usable("r2") && !usable("r2/on") && !usable("r2/on/x"));
    }

    #[test]
    fn a_file_put_back_is_newer_than_what_the_agent_built_itself_meanwhile() {
        let f = Folder::new("plain-own");
        std::fs::create_dir_all(f.work().join("out")).unwrap();
        f.put("a", "one", (100, 0));
        let ran = of_a_task(&f, &["out/"]);
        // Changed and built in the agent's own folder, then put back with a time from before that.
        f.put("out/a", "two", (1500, 0));
        f.put("a", "six", (90, 0));
        assert!(f.settle(&ran, TOUCHED, &["out/"]).1);
        assert_eq!(f.time("out/a"), (1500, 0));
        assert!(f.time("a") > (1500, 0));
    }

    #[test]
    fn what_no_time_can_tell_is_not_built_on_without_a_ready_made_build_either() {
        use std::os::unix::ffi::OsStrExt;
        let f = Folder::new("plain-links");
        std::fs::create_dir_all(f.work().join("env")).unwrap();
        f.put("a", "one", (100, 0));
        f.link("env/python", "/usr/bin/python3");
        let ran = of_a_task(&f, &["env/"]);
        assert!(f.settle(&ran, TOUCHED, &["env/"]).1, "as it was");
        f.link("env/python", "/usr/bin/python2");
        assert!(!f.settle(&ran, TOUCHED, &["env/"]).1);
        f.link("env/python", "/usr/bin/python3");
        // A name that is no text cannot be listed: that file is new each time.
        let odd = f.work().join(std::ffi::OsStr::from_bytes(b"odd\xff"));
        std::fs::write(&odd, "x").unwrap();
        set_time(&odd, (100, 0)).unwrap();
        assert!(f.settle(&ran, TOUCHED, &["env/"]).1);
        assert!(time_of(&std::fs::metadata(&odd).unwrap()) > ENDED);
        // Files that go, and other rules for `make`, are as in any folder that was built in before.
        std::fs::remove_file(f.work().join("a")).unwrap();
        f.put("Makefile", "all:", (1100, 0));
        assert!(f.settle(&ran, TOUCHED, &["env/"]).1);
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

    #[test]
    fn a_list_reads_back_as_it_was_written() {
        let f = Folder::new("list");
        f.put("two words", "x", (10, 5));
        f.mode("two words", 0o755);
        f.link("a link", "two words");
        let mut files = f.built((12, 34));
        assert_eq!(Files::read(&files.text()), Some(files.clone()));
        files.ended = None;
        for (ready, apart, began) in [
            (true, true, None),
            (false, true, Some((5, 6))),
            (false, false, Some(ANOTHER)),
        ] {
            (files.ready, files.apart, files.began) = (ready, apart, began);
            assert_eq!(Files::read(&files.text()), Some(files.clone()));
        }
        assert_eq!(Files::read(""), None);
        assert_eq!(Files::read("-\n3 1.0 nonsense"), None);
    }

    /// A project with a ready-made build of a.txt = "one", task 1 whose work has a.txt = "two" with the same length and an
    /// OLD time, and no run yet.
    fn given_to(name: &str) -> (testdir::TestDir, Arc<Engine>, PathBuf, PathBuf, Value) {
        let dir = testdir::TestDir::new("wr", name);
        let eng = crate::engine::tests::engine_in(&dir, "");
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        for a in [
            vec!["init", "-q"],
            vec!["config", "user.email", "a@example.com"],
            vec!["config", "user.name", "a"],
        ] {
            assert!(std::process::Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(a)
                .status()
                .unwrap()
                .success());
        }
        std::fs::write(repo.join(".gitignore"), "out/\n").unwrap();
        std::fs::write(repo.join("a.txt"), "one\n").unwrap();
        let build = eng.builds().join("s1").join(BUILD);
        std::fs::create_dir_all(build.join("out")).unwrap();
        std::fs::write(build.join("out/a"), "one\n").unwrap();
        let mut k = Kept::at(build.clone(), None);
        let commit = dir.join("commit");
        std::fs::create_dir_all(&commit).unwrap();
        std::fs::write(commit.join(".gitignore"), "out/\n").unwrap();
        std::fs::write(commit.join("a.txt"), "one\n").unwrap();
        k.settle((&commit, &commit), &build, Ok(vec![]));
        std::fs::create_dir_all(build.join("out")).unwrap();
        std::fs::write(build.join("out/a"), "one\n").unwrap();
        k.ended();
        std::fs::write(
            eng.builds().join("s1").join(ABOUT),
            json!({"commit":"x","bytes":4}).to_string(),
        )
        .unwrap();
        let work = dir.join("work");
        std::fs::create_dir_all(&work).unwrap();
        std::fs::write(work.join(".gitignore"), "out/\n").unwrap();
        std::fs::write(work.join("a.txt"), "two\n").unwrap();
        for f in [".gitignore", "a.txt"] {
            set_time(&work.join(f), (1_000_000_000, 0)).unwrap();
        }
        (
            dir,
            eng,
            repo,
            work,
            json!({"id": 1, "ready_build": "make", "check_command": "make"}),
        )
    }
    fn used_as_new(k: &Kept, work: &Path) -> (bool, bool) {
        let out = k.folder.join("out/a");
        let newer = std::fs::metadata(&out)
            .is_ok_and(|m| time_of(&m) > time_of(&std::fs::metadata(work.join("a.txt")).unwrap()));
        (out.exists(), newer)
    }
    fn give(eng: &Engine) {
        let _h = lock(&eng.ready);
        Engine::copy_build(
            &eng.builds().join("s1").join(BUILD),
            &eng.builds().join("a1"),
        )
        .unwrap();
    }

    #[test]
    fn a_build_given_after_a_run_was_refused_one_is_not_used_by_it() {
        let (_d, eng, repo, work, project) = given_to("given-a");
        // The disk was short (or the build was just being swapped) as the run began.
        let mut k = eng.kept_for_runs(1, &json!({"id": 1, "ready_build": ""}), None);
        assert!(!k.same_place());
        let _ = project;
        give(&eng);
        crate::fsutil::private_dir(&k.folder).unwrap();
        eng.settle_kept(&mut k, &work, &work, &repo);
        let (there, newer) = used_as_new(&k, &work);
        assert!(
            !(there && newer),
            "make takes out/a (one) for newer than a.txt (two): stale build used unsettled"
        );
    }

    #[test]
    fn a_given_build_without_its_list_is_not_used() {
        let (_d, eng, repo, work, project) = given_to("given-b");
        let mut k = eng.kept_for_runs(1, &project, None);
        assert!(k.same_place());
        give(&eng);
        // kept_for_runs looked before the rename and removed the list after it.
        let _ = std::fs::remove_file(list_of(&k.folder));
        eng.settle_kept(&mut k, &work, &work, &repo);
        let (there, newer) = used_as_new(&k, &work);
        assert!(!(there && newer), "stale build used without its list");
    }

    #[test]
    fn a_build_given_after_the_run_was_asked_for_is_settled_like_a_copy() {
        let (_d, eng, repo, work, project) = given_to("given-c");
        let mut k = eng.kept_for_runs(1, &project, None);
        give(&eng);
        eng.settle_kept(&mut k, &work, &work, &repo);
        let (there, newer) = used_as_new(&k, &work);
        assert!(!(there && newer), "stale");
        assert!(there);
    }

    /// Task `id` of project 1, with turns that ended well: how many, and whether it made a run of tests.
    fn worked(eng: &Engine, id: i64, turns: i64, ran: bool) {
        eng.db(|c| {
            let with = params![id];
            db::insert(c, "INSERT INTO tasks (id, project_id, title, prompt, state, created_ts) VALUES (?1, 1, 't', 'p', 'idle', 10)", with)?;
            db::insert(c, "INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES (?1, ?1, 'author', 'a', 'idle', 10)", with)?;
            for _ in 0..turns {
                db::insert(c, "INSERT INTO turns (session_id, prompt, state, started_ts) VALUES (?1, 'p', 'done', 10)", with)?;
            }
            let said = if ran { r#"{"text":"x","check_quick":"running"}"# } else { r#"{"text":"x"}"# };
            db::insert(c, "INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (10, ?1, 0, 'note', ?2)", params![id, said])
        })
        .unwrap();
    }

    #[test]
    fn a_copy_is_made_ahead_where_the_projects_tasks_run_tests() {
        let (_d, eng, ..) = given_to("likely");
        let likely = |id: i64| eng.likely_to_run(1, id, 0).unwrap();
        worked(&eng, 100, 0, false);
        // Too few to say anything.
        worked(&eng, 1, 1, false);
        worked(&eng, 2, 1, false);
        assert!(likely(100));
        // Three, and none ran one. A task without a turn that ended is not asked.
        worked(&eng, 3, 1, false);
        worked(&eng, 4, 0, true);
        assert!(!likely(100));
        // One in three.
        worked(&eng, 5, 1, true);
        assert!(!likely(100), "one of four");
        worked(&eng, 6, 1, true);
        assert!(likely(100), "two of five");
        // Only the last ten count.
        for id in 10..20 {
            worked(&eng, id, 1, false);
        }
        assert!(!likely(100));
        // Another project's say nothing here.
        assert!(eng.likely_to_run(2, 100, 0).unwrap());
    }

    #[test]
    fn tasks_that_only_looked_or_waited_do_not_say_that_tests_are_run() {
        let (_d, eng, ..) = given_to("only-looked");
        worked(&eng, 100, 0, false);
        for id in 1..=3 {
            worked(&eng, id, 1, false);
            // As a run leaves them: it waits, goes, and ends; and one that was never made.
            for said in [
                json!({"check_try": "waiting", "run": 1, "command": "ls"}),
                json!({"check_try": "running", "run": 1, "command": "ls", "reads": true}),
                json!({"check_try": "passed", "run": 1, "command": "ls", "output": "a.txt"}),
                json!({"check_try": "room", "run": 2, "command": "make"}),
                json!({"check_quick": "dropped", "run": 2, "command": "make"}),
            ] {
                eng.db(|c| db::insert(c, "INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (10, ?1, 0, 'note', ?2)", params![id, said.to_string()]))
                    .unwrap();
            }
        }
        assert!(!eng.likely_to_run(1, 100, 0).unwrap());
        let ran = json!({"check_try": "running", "run": 3, "command": "make", "reads": false});
        eng.db(|c| db::insert(c, "INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (10, 1, 0, 'note', ?1)", params![ran.to_string()]))
            .unwrap();
        assert!(eng.likely_to_run(1, 100, 0).unwrap());
    }

    /// The names of what there is of copies made before a first run.
    fn copies(eng: &Engine) -> Vec<OsString> {
        let mut names = check::top_names(&eng.builds());
        names.retain(|n| n.to_string_lossy().contains(AHEAD));
        names
    }

    #[test]
    fn what_ends_one_copy_leaves_the_one_that_a_run_began_after_it() {
        let (_d, eng, ..) = given_to("another");
        let first = eng.new_copy(1, true).unwrap();
        eng.drop_this(1, &first);
        let second = eng.new_copy(1, false).unwrap();
        // The thread of the first one hears only now how that went.
        eng.no_copy_of_it(1, &first);
        let there = lock(&eng.ahead).get(&1).cloned();
        assert!(there.is_some_and(|c| Arc::ptr_eq(&c, &second)));
        assert!(second.is_under_way(), "it was stopped");
        eng.drop_this(1, &second);
        assert!(lock(&eng.ahead).is_empty());
    }

    #[test]
    fn while_a_run_of_the_task_goes_or_waits_no_copy_is_made_ahead() {
        let (_d, eng, ..) = given_to("run-goes");
        let n = eng.check_line.join_as(1, "make", false).unwrap();
        assert!(eng.new_copy(1, true).is_none(), "it waits");
        assert!(eng.check_line.my_turn(1, n));
        assert!(eng.new_copy(1, true).is_none(), "it goes");
        // The run itself may have one.
        let copy = eng.new_copy(1, false).unwrap();
        eng.drop_this(1, &copy);
        let end = check_line::End {
            text: String::new(),
            state: "passed",
        };
        eng.check_line.end(1, n, end);
        assert!(eng.new_copy(1, true).is_some());
    }

    #[test]
    fn only_one_in_place_of_a_damaged_one_is_made_again_from_the_same_commit_after_it_failed() {
        let (_d, eng, repo, _, project) = given_to("again");
        for a in [
            vec!["add", "-A"],
            vec!["commit", "-q", "-m", "one"],
            vec!["branch", "-M", "main"],
        ] {
            let git = std::process::Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(a)
                .status();
            assert!(git.unwrap().success());
        }
        let tip = worktree::head(&repo).unwrap();
        let wanted = |mut said: Value| {
            let mut project = project.clone();
            project["path"] = json!(repo);
            project["base_branch"] = json!("main");
            said["made_by"] = json!(made_by(&project));
            project["ready_said"] = json!(said.to_string());
            eng.ready_wanted(&project).is_some()
        };
        let long_ago = now() - AGAIN_AFTER;
        let failed = |ts: i64| json!({"state": "failed", "commit": tip, "ts": ts});
        assert!(wanted(json!({})), "none was tried");
        assert!(!wanted(failed(long_ago)), "the one before it is there");
        let in_place = |ts: i64| {
            let mut said = failed(ts);
            said[DAMAGED] = json!(tip);
            said
        };
        assert!(wanted(in_place(long_ago)));
        assert!(!wanted(in_place(now())), "not at each look");
        // As `give_up_ready` leaves it: made at the next look.
        assert!(wanted(
            json!({"state": "failed", "ts": now(), DAMAGED: tip})
        ));
        // One that failed more than once waits longer.
        let mut twice = in_place(long_ago);
        twice[AGAIN_IN] = json!(2 * AGAIN_AFTER);
        assert!(!wanted(twice.clone()));
        twice["ts"] = json!(now() - 2 * AGAIN_AFTER);
        assert!(wanted(twice));
    }

    #[test]
    fn the_pauses_after_one_that_fails_each_time_get_longer_up_to_a_day() {
        let mut said = json!({"state": "failed", DAMAGED: "x"});
        let mut hours = Vec::new();
        for _ in 0..7 {
            let pause = pause_after(&said, "make");
            hours.push(pause / 3600);
            said = json!({"state": "failed", DAMAGED: "x", "made_by": "make", AGAIN_IN: pause});
        }
        assert_eq!(hours, [1, 2, 4, 8, 16, 24, 24]);
        assert_eq!(
            pause_after(&said, "make all"),
            AGAIN_AFTER,
            "another command"
        );
    }

    #[test]
    fn a_task_with_no_sandbox_is_not_given_the_build_that_is_replaced() {
        let (dir, eng, repo, ..) = given_to("left-behind");
        let git = |args: &[&str]| {
            let git = std::process::Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(args)
                .status();
            assert!(git.unwrap().success());
        };
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "one"]);
        let old = worktree::head(&repo).unwrap();
        std::fs::write(repo.join("new.txt"), "new\n").unwrap();
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "a new file"]);
        let new = worktree::head(&repo).unwrap();
        let project = eng.db(|c| project_folder::for_a_test(c, "p", &repo.to_string_lossy()));
        assert_eq!(project.unwrap(), 1);
        worked(&eng, 1, 1, false);
        eng.db(|c| {
            db::exec(c, "UPDATE tasks SET base_sha = ?1", params![old])?;
            db::exec(c, "UPDATE turns SET ended_ts = ?1", params![now()])
        })
        .unwrap();
        assert_eq!(eng.left_behind(1, &repo, &old, &new), [1]);
        // The same data, with the settings that let agents work without one.
        drop(eng);
        let open = crate::engine::tests::engine_in(
            &dir,
            "sandbox = \"off\"\n[sandbox]\noff = \"always\"\n",
        );
        assert!(open.with_no_sandbox(1, "workroom").is_some());
        assert!(open.left_behind(1, &repo, &old, &new).is_empty());
    }

    #[test]
    fn a_run_that_is_stopped_before_its_copy_is_decided_begins_none() {
        let (_d, eng, repo, work, project) = given_to("stopped-early");
        let over = AtomicBool::new(false);
        let run = || {
            let gone = || over.load(Ordering::SeqCst);
            eng.copy_for_run(1, &project, (&repo, &work), &gone, &|| {})
        };
        let copy = eng.new_copy(1, true).unwrap();
        std::thread::scope(|s| {
            let run = s.spawn(run);
            while !copy.is_waited_for() {
                std::thread::yield_now();
            }
            // As `stop_runs` does.
            over.store(true, Ordering::SeqCst);
            eng.drop_ahead(1);
            assert!(run.join().unwrap().is_err());
        });
        assert!(lock(&eng.ahead).is_empty() && copies(&eng).is_empty());
        // The stop was over before the run looked.
        assert!(run().is_err());
        assert!(lock(&eng.ahead).is_empty() && copies(&eng).is_empty());
        // And without one there is a copy.
        over.store(false, Ordering::SeqCst);
        assert!(run().unwrap().is_some_and(|c| c.is_whole()));
    }

    #[test]
    fn a_run_says_that_it_waits_also_while_others_keep_it_from_beginning() {
        let (_d, eng, repo, work, project) = given_to("says-so");
        let (says, heard) = std::sync::mpsc::sync_channel(1);
        std::thread::scope(|s| {
            let held = lock(&eng.ready);
            let run = s.spawn(|| {
                eng.copy_for_run(1, &project, (&repo, &work), &|| false, &|| {
                    says.send(eng.waits_for_copy(1)).unwrap()
                })
            });
            let said = heard.recv_timeout(Duration::from_secs(20));
            drop(held);
            assert!(run.join().unwrap().is_ok());
            assert_eq!(said, Ok(true), "not a word while it waited");
        });
        assert!(!eng.waits_for_copy(1));
    }

    #[test]
    fn a_copy_counts_what_the_others_still_write_and_the_run_says_why_it_has_none() {
        let (_d, eng, repo, work, project) = given_to("others");
        let run = || eng.copy_for_run(1, &project, (&repo, &work), &|| false, &|| {});
        // More than any disk has.
        let other = eng.new_copy(2, false).unwrap();
        other.takes(1 << 60);
        let why = run().err().unwrap();
        assert_eq!(why, NO_ROOM);
        let mut kept = eng.kept_for_runs(1, &project, Some(&why));
        eng.settle_kept(&mut kept, &work, &work, &repo);
        let said: String = eng
            .db(|c| {
                let sql = "SELECT group_concat(data) FROM events WHERE task_id = 1";
                c.query_row(sql, [], |r| r.get(0))
                    .map_err(|e| e.to_string())
            })
            .unwrap();
        assert!(
            said.contains(&format!("could not be copied ({NO_ROOM})")),
            "{said}"
        );
        // It writes nothing any more.
        eng.drop_this(2, &other);
        assert!(run().unwrap().is_some());
    }

    #[test]
    fn a_copy_ahead_leaves_a_quarter_of_the_room_and_never_less_than_the_least() {
        let gb = |n: u64| n << 30;
        for (floor, least) in [(80, 20), (8, 2), (4, 2), (0, 2)] {
            assert_eq!(free_beside_ahead(gb(floor)), gb(least), "{floor} GB");
        }
    }

    #[test]
    fn a_task_whose_turns_end_without_a_run_gets_no_copy_ahead_any_more() {
        let (_d, eng, ..) = given_to("turns-without");
        worked(&eng, 1, 1, false);
        worked(&eng, 2, 2, false);
        assert!(eng.likely_to_run(1, 1, 0).unwrap());
        assert!(!eng.likely_to_run(1, 2, 0).unwrap());
    }
}
