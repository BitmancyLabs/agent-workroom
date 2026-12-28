//! Push branch, with a real engine and a second repository as the remote.

use super::*;
use crate::engine::finish_line::tests::{place, Place};

/// What a turn wrote and a later one took out again. No key of anybody's.
const TAKEN_OUT: &str = "a-made-up-word-that-was-never-to-leave";

/// One at a time: a push under way is remembered by its task's number for the whole program ([`busy`]), and each test's
/// first task is number 1.
static ONE: Mutex<()> = Mutex::new(());

fn git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .current_dir(dir)
        .args([
            "-c",
            "user.name=Else",
            "-c",
            "user.email=else@example.invalid",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A project whose main follows `origin`, a repository beside it, and whose person has a name for git.
fn online(name: &str) -> (Place, PathBuf, PathBuf) {
    let p = place(name, false);
    let (here, there) = (p.dir.join("project"), p.dir.join("online.git"));
    git(
        &p.dir,
        &["init", "-q", "--bare", "-b", "main", "online.git"],
    );
    git(&here, &["config", "user.name", "Pat Person"]);
    git(&here, &["config", "user.email", "pat@example.invalid"]);
    git(
        &here,
        &["remote", "add", "origin", &there.to_string_lossy()],
    );
    git(&here, &["push", "-q", "-u", "origin", "main"]);
    (p, here, there)
}

/// Press Push branch, as the page does: what was shown is sent back. What the conversation says when it is over.
fn push(p: &Place, id: i64) -> String {
    let said = |p: &Place| -> Vec<String> {
        let sql = "SELECT data FROM events WHERE task_id = ?1 AND kind = 'note' ORDER BY id";
        let rows = p.e.db(|c| db::rows(c, sql, params![id])).unwrap();
        rows.iter()
            .filter_map(|r| serde_json::from_str::<Value>(r["data"].as_str()?).ok())
            .filter_map(|d| d["text"].as_str().map(str::to_string))
            .filter(|t| t.starts_with("Pushed ") || t.starts_with("Not done"))
            .collect()
    };
    let before = said(p).len();
    let shown = p.e.publish_view(id).unwrap()["push"].clone();
    p.e.publish(id, &json!({"action": "push", "shown": shown}))
        .unwrap();
    let since = std::time::Instant::now();
    loop {
        if let Some(last) = said(p).get(before) {
            while lock(busy()).contains(&id) {
                std::thread::sleep(Duration::from_millis(5));
            }
            return last.clone();
        }
        assert!(
            since.elapsed() < Duration::from_secs(30),
            "the push never ended"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn what_a_later_turn_took_out_is_not_sent() {
    let _one = lock(&ONE);
    let (p, _, there) = online("push-taken-out");
    let id = p.task("notes.txt", TAKEN_OUT);
    p.works(id, "notes.txt", "only this\n");
    assert!(push(&p, id).starts_with("Pushed "));
    let sent = git(&there, &["log", "-p", &format!("main..task/t{id}")]);
    assert!(sent.contains("only this"), "{sent}");
    assert!(
        !sent.contains(TAKEN_OUT),
        "it went online all the same: {sent}"
    );
}

#[test]
fn an_accounts_id_is_not_in_the_commit_that_is_pushed() {
    let _one = lock(&ONE);
    let (p, _, there) = online("push-account");
    let id = p.task("b.txt", "two\n");
    p.accounts_work(id);
    assert!(push(&p, id).starts_with("Pushed "));
    let commits = format!("main..task/t{id}");
    let log = git(&there, &["log", "--format=fuller", &commits]);
    assert_eq!(
        Place::named(&log, "Assisted-by: "),
        ["Agent", "Claude Code", "Antigravity CLI"],
        "{log}"
    );
}

#[test]
fn more_work_is_pushed_on_top_and_anybody_elses_commit_is_not_undone() {
    let _one = lock(&ONE);
    let (p, here, there) = online("push-again");
    let id = p.task("b.txt", "two\n");
    let branch = format!("task/t{id}");
    assert!(push(&p, id).starts_with("Pushed "));
    let first = git(&there, &["rev-parse", &branch]);
    assert!(push(&p, id).starts_with("Pushed "), "the same again");
    assert_eq!(git(&there, &["rev-parse", &branch]), first);

    // More work, and a newer main taken in.
    p.works(id, "b.txt", "three\n");
    std::fs::write(here.join("m.txt"), "main\n").unwrap();
    git(&here, &["add", "-A"]);
    git(&here, &["commit", "-q", "-m", "On main"]);
    let wt = p.dir.join(format!("home/worktrees/t{id}"));
    git(&wt, &["merge", "-q", "--no-edit", "main"]);
    let view = p.e.publish_view(id).unwrap();
    assert_eq!(view["along"], json!({"count": 1, "named": ["On main"]}));
    assert!(push(&p, id).starts_with("Pushed "));
    let main = git(&here, &["rev-parse", "main"]);
    let parents = git(&there, &["log", "-1", "--format=%P", &branch]);
    assert_eq!(parents, format!("{first} {main}"));

    // Somebody takes the last push back online, so the files there are those of an earlier turn: that stays.
    let other = p.dir.join("other");
    git(
        &p.dir,
        &["clone", "-q", "-b", &branch, "online.git", "other"],
    );
    git(&other, &["revert", "--no-edit", "-m", "1", "HEAD"]);
    git(&other, &["push", "-q"]);
    git(&here, &["fetch", "-q"]);
    let theirs = git(&there, &["rev-parse", &branch]);
    p.works(id, "b.txt", "four\n");
    let said = push(&p, id);
    assert!(
        said.contains("has something this task did not send"),
        "{said}"
    );
    assert_eq!(git(&there, &["rev-parse", &branch]), theirs);
}

/// A task that pushed `TAKEN_OUT` in its files, which a later turn took out.
fn sent_and_taken_out(p: &Place) -> i64 {
    let id = p.task("notes.txt", TAKEN_OUT);
    assert!(push(p, id).starts_with("Pushed "));
    p.works(id, "notes.txt", "only this\n");
    id
}

#[test]
fn what_went_to_one_address_does_not_follow_to_another() {
    let _one = lock(&ONE);
    let (p, here, _) = online("push-elsewhere");
    let id = sent_and_taken_out(&p);
    // The same remote's name, another address.
    git(&p.dir, &["clone", "-q", "--bare", "project", "public.git"]);
    let public = p.dir.join("public.git");
    git(&public, &["branch", "-D", &format!("task/t{id}")]);
    git(
        &here,
        &["remote", "set-url", "origin", &public.to_string_lossy()],
    );
    assert!(push(&p, id).starts_with("Pushed "));
    let sent = git(&public, &["log", "-p", &format!("main..task/t{id}")]);
    assert!(
        sent.contains("only this") && !sent.contains(TAKEN_OUT),
        "{sent}"
    );
}

#[test]
fn a_branch_deleted_online_does_not_come_back_with_what_it_had() {
    let _one = lock(&ONE);
    let (p, _, there) = online("push-deleted");
    let id = sent_and_taken_out(&p);
    let branch = format!("task/t{id}");
    git(&there, &["branch", "-D", &branch]);
    let said = push(&p, id);
    assert!(said.contains("was deleted online"), "{said}");
    assert_eq!(git(&there, &["branch", "--list", &branch]), "");
    assert!(push(&p, id).starts_with("Pushed "), "pressed again");
    let sent = git(&there, &["log", "-p", &format!("main..{branch}")]);
    assert!(
        sent.contains("only this") && !sent.contains(TAKEN_OUT),
        "{sent}"
    );
}

#[test]
fn a_branch_set_back_online_does_not_get_back_what_was_taken_away() {
    let _one = lock(&ONE);
    let (p, _, there) = online("push-set-back");
    let id = p.task("b.txt", "two\n");
    let branch = format!("task/t{id}");
    assert!(push(&p, id).starts_with("Pushed "));
    let first = git(&there, &["rev-parse", &branch]);
    p.works(id, "notes.txt", TAKEN_OUT);
    assert!(push(&p, id).starts_with("Pushed "));
    git(
        &there,
        &["update-ref", &format!("refs/heads/{branch}"), &first],
    );
    p.works(id, "notes.txt", "only this\n");
    let said = push(&p, id);
    assert!(said.contains("set back to an earlier commit"), "{said}");
    assert_eq!(git(&there, &["rev-parse", &branch]), first);
    assert!(push(&p, id).starts_with("Pushed "), "pressed again");
    assert_eq!(git(&there, &["log", "-1", "--format=%P", &branch]), first);
    let sent = git(&there, &["log", "-p", &format!("main..{branch}")]);
    assert!(
        sent.contains("only this") && !sent.contains(TAKEN_OUT),
        "{sent}"
    );
}

#[test]
fn the_message_says_the_title_and_the_item() {
    assert_eq!(
        commit_words(7, "Add a page"),
        "Add a page\n\nWorkroom item T7."
    );
    let long = "word ".repeat(30);
    let said = commit_words(7, &long);
    assert!(said.lines().next().unwrap().chars().count() <= SUBJECT_LONG);
    assert!(
        said.contains(&format!("\n\n{}\n\nWorkroom", long.trim())),
        "{said}"
    );
}

#[test]
fn the_repository_a_pull_request_opens_in_is_read_from_the_remotes_address() {
    let ssh = |host: &str| match host {
        "github.com-work" => Some("github.com".to_string()),
        "github.com" => Some("ssh.github.com".to_string()),
        host => Some(host.to_string()),
    };
    for (url, repo) in [
        ("https://github.com/o/r.git", Some("github.com/o/r")),
        ("https://pat@GitHub.com/o/r", Some("github.com/o/r")),
        ("git@github.com:o/r.git", Some("github.com/o/r")),
        ("git@github.com-work:o/r.git", Some("github.com/o/r")),
        (
            "ssh://git@ssh.github.com:443/o/r.git",
            Some("github.com/o/r"),
        ),
        (
            "https://git.example.invalid/o/r",
            Some("git.example.invalid/o/r"),
        ),
        ("https://git.example.invalid:8443/o/r", None),
        ("short:o/r", None),
        ("-oProxyCommand=x:o/r", None),
        ("https://git.example.invalid/group/o/r", None),
        ("file:///srv/o/r", None),
        ("/srv/o/r.git", None),
        ("../o/r", None),
    ] {
        assert_eq!(repo_for_gh(url, ssh).as_deref(), repo, "{url}");
    }
}
