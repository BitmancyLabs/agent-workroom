//! Area: Checks.
//!
//! Whether what was built before still fits the files as they are now, and the times these get for that ([`settle`]).
//!
//! **Times and places.** Most build tools go by a file's time, and a new task's files are all newer than any build. So
//! the files a build saw are listed with their content's hash and their time ([`Files`]), and in the copy of the work
//! that a run is given, which is thrown away afterwards, a file that is as it was gets the time it had, and one that
//! changed a time after the build ([`settle`]). Where no time can tell, the build is not used: a test must never try what
//! was built before a change. Many tools also write whole paths into what they build, so the build and
//! the runs that start from it find their work at the same place (`fence::bwrap::SANDBOX_WORK`).

use std::os::fd::OwnedFd;

use super::files::{clock, hash_of, link_hash, next, set_time, time_of};
use super::files::{Seen, Time, ANOTHER, OWN, REWRITTEN};
use super::*;

/// Why nothing is used where a file cannot be listed.
const UNLISTED: &str = "a file has a name that is no text";

/// The files of the work as a run is given them, and what is said of them ([`settle`]).
pub(super) struct Settled {
    pub(super) files: Files,
    /// Why what was built before cannot be used with them; none when it can.
    pub(super) why_not: Option<String>,
    /// Why only what Cargo built can be, and what of that ([`cargos::keep_only`]); none when all of it can.
    pub(super) only_cargos: Option<(String, cargos::Stays)>,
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
pub(super) fn settle(
    work: &Path,
    source: &Path,
    old: &Files,
    touched: Option<Time>,
    ignored: &Set<String>,
    cargos: bool,
) -> std::io::Result<Settled> {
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
    // The order of these is part of what they mean: what is new is known once the whole folder was walked, and of all that
    // is found no time can tell, the first is what a person reads ([`Walk::need`]).
    walk.need(old.ended.is_some(), || {
        "the run that built last was cut off".into()
    });
    let from = std::fs::canonicalize(source)
        .and_then(|s| fence::sys::open_dir_no_links(&s))
        .ok();
    walk.folder("", from)?;
    walk.look_for_gone();
    // A time that is still to come is no time to go by: all that changes later would have to be newer than that.
    let now = if walk.strict() {
        (i64::MAX, 0)
    } else {
        clock()
    };
    let own = walk.put_own_in_order(now);
    walk.hand_out_times(own, now);
    walk.ask_of_links();
    walk.write_times()?;
    Ok(walk.settled())
}

/// The work as [`settle`] goes through it, and what it has found so far.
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
        let alike = |o: &&Seen| o.size == found.size && o.runs == found.runs && o.sha != REWRITTEN;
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
                    let why =
                        format!("{rel}, of a package kept in the project, is new or has changed");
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
                        self.need_but_for_cargo(fine, || format!("{rel} is new or has changed"));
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

    /// The whole folder was walked: what the list has and the work has not is gone.
    fn look_for_gone(&mut self) {
        let old = self.old;
        if !self.strict() && self.cargos {
            let listed = |path: &str| self.new.contains_key(path);
            let gone = old.files.iter().filter(|(path, _)| !listed(path));
            let vendored = gone.map(|(path, _)| path).find(|p| self.is_vendored(p));
            if let Some(path) = vendored.cloned() {
                self.need(false, || {
                    format!("{path}, of a package kept in the project, is gone")
                });
            }
        }
        if self.strict() {
            // What the agent built goes and comes. A file it had there and has not any more is as without a ready-made build.
            let gone: Vec<&str> = old
                .files
                .iter()
                .filter(|(path, o)| o.sha != OWN && !self.new.contains_key(*path))
                .map(|(path, _)| path.trim_end_matches('/'))
                .collect();
            if let Some(first) = gone.first() {
                self.need_but_for_cargo(false, || {
                    format!("{first} was there and is not in this task")
                });
                self.all_again = true;
                self.same_settings &= !gone.iter().any(|g| cargos::is_settings(g));
            }
            if self.all_again {
                self.changed.clear();
                for (path, seen) in &self.new {
                    if seen.sha != OWN && !path.ends_with("//") {
                        self.changed.entry(seen.was).or_default().push(path.clone());
                    }
                }
            }
        }
    }

    /// Put what git leaves out and is new in the order of its times, where it needs another one: among all that changed, or
    /// in a build that is not `strict` by itself, which is given back.
    fn put_own_in_order(&mut self, now: Time) -> BTreeMap<Time, Vec<String>> {
        // One that is new gets a time after the files that are as they were. That turns nothing round only where it was later
        // than they are: one from before may have been built from another content of theirs, unless it was installed.
        let strict = self.strict();
        let mut own: BTreeMap<Time, Vec<String>> = BTreeMap::new();
        for (was, path, packages) in std::mem::take(&mut self.own) {
            if was <= self.ended || was > now {
                self.need(!strict || packages || was > self.begun, || {
                    format!("{path}, which git leaves out, is older than the task's other files")
                });
                let of = if strict { &mut self.changed } else { &mut own };
                of.entry(was).or_default().push(path);
            } else {
                self.latest = self.latest.max(was);
            }
        }
        own
    }

    /// Give each that is new its time after the last run's end. `own`: as [`Walk::put_own_in_order`] gave it.
    fn hand_out_times(&mut self, mut own: BTreeMap<Time, Vec<String>>, now: Time) {
        let strict = self.strict();
        let mut last = self.ended;
        let mut give = |was: Time, paths: &[String], last: &mut Time| {
            // One that is just later than the end may come before the last that was put there.
            *last = if was > *last { was } else { next(*last) };
            for path in paths {
                if let Some(seen) = self.new.get_mut(path) {
                    seen.given = *last;
                }
            }
        };
        if strict {
            for (was, paths) in &self.changed {
                give(*was, paths, &mut last);
            }
        } else {
            // First those written while the last run went, in their order, then those after it.
            let began = self.old.began.unwrap_or(self.ended).min(self.ended);
            let mut real = self.changed.split_off(&began);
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
            last = last.max(self.latest);
            for paths in own
                .values()
                .chain(self.changed.values())
                .chain(to_come.values())
            {
                give(ANOTHER, paths, &mut last);
            }
        }
    }

    /// Of the links that lead elsewhere than they did: is all that is there new? Every time is handed out by now.
    fn ask_of_links(&mut self) {
        for (rel, to) in std::mem::take(&mut self.links) {
            let fine = self.all_new(&rel, &to);
            self.need(fine, || format!("the link {rel} is new or leads elsewhere"));
        }
    }

    fn write_times(&self) -> std::io::Result<()> {
        for (path, seen) in &self.new {
            // A folder's time in the copy is that of the copying; a file's is already the one it was copied with.
            if !path.ends_with("//") && (path.ends_with('/') || seen.given != seen.was) {
                set_time(&self.top.join(path), seen.given)?;
            }
        }
        Ok(())
    }

    /// How far what was built fits, with the list for the next run.
    fn settled(self) -> Settled {
        let stays = cargos::Stays {
            own: !self.all_again,
            scripts: self.same_settings
                && self.new.keys().filter(|p| cargos::is_settings(p)).all(|p| {
                    std::fs::read_to_string(self.top.join(p)).is_ok_and(|t| !t.contains("env"))
                }),
        };
        Settled {
            files: Files {
                ended: None,
                ready: self.old.ready && self.why_not.is_none(),
                apart: self.old.apart,
                began: None,
                files: self.new,
            },
            why_not: self.why_not,
            only_cargos: self.only_cargos.map(|why| (why, stays)),
        }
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
pub(super) fn holds_packages(folder: &Path) -> bool {
    let name = folder.file_name().and_then(|n| n.to_str());
    name.is_some_and(|n| ["node_modules", "bower_components"].contains(&n))
}

/// Is this a file with `make`'s own rules, or one that such a file takes in?
pub(super) fn is_makefile(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    ["Makefile", "makefile", "GNUmakefile"].iter().any(|m| {
        name.strip_prefix(m)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    }) || name.ends_with(".mk")
}

/// Is this name at the top of a folder of installed packages a tool's own, and not a package or how to find one?
pub(super) fn built_among_packages(name: &str) -> bool {
    name.starts_with('.') && ![".bin", ".pnpm", ".package-lock.json"].contains(&name)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A folder of a test, with files whose time is what the test says.
    pub(in crate::engine::ready) struct Folder(pub(in crate::engine::ready) testdir::TestDir);

    impl Folder {
        pub(in crate::engine::ready) fn new(name: &str) -> Folder {
            let f = Folder(testdir::TestDir::new("workroom-ready", name));
            std::fs::create_dir_all(f.work().join("src")).unwrap();
            f
        }

        pub(in crate::engine::ready) fn work(&self) -> PathBuf {
            self.0.path().join("work")
        }

        pub(in crate::engine::ready) fn put(&self, name: &str, text: &str, time: Time) {
            std::fs::write(self.work().join(name), text).unwrap();
            set_time(&self.work().join(name), time).unwrap();
        }

        pub(in crate::engine::ready) fn link(&self, name: &str, to: &str) {
            let _ = std::fs::remove_file(self.work().join(name));
            std::os::unix::fs::symlink(to, self.work().join(name)).unwrap();
        }

        pub(in crate::engine::ready) fn mode(&self, name: &str, mode: u32) {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::Permissions::from_mode(mode);
            std::fs::set_permissions(self.work().join(name), mode).unwrap();
        }

        pub(in crate::engine::ready) fn time(&self, name: &str) -> Time {
            time_of(&std::fs::metadata(self.work().join(name)).unwrap())
        }

        pub(in crate::engine::ready) fn settle(
            &self,
            old: &Files,
            touched: Option<Time>,
            ignored: &[&str],
        ) -> (Files, bool) {
            let ignored = ignored.iter().map(|s| s.to_string()).collect();
            let settled =
                settle(&self.work(), &self.work(), old, touched, &ignored, false).unwrap();
            (settled.files, settled.why_not.is_none())
        }

        /// The list that a ready-made build of these files has that ended at `ended`, as the copy for a task has it.
        pub(in crate::engine::ready) fn built(&self, ended: Time) -> Files {
            let mut files = self.settle(&Files::default(), None, &[]).0;
            for f in files.files.values_mut() {
                f.was = ANOTHER;
            }
            files.ready = true;
            files.ended = Some(ended);
            files
        }
    }

    pub(in crate::engine::ready) const ENDED: Time = (1000, 0);
    pub(in crate::engine::ready) const TOUCHED: Option<Time> = Some((2000, 0));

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
}
