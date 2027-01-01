//! What the sandbox of each command that is no agent holds: the project's check, a workflow's command and the project's
//! setup. Each start is compared whole with one written out here by hand, so that a folder, a variable or a limit that
//! only one of them gets, or no longer gets, is seen.

use super::check::{self, Fenced, FencedEnd, Limits};
use super::command_memory::Ceiling;
use super::finish_line::tests::{place, Place};
use super::how_runs::NoSandbox;
use super::*;
use crate::copy_size::Own;
use crate::settings::sandbox_off::Began;
use std::cell::RefCell;

thread_local! {
    /// The starts of this thread, each with whether its folder was there, private and empty.
    static STARTED: RefCell<Vec<(Start, bool)>> = const { RefCell::new(Vec::new()) };
}

/// A session is about to be started.
pub(super) fn note(start: &Start) {
    use std::os::unix::fs::PermissionsExt;
    let private =
        std::fs::metadata(&start.dir).is_ok_and(|m| m.permissions().mode() & 0o777 == 0o700);
    let empty = std::fs::read_dir(&start.dir).is_ok_and(|mut d| d.next().is_none());
    STARTED.with_borrow_mut(|all| all.push((start.clone(), private && empty)));
}

/// The starts of this thread since this was last asked.
pub(super) fn starts() -> Vec<Start> {
    STARTED.take().into_iter().map(|(start, _)| start).collect()
}

const OPEN: NoSandbox = NoSandbox {
    task_id: 1,
    began: Began::ByItself,
};

/// A project with one commit, and an agent with a tool folder, a read-only folder and downloaded packages.
struct Made {
    p: Place,
    repo: PathBuf,
    head: String,
    agent: AgentEntry,
    tool: String,
    packages: String,
}

fn made(name: &str) -> Made {
    let p = place(name, false);
    let repo = p.dir.join("project");
    let text = |path: PathBuf| path.to_string_lossy().into_owned();
    let tool = p.dir.join("tool");
    std::fs::create_dir_all(tool.join("bin")).unwrap();
    let packages = text(p.e.packages_dir(p.project));
    let mut agent = p.e.agent_for(&repo.to_string_lossy());
    agent.tools = vec![tool.clone()];
    agent.extra_ro = vec![
        ("/usr/share".into(), "/opt/share".into()),
        (packages.clone(), packages.clone()),
    ];
    Made {
        head: worktree::head(&repo).unwrap(),
        tool: text(tool),
        p,
        repo,
        agent,
        packages,
    }
}

impl Made {
    /// The one start of `run`, whose folder in the data folder is `dir` and has something left in it by an earlier run.
    fn start_of(&self, dir: &str, run: impl FnOnce(&Engine)) -> Start {
        let dir = self.p.dir.join("home").join(dir);
        std::fs::create_dir_all(dir.join("left")).unwrap();
        std::fs::write(dir.join("left/over"), "x").unwrap();
        STARTED.take();
        run(&self.p.e);
        let mut all = STARTED.take();
        assert_eq!(all.len(), 1);
        let (start, fresh) = all.remove(0);
        assert!(
            fresh,
            "what an earlier run left is there, or others can read the folder"
        );
        if start.chosen.is_some() {
            assert!(!dir.exists(), "the folder stays after the run");
        }
        start
    }

    /// What all three hold: `what` names it, `dir` is its folder.
    fn all_hold(&self, what: &str, dir: &str, open: bool) -> Start {
        let e = &self.p.e;
        let backend = if open { Backend::None } else { Backend::Bwrap };
        let dir = self.p.dir.join("home").join(dir);
        let mut start = Start::new(backend, what, &dir, Path::new("/bin/true"));
        start.chosen =
            fence::none::Chosen::new("no sandbox for this project's agents (agent.sandbox = off)")
                .filter(|_| open);
        start.scratch = e.scratch_root().unwrap();
        start.home_on_disk = true;
        start.limits = e.copy_room().limits(Own::of(&self.repo, &self.head));
        let same = |p: &str| (p.to_string(), p.to_string());
        if Path::new("/etc/alternatives").is_dir() {
            start.ro_binds.push(same("/etc/alternatives"));
        }
        start.ro_binds.extend([
            (self.tool.clone(), "/opt/workroom/tools/1".to_string()),
            ("/usr/share".into(), "/opt/share".into()),
            same(&self.packages),
        ]);
        start.env = [
            ("PATH", path("/opt/workroom/tools/1/bin:", open)),
            ("PIP_FIND_LINKS", self.packages.clone()),
            ("UV_FIND_LINKS", self.packages.clone()),
            ("PIP_NO_INDEX", "1".into()),
            ("UV_OFFLINE", "1".into()),
        ]
        .map(|(name, value)| (name.to_string(), value))
        .into();
        start.scope = scope(most(e.sandbox_memory(false)));
        start
    }

    /// The project's check: `needs` is what the person let it use.
    fn check(&self, e: &Engine, open: bool, needs: &[&str], more: More) {
        let limits = Limits::from(Duration::from_secs(20)).open(open.then_some(&OPEN));
        e.check_in_sandbox(
            ("a7", more.keeps, limits),
            &self.agent,
            &self.repo,
            (&self.repo, &self.head),
            ("", "true", needs, true),
            (more.quick, &|| {}),
        );
    }

    /// What the check adds for its view of the repository.
    fn add_view(&self, start: &mut Start) {
        let view = self.p.dir.join("home/git-views/a7");
        for p in [view, worktree::objects_of(&self.repo).unwrap()] {
            let p = p.to_string_lossy().into_owned();
            start.ro_binds.push((p.clone(), p));
        }
    }

    fn command(&self, e: &Engine, open: bool, env: &[(&str, &str)]) -> Fenced {
        let (followed, argv) = shell::followed("true");
        let env = env.iter().map(|(n, v)| (n.to_string(), v.to_string()));
        e.command_in_sandbox(
            7,
            &self.agent,
            &self.repo,
            &self.head,
            (&argv, &followed),
            20,
            &AtomicBool::new(false),
            env.collect(),
            open.then_some(&OPEN),
        )
    }

    fn setup(
        &self,
        e: &Engine,
        open: bool,
        agent: &AgentEntry,
        ceiling: Option<&Ceiling>,
    ) -> Result<(), String> {
        e.run_on_copy(
            &self.p.dir.join("home/setups/t7"),
            ("setup", open.then_some(&OPEN)),
            agent,
            (&self.repo, SIZE),
            &["true"],
            (&AtomicBool::new(false), ceiling),
            |_| {},
            |_| {},
        )
        .map(drop)
    }
}

/// What only a check may be given.
struct More<'a> {
    keeps: check::Keeps<'a>,
    quick: Option<&'a quick_check::Given<'a>>,
}

const NONE: More = More {
    keeps: check::Keeps::Nothing,
    quick: None,
};

/// The size limits a setup is given, which are not those of the project's commit.
const SIZE: fence::copy::Limits = fence::copy::Limits {
    max_files: 11,
    max_bytes: 1 << 20,
    max_name_bytes: 1 << 12,
    link_roots: &["/usr"],
};

fn path(front: &str, open: bool) -> String {
    if open {
        format!("{front}{}", std::env::var("PATH").unwrap_or_default())
    } else {
        format!("{front}/usr/local/bin:/usr/bin:/bin")
    }
}

fn most(bytes: Option<u64>) -> String {
    bytes.map_or("infinity".into(), |b| b.to_string())
}

/// The scope, where this machine has systemd's.
fn scope(memory_max: String) -> Option<Scope> {
    let there = std::env::var_os("XDG_RUNTIME_DIR").is_some()
        && Path::new(fence::bwrap::SYSTEMD_RUN).exists();
    there.then(|| Scope {
        unit: None,
        memory_max,
        tasks_max: sandbox_room::TASKS_MAX,
        extra_props: Vec::new(),
    })
}

#[track_caller]
fn same(start: &Start, wanted: &Start) {
    assert_eq!(format!("{start:#?}"), format!("{wanted:#?}"));
}

#[test]
fn a_check_holds_its_view_of_the_repository_and_what_the_person_let_it_use() {
    let m = made("holds-check");
    let e = &m.p.e;
    for open in [false, true] {
        let mut wanted = m.all_hold("check", "checks/a7", open);
        m.add_view(&mut wanted);
        same(
            &m.start_of("checks/a7", |e| m.check(e, open, &[], NONE)),
            &wanted,
        );

        // With sandboxes of its own and the browsers, which come first on the PATH, and the memory of a big command.
        let parts = check_fix::BrowserParts::find(&e.home);
        wanted.nested = !open;
        wanted.ro_binds.extend(parts.binds);
        if let Some(b) = parts.browsers {
            wanted.env.insert("PLAYWRIGHT_BROWSERS_PATH".into(), b);
        }
        let front = parts.path_front.map(|f| f + ":").unwrap_or_default();
        let front = path(&format!("{front}/opt/workroom/tools/1/bin:"), open);
        wanted.env.insert("PATH".into(), front);
        wanted.scope = scope(most(e.sandbox_memory(true)));
        let needs = ["nested", "browsers"];
        same(
            &m.start_of("checks/a7", |e| m.check(e, open, &needs, NONE)),
            &wanted,
        );
    }
}

#[test]
fn a_quick_check_holds_its_lists_and_a_run_with_a_kept_build_its_place() {
    let m = made("holds-quick");
    let (kept, lists) = (m.p.dir.join("kept"), m.p.dir.join("lists"));
    let given = quick_check::Given::for_tests("base1", kept.clone(), lists.clone());
    let quick = More {
        keeps: check::Keeps::Nothing,
        quick: Some(&given),
    };
    let mut wanted = m.all_hold("check", "checks/a7", false);
    m.add_view(&mut wanted);
    let plain = wanted.clone();
    let text = |p: PathBuf| p.to_string_lossy().into_owned();
    wanted
        .ro_binds
        .push((text(lists.clone()), text(lists.clone())));
    wanted.login_dir = Some(kept.clone());
    for (name, value) in [
        ("WORKROOM_CHANGED_FILES", text(lists.join("changed"))),
        ("WORKROOM_REMOVED_FILES", text(lists.join("removed"))),
        ("WORKROOM_KEPT_DIR", text(kept)),
        ("WORKROOM_BASE_COMMIT", "base1".into()),
    ] {
        wanted.env.insert(name.into(), value);
    }
    same(
        &m.start_of("checks/a7", |e| m.check(e, false, &[], quick)),
        &wanted,
    );

    // With no sandbox no place is the same in two runs.
    for open in [false, true] {
        // Built at that one place: an earlier run left a folder, and a list of no files that does not say `apart`.
        let built = m.p.dir.join("home/check-builds/a7");
        std::fs::create_dir_all(built.join("target")).unwrap();
        std::fs::write(ready::list_of(&built), "-\n").unwrap();
        let project = json!({"id": m.p.project});
        let mut build = m.p.e.kept_for_runs(7, &project, None);
        let more = More {
            keeps: check::Keeps::Folder(&mut build),
            quick: None,
        };
        let start = m.start_of("checks/a7", |e| m.check(e, open, &[], more));
        assert_eq!(start.work_same_place, !open);
        if !open {
            let wanted = Start {
                work_same_place: true,
                ..plain.clone()
            };
            same(&start, &wanted);
        }
    }
}

#[test]
fn a_workflows_command_holds_what_its_step_gave_it() {
    let m = made("holds-command");
    for open in [false, true] {
        let mut wanted = m.all_hold("command", "commands/t7", open);
        same(
            &m.start_of("commands/t7", |e| drop(m.command(e, open, &[]))),
            &wanted,
        );
        // A value of the step's stays, but not its PATH.
        let env = [("PATH", "/mine"), ("PIP_NO_INDEX", "0"), ("WORD", "x")];
        for (name, value) in &env[1..] {
            wanted.env.insert(name.to_string(), value.to_string());
        }
        same(
            &m.start_of("commands/t7", |e| drop(m.command(e, open, &env))),
            &wanted,
        );
    }
}

#[test]
fn a_setup_holds_nothing_of_its_own() {
    let m = made("holds-setup");
    let start = |open, agent: &AgentEntry, ceiling: Option<&Ceiling>| {
        m.start_of("setups/t7", |e| drop(m.setup(e, open, agent, ceiling)))
    };
    for open in [false, true] {
        let mut wanted = m.all_hold("setup", "setups/t7", open);
        wanted.limits = SIZE;
        same(&start(open, &m.agent, None), &wanted);
        wanted.scope = scope("4096".into());
        same(&start(open, &m.agent, Some(&Ceiling::new(4096))), &wanted);
    }
    // An agent with no folders of its own: the sandbox's own PATH is left as it is.
    let mut bare = m.agent.clone();
    bare.tools.clear();
    bare.extra_ro.clear();
    assert!(start(false, &bare, None).env.is_empty());
    let env = start(true, &bare, None).env;
    assert_eq!(env, [("PATH".to_string(), path("", true))].into());
}

#[test]
fn where_the_folder_can_not_be_made_nothing_starts_and_each_says_so() {
    let m = made("holds-none");
    let home = m.p.dir.join("home");
    for name in ["checks", "commands", "setups"] {
        let _ = std::fs::remove_dir_all(home.join(name));
        std::fs::write(home.join(name), "in the way").unwrap();
    }
    STARTED.take();
    let e = &m.p.e;
    let of = |dir: &str| crate::fsutil::private_dir(&home.join(dir)).unwrap_err();
    let end = e.check_in_sandbox(
        ("a7", check::Keeps::Nothing, Duration::from_secs(20)),
        &m.agent,
        &m.repo,
        (&m.repo, &m.head),
        ("", "true", &[], true),
        (None, &|| {}),
    );
    assert_eq!((end.state, end.why), ("error", of("checks/a7")));
    let FencedEnd::NotStarted(why) = m.command(e, false, &[]).end else {
        panic!("it ran");
    };
    assert_eq!(why, of("commands/t7"));
    assert_eq!(m.setup(e, false, &m.agent, None), Err(of("setups/t7")));
    assert!(STARTED.take().is_empty());
}
