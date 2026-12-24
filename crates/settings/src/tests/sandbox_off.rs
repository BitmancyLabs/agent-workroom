//! What may run with no sandbox: the switch, the choice, the organizations' limit, and what of it was accepted before.

use super::*;
use crate::sandbox_off::{
    Began,
    Began::{ByItself, Person},
    Held, Open, Projects,
    Runs::{self, Open as RunsOpen, Sandboxed},
    SandboxOff, When, AGENT_SANDBOX, SANDBOX_OFF,
};

fn off(computer: &str, every: &str, own: &[(&str, &str)]) -> SandboxOff {
    let own = own.iter().map(|(d, w)| (d.to_string(), w.to_string()));
    SandboxOff::of(Some(computer), Some(every), own)
}

#[test]
fn nothing_runs_without_a_sandbox_unless_both_the_computer_and_the_project_say_so() {
    let nobody = SandboxOff::default();
    assert_eq!(nobody, SandboxOff::of(None, None, []));
    for began in [Person, ByItself] {
        assert_eq!(nobody.answer("/p", began), Sandboxed);
        // The switch alone changes nothing: a project has to ask for it.
        assert_eq!(off("always", "on", &[]).answer("/p", began), Sandboxed);
        // The project alone changes nothing either, and it is said why.
        let asked = off("never", "on", &[("/p", "off")]);
        assert_eq!(asked.answer("/p", began), Runs::Held(Held::Computer));
        assert_eq!(asked.answer("/other", began), Sandboxed);
    }
    let one = off("always", "on", &[("/p", "off")]);
    assert_eq!(one.answer("/p", ByItself), RunsOpen);
    assert_eq!(one.answer("/other", Person), Sandboxed);
    // A project keeps its sandbox where every other one has none.
    let every = off("always", "off", &[("/kept", "on")]);
    assert_eq!(every.answer("/p", Person), RunsOpen);
    assert_eq!(every.answer("/kept", Person), Sandboxed);
}

#[test]
fn work_that_begins_by_itself_keeps_the_sandbox_unless_that_is_allowed_apart() {
    let mine = off("attended", "off", &[]);
    assert_eq!(mine.answer("/p", Person), RunsOpen);
    assert_eq!(mine.answer("/p", ByItself), Runs::Held(Held::Unattended));
}

#[test]
fn a_word_that_is_none_of_them_keeps_the_sandbox() {
    for word in ["", "on", "off", "Always", "always ", "yes"] {
        assert_eq!(When::of(Some(word)), When::Never, "{word:?}");
        assert_eq!(off(word, "off", &[]).open(), None, "{word:?}");
    }
    for word in ["", "Off", "off ", "never", "no"] {
        let odd = off("always", word, &[("/p", word)]);
        assert_eq!(odd.answer("/p", Person), Sandboxed, "{word:?}");
        assert_eq!(odd.open(), None, "{word:?}");
    }
    for (i, word) in When::WORDS.into_iter().enumerate() {
        assert_eq!(When::of(Some(word)).word(), word);
        assert_eq!(When::of(Some(word)) as usize, i);
    }
}

#[test]
fn an_organization_only_makes_it_stricter_and_for_every_project() {
    let all = off("always", "off", &[]);
    assert_eq!(all.clone().held_to(When::Always), all);
    let none = all.clone().held_to(When::Never);
    for began in [Person, ByItself] {
        assert_eq!(none.answer("/any", began), Runs::Held(Held::Organization));
    }
    assert_eq!(none.open(), None);
    let some = all.held_to(When::Attended);
    assert_eq!(some.answer("/any", Person), RunsOpen);
    assert_eq!(
        some.answer("/any", ByItself),
        Runs::Held(Held::Organization)
    );
    // The loosest word of an organization opens nothing.
    let closed = off("never", "off", &[]).held_to(When::Always);
    assert_eq!(closed.answer("/any", Person), Runs::Held(Held::Computer));
    // Where the sandbox stays on, the reason names no organization.
    assert!(Held::Organization
        .why()
        .contains("an organization on this computer"));
}

/// What is said to be open, and what the one answer lets through, are the same.
#[test]
fn what_is_said_to_be_open_is_what_the_answer_lets_through() {
    let dirs = ["/a", "/b", "/c"];
    let in_open = |open: &Option<Open>, dir: &str, began| {
        open.as_ref().is_some_and(|o| {
            let there = match &o.projects {
                Projects::Only(some) => some.iter().any(|d| d == dir),
                Projects::AllBut(kept) => !kept.iter().any(|d| d == dir),
            };
            there && (began == Person || o.when == When::Always)
        })
    };
    let mut all = Vec::new();
    for computer in When::WORDS {
        for every in ["on", "off"] {
            for own in [&[][..], &[("/a", "off")], &[("/a", "on"), ("/b", "off")]] {
                for org in [When::Never, When::Attended, When::Always] {
                    all.push(off(computer, every, own).held_to(org));
                }
            }
        }
    }
    let runs = |s: &SandboxOff| -> Vec<bool> {
        dirs.iter()
            .flat_map(|d| [Person, ByItself].map(|b| s.answer(d, b) == RunsOpen))
            .collect()
    };
    for now in &all {
        let open = now.open();
        for dir in dirs {
            for began in [Person, ByItself] {
                let said = in_open(&open, dir, began);
                assert_eq!(now.answer(dir, began) == RunsOpen, said, "{now:?} {dir}");
            }
        }
        // `within` is right about each pair: no more runs with no sandbox now than then. (A project added later is
        // `/c`, which no setting names.)
        for then in &all {
            let (Some(now_open), Some(then_open)) = (&open, then.open()) else {
                continue;
            };
            let no_more = runs(now).iter().zip(runs(then)).all(|(n, t)| !n || t);
            assert_eq!(now_open.within(&then_open), no_more, "{now:?} in {then:?}");
        }
    }
}

/// The settings file takes the choice, and only its own words.
#[test]
fn the_settings_file_takes_the_choice() {
    assert_eq!(from("").unwrap().sandbox_off(), SandboxOff::default());
    let game =
        from("[sandbox]\noff = \"attended\"\n[projects.\"/srv/game\"]\nagent.sandbox = \"off\"\n")
            .unwrap()
            .sandbox_off();
    assert_eq!(game.answer("/srv/game", Began::Person), Runs::Open);
    assert_eq!(
        game.answer("/srv/game", Began::ByItself),
        Runs::Held(Held::Unattended)
    );
    assert_eq!(game.answer("/srv/web", Began::Person), Runs::Sandboxed);
    // Either word alone turns nothing off.
    for alone in [
        "[sandbox]\noff = \"always\"\n",
        "[agent]\nsandbox = \"off\"\n",
    ] {
        assert_eq!(from(alone).unwrap().sandbox_off().open(), None, "{alone}");
    }
    // The switch is the computer's: a project has none of its own.
    let why = from("[projects.\"/srv/game\"]\nsandbox.off = \"always\"\n").unwrap_err();
    assert!(why.contains("not a setting a project can have"), "{why}");
    let words = |key| match setting(key).unwrap().shape {
        Shape::Word(words) => words,
        other => panic!("{other:?}"),
    };
    assert_eq!(words(SANDBOX_OFF), When::WORDS);
    assert_eq!(words(AGENT_SANDBOX), ["on", "off"]);
}
