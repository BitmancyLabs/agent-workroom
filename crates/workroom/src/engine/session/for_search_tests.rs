//! What the sandbox of a search through an account holds, against that of a turn of the same account.

use super::*;
use crate::engine::command_sandbox_tests::starts;
use crate::engine::searcher::MakesRoom;
use crate::engine::tests::engine_with;

/// The agents have a folder, a tool and a server of the person's, and a project.
const SETTINGS: &str = "[agent]\nprogram = \"/bin/true\"\nkinds = \"claude,plan,bare\"\n\
    extra_ro = \"/usr/share=/opt/share\"\ntools = \"/usr/lib\"\n\
    [mcp.notes]\ncommand = \"true\"\n\
    [accounts.bare]\nkind = \"claude\"\n\
    [accounts.plan]\nkind = \"claude\"\nlogin_dir = \"~/plan\"\n";

fn open(dir: &Path, text: &str) -> Arc<Engine> {
    let file = dir.join("settings.toml");
    std::fs::write(&file, text).unwrap();
    let settings = crate::settings::Settings::load_from(Some(file)).unwrap();
    engine_with(dir, &settings, Some(&dir.join("me")))
}

/// An engine with a task of `account`, which has a tool; and both accounts' sign-ins are there.
fn with_task(dir: &Path, text: &str, account: &str) -> Arc<Engine> {
    for login in ["me/plan", "me/.claude"].map(|at| dir.join(at)) {
        std::fs::create_dir_all(&login).unwrap();
        std::fs::write(login.join(".credentials.json"), "made up").unwrap();
    }
    std::fs::create_dir(dir.join("repo")).unwrap();
    let e = open(dir, text);
    e.db(|c| {
        let p = project_folder::for_a_test(c, "one", &dir.join("repo").to_string_lossy())?;
        db::exec(c, "INSERT INTO tasks (id, project_id, title, prompt, state, created_ts, kind, agent_tools) VALUES (1, ?1, 't', 'p', 'working', 1, ?2, 'notes')", params![p, account])?;
        db::exec(c, "INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES (1, 1, 'author', 'claude', 'idle', 1)", [])
    })
    .unwrap();
    e
}

#[test]
fn a_search_has_the_sandbox_of_a_turn_with_less_in_it() {
    compare("claude");
    compare("plan");
}

fn compare(account: &str) {
    let dir = testdir::TestDir::new("wr", "box");
    let e = with_task(&dir, SETTINGS, account);
    // There is no fence program, so neither sandbox is made: what it would be started with is looked at.
    let row = e.row("tasks", 1).unwrap();
    let _ = e.live_for(1, &row, Access::Reads, Began::Person);
    let turn = starts().pop().expect("a turn's sandbox is started");
    let agent = e.agent_of_task_as(1, Some(account)).unwrap();
    let own = e.home.join("searches/1");
    crate::fsutil::private_dir(&own).unwrap();
    let _ = e.room_for_search(&agent, &own);
    let search = starts().pop().expect("a search's sandbox is started");

    // What it shows, read-only: its program, its sign-in and its wall, each but the sign-in's folder as the turn has it.
    let binds = search.ro_binds.iter();
    let binds: Vec<_> = binds.filter(|(_, at)| at != "/etc/alternatives").collect();
    let places: Vec<&str> = binds.iter().map(|(_, at)| at.as_str()).collect();
    let (program, wall) = ("/opt/workroom/agent/true", "/opt/workroom/wall/workroom");
    let want = [program, "/run/workroom-login", "/etc/claude-code", wall];
    assert_eq!(places, want);
    assert!([0, 2, 3].iter().all(|n| turn.ro_binds.contains(binds[*n])));
    assert!(turn.ro_binds.iter().any(|(_, at)| at == "/opt/share"));
    // What it may write is in its own folder, where nothing is but a link to the sign-in.
    assert!(search.dir.starts_with(&own) && search.login_dir == Some(own.join("login")));
    let in_login = std::fs::read_dir(own.join("login")).unwrap();
    let in_login: Vec<_> = in_login.map(|f| f.unwrap().file_name()).collect();
    assert_eq!(in_login, [".credentials.json"]);
    let other = |name: &&String| turn.env.get(*name) != search.env.get(*name);
    let others: Vec<_> = search.env.keys().filter(other).collect();
    assert_eq!(others, ["CLAUDE_CONFIG_DIR"]);
    // A turn has the person's time zone, where the computer names one. A search never has it.
    assert!(!search.env.contains_key("TZ"));
    assert!(!search.workroom_port && turn.workroom_port);
    // All else is the same.
    let mut same = search.clone();
    same.dir = turn.dir.clone();
    same.login_dir = turn.login_dir.clone();
    same.scratch = turn.scratch.clone();
    same.ro_binds = turn.ro_binds.clone();
    same.env = turn.env.clone();
    same.workroom_port = turn.workroom_port;
    assert_eq!(format!("{same:?}"), format!("{turn:?}"));
}

#[test]
fn a_sign_in_that_an_account_falls_back_on_or_whose_plan_is_not_told_of_is_not_searched_with() {
    let dir = testdir::TestDir::new("wr", "falls");
    let moved = dir.join("me/plan/.credentials.json");
    let moved = format!("[agent]\nlogin_file = {moved:?}\n");
    let e = with_task(&dir, &SETTINGS.replace("[agent]\n", &moved), "claude");
    let falls = ("bare", "the account to choose is `claude`");
    for (account, want) in [falls, ("claude", "from another file than")] {
        let own = crate::engine::searcher::Search {
            task_id: 1,
            turn_id: 1,
            account,
            words: "x",
            results: 1,
        };
        let why = e.may_search(&own).err().unwrap().why;
        assert!(why.contains(want), "{why}");
    }
}

#[test]
fn a_start_takes_the_sign_ins_name_from_what_a_cut_search_left_and_follows_no_link() {
    let dir = testdir::TestDir::new("wr", "left");
    let searches = dir.join("home/searches");
    let name = |of: PathBuf| {
        std::fs::create_dir_all(of.join("sign-in")).unwrap();
        let name = of.join("sign-in").join(entry::SHOWN_LOGIN_NAME);
        std::fs::write(&name, "made up").unwrap();
        name
    };
    let (left, other) = (name(searches.join("1")), name(dir.join("other")));
    let link = |to: &str, at: &str| std::os::unix::fs::symlink(dir.join(to), searches.join(at));
    link("other", "2").unwrap();
    std::fs::create_dir(searches.join("3")).unwrap();
    link("other/sign-in", "3/sign-in").unwrap();
    drop(open(&dir, SETTINGS));
    assert!(!left.exists() && !searches.exists() && other.exists());
}
