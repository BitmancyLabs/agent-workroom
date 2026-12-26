//! Whose sign-in GitHub is asked with, with the stand-in for GitHub of `finish_pull_tests.rs` and a git that has a sign-in
//! of its own for the repository.
// fits: engine/pull_key.rs engine/pull_host.rs tests/fake_gh_pulls.py

use super::super::finish_pull::tests::{git, online, Online};
use super::*;

const GITS_OWN: &str = "what-git-signs-in-with";

/// GitHub lets only the holder of `key` change something there, and git signs in with `has`.
fn keys(o: &Online, key: &str, has: &str) {
    std::fs::write(o.p.dir.join("key"), key).unwrap();
    let says = format!("!f() {{ echo username=pat; echo password={has}; }}; f");
    git(&o.folder(), &["config", "credential.helper", &says]);
}

fn set(o: &Online, body: Value) -> R<Value> {
    o.p.e.set_finish_by(o.p.project, &body)
}

fn refused(o: &Online, body: Value) -> String {
    let no = set(o, body).unwrap_err();
    assert_eq!(no.status, 409);
    assert_eq!(o.p.e.finish_by(o.p.project).unwrap()["online"], false);
    no.text
}

/// Who asked GitHub since the last time, each kind once.
fn asked(o: &Online) -> Vec<String> {
    let at = o.p.dir.join("keys");
    let said = std::fs::read_to_string(&at).unwrap_or_default();
    let _ = std::fs::remove_file(at);
    let mut kinds: Vec<String> = said.lines().map(str::to_string).collect();
    kinds.sort();
    kinds.dedup();
    kinds
}

/// Every file under a folder that holds these words.
fn holds(dir: &Path, words: &str, found: &mut Vec<PathBuf>) {
    for at in std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()) {
        if at.is_dir() && !at.is_symlink() {
            holds(&at, words, found);
        } else if std::fs::read(&at)
            .is_ok_and(|b| b.windows(words.len()).any(|w| w == words.as_bytes()))
        {
            found.push(at);
        }
    }
}

#[test]
fn ghs_own_sign_in_is_used_where_it_may() {
    let o = online("pk-own");
    keys(&o, "", GITS_OWN);
    // Asked for what cannot be made: nothing is there after it.
    let on = set(&o, json!({"online": true, "rules": true})).unwrap();
    assert_eq!(on["finish_key"], "");
    assert!(o.pulls().is_empty());
}

#[test]
fn where_ghs_own_may_not_the_one_git_uses_there_does_it_all_and_is_written_down_nowhere() {
    let o = online("pk-gits");
    keys(&o, GITS_OWN, GITS_OWN);
    let on = set(&o, json!({"online": true, "rules": true})).unwrap();
    assert_eq!(on["finish_key"], "git");
    assert!(o.pulls().is_empty());
    assert_eq!(
        asked(&o),
        ["git changes", "git looks", "own changes", "own looks"]
    );
    // From here on it is the only one: to send, to have GitHub merge, to look and to take back.
    let (a, b) = (o.p.task("a.txt", "two\n"), o.p.task("b.txt", "two\n"));
    o.finish(a);
    let n = o.row(a)["number"].as_i64().unwrap();
    o.there(&["say", &n.to_string(), "mergeStateStatus", "BLOCKED"]);
    o.look();
    o.there(&["met", &n.to_string()]);
    o.look();
    assert_eq!(o.p.e.standing_word(a), "finished");
    o.finish(b);
    o.p.e.pull_take_back(b).unwrap();
    assert_eq!(o.pulls()[1]["state"], "CLOSED");
    // Turned off, what is online is still followed with it.
    let off = set(&o, json!({"online": false})).unwrap();
    assert_eq!(
        (&off["finish_by"], &off["finish_key"]),
        (&json!(""), &json!("git"))
    );
    assert_eq!(asked(&o), ["git changes", "git looks"]);
    // Only git's own settings and the stand-in have it: not the database, a record, a log or anything beside them.
    let mut found = Vec::new();
    holds(&o.p.dir, GITS_OWN, &mut found);
    found.sort();
    assert_eq!(found, [o.p.dir.join("key"), o.folder().join(".git/config")]);
}

#[test]
fn git_is_asked_too_where_gh_is_not_signed_in() {
    let o = online("pk-none");
    std::fs::write(o.p.dir.join("none"), "").unwrap();
    assert!(refused(&o, json!({"online": true})).contains("gh auth login"));
    keys(&o, GITS_OWN, GITS_OWN);
    let on = set(&o, json!({"online": true})).unwrap();
    assert_eq!(on["finish_key"], "git");
}

#[test]
fn where_neither_may_the_setting_stays_off_and_says_what_is_missing() {
    let o = online("pk-neither");
    keys(&o, "somebody-elses", GITS_OWN);
    let why = refused(&o, json!({"online": true}));
    assert!(why.contains("may not open pull requests in acme/widget"));
    assert!(why.contains("Nor may the sign-in git uses"));
    assert!(!why.contains(GITS_OWN));
    // Git has none, and nobody is asked for one.
    git(&o.folder(), &["config", "--unset", "credential.helper"]);
    let why = refused(&o, json!({"online": true}));
    assert!(why.contains("Git has no other sign-in"));
    // One it may open them with, but not have them merged.
    std::fs::remove_file(o.p.dir.join("key")).unwrap();
    let down = "gh: Resource not accessible (HTTP 403)\tgit/refs";
    std::fs::write(o.p.dir.join("down"), down).unwrap();
    assert!(refused(&o, json!({"online": true, "rules": true})).contains("have GitHub merge work"));
    set(&o, json!({"online": true})).unwrap();
    // Asked again once GitHub is to merge: what was enough before is not.
    let no = set(&o, json!({"online": true, "rules": true})).unwrap_err();
    assert!(no.text.contains("have GitHub merge work"));
    std::fs::remove_file(o.p.dir.join("down")).unwrap();
    set(&o, json!({"online": true, "rules": true})).unwrap();
}

#[test]
fn a_moment_without_github_changes_no_sign_in() {
    let o = online("pk-moment");
    keys(&o, GITS_OWN, GITS_OWN);
    for words in [
        "error connecting to api.github.com",
        "gh: API rate limit exceeded (HTTP 403)",
        "gh: Bad gateway (HTTP 502)",
    ] {
        std::fs::write(o.p.dir.join("down"), format!("{words}\t/pulls")).unwrap();
        assert!(refused(&o, json!({"online": true})).contains("could not be asked"));
    }
    assert!(asked(&o).iter().all(|a| a.starts_with("own")));
}

#[test]
fn gits_is_given_for_this_repository_at_github_and_no_other() {
    let repo = Repo {
        owner: "acme".into(),
        name: "widget".into(),
        key: Key::Own,
    };
    for (url, is) in [
        ("https://github.com/acme/widget.git", true),
        ("https://github.com/Acme/Widget", true),
        ("https://pat:word@github.com/acme/widget.git", true),
        ("http://github.com/acme/widget.git", false),
        ("git@github.com:acme/widget.git", false),
        ("ssh://git@github.com/acme/widget.git", false),
        ("https://github.com:8443/acme/widget.git", false),
        ("https://github.com/acme/other.git", false),
        ("https://github.com@example.com/acme/widget.git", false),
        ("https://example.com#@github.com/acme/widget.git", false),
        ("https://example.com?@github.com/acme/widget.git", false),
        (r"https://example.com\@github.com/acme/widget.git", false),
        ("https://github.com/acme/widget.git\npassword=x", false),
    ] {
        assert_eq!(is_address_of(url, &repo), is, "{url}");
    }
    let o = online("pk-other");
    keys(&o, GITS_OWN, GITS_OWN);
    let key = Key::Gits("origin".into());
    let ask = |name: &str| {
        let repo = Repo {
            name: name.into(),
            key: key.clone(),
            ..repo.clone()
        };
        o.p.e.pull_sign_in(&o.folder(), &repo)
    };
    assert_eq!(ask("widget").unwrap().as_deref(), Some(GITS_OWN));
    assert!(ask("other").unwrap_err().contains("no sign-in"));
}

#[test]
fn a_program_that_says_its_sign_in_has_it_taken_out() {
    let o = online("pk-said");
    let run = |end: &str| {
        let body = format!("echo \"with $GH_TOKEN\"; echo \"and $GH_TOKEN\" >&2; exit {end}");
        let args = ["-c", body.as_str()];
        o.p.e
            .ci_run_with(&o.folder(), "sh", &args, 1000, Some(GITS_OWN))
    };
    assert_eq!(run("0").unwrap(), "with [a key was here]\n");
    let why = run("1").unwrap_err();
    assert!(!why.contains(GITS_OWN) && why.contains("and [a key was here]"));
}

#[test]
fn what_git_says_is_read_only_whole() {
    let all = b"protocol=https\nhost=github.com\nusername=pat\npassword=abc\n";
    assert_eq!(in_answer(all).as_deref(), Some("abc"));
    assert_eq!(in_answer(&all[..all.len() - 2]), None);
    assert_eq!(in_answer(b"password=\n"), None);
    assert_eq!(in_answer(b"password=a b\n"), None);
}
