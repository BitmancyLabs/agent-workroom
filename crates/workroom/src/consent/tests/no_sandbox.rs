//! What "Before you start" says of agents with no sandbox, and who is asked again because of it.

use super::*;
use crate::settings::sandbox_off::SandboxOff;

fn with(when: &str, every: &str, own: &[(&str, &str)]) -> Facts {
    let own = own.iter().map(|(d, w)| (d.to_string(), w.to_string()));
    Facts {
        no_sandbox: SandboxOff::of(Some(when), Some(every), own).open(),
        ..facts()
    }
}

fn accepted(f: &Facts) -> Last {
    Last {
        action: "consent.accept".into(),
        ts: 1,
        hash: hash(f),
        version: VERSION,
        facts: f.to_json(),
    }
}

/// Whoever has the sandbox on everywhere reads the text they read before, to the letter, and is asked nothing: also
/// when only one of the two settings says off, so that nothing runs without one.
#[test]
fn nobody_who_keeps_the_sandbox_is_asked_again() {
    let old = accepted(&facts());
    assert!(old.facts.get("no_sandbox").is_none());
    for f in [
        with("never", "off", &[("/srv/game", "off")]),
        with("always", "on", &[]),
        with("always", "on", &[("/srv/game", "on")]),
    ] {
        assert_eq!(f, facts());
        assert_eq!(hash(&f), TEXT_OF_THIS_VERSION);
        let s = status_of(Some(&old), &f);
        assert_eq!(
            (&s["accepted"], &s["covered"]),
            (&json!(true), &json!(false))
        );
        assert!(text(&f).get("no_sandbox").is_none() && !render(&f).contains("no sandbox"));
    }
}

#[test]
fn turning_it_off_asks_again_and_turning_it_back_on_does_not() {
    let game = with("attended", "on", &[("/srv/game", "off")]);
    let s = status_of(Some(&accepted(&facts())), &game);
    assert_eq!(s["accepted"], false);
    assert_eq!(s["changed"], json!(["what runs with no sandbox"]));
    let last = accepted(&game);
    assert!(accepts(Some(&last), &game));
    assert!(accepts(Some(&last), &facts()), "back on: nothing to ask");
    for more in [
        with("always", "on", &[("/srv/game", "off")]),
        with(
            "attended",
            "on",
            &[("/srv/game", "off"), ("/srv/web", "off")],
        ),
        with("attended", "off", &[]),
        with("attended", "off", &[("/srv/web", "on")]),
    ] {
        assert!(!accepts(Some(&last), &more), "{more:?}");
        // The wider one, once accepted, holds for the narrower.
        assert!(accepts(Some(&accepted(&more)), &game), "{more:?}");
    }
    // One more project that keeps its sandbox is less, and one fewer is more.
    let every = accepted(&with("always", "off", &[("/srv/web", "on")]));
    let kept_two = with("always", "off", &[("/srv/web", "on"), ("/srv/game", "on")]);
    assert!(accepts(Some(&every), &kept_two));
    assert!(!accepts(Some(&every), &with("always", "off", &[])));
}

/// An acceptance whose words of it are none that Workroom writes covers nothing.
#[test]
fn an_acceptance_that_cannot_be_read_covers_no_missing_sandbox() {
    let game = with("attended", "on", &[("/srv/game", "off")]);
    for odd in [
        json!(null),
        json!(true),
        json!({"when": "always"}),
        json!({"when": "sometimes", "projects": ["/srv/game"]}),
        json!({"projects": ["/srv/game"]}),
        json!({"when": "always", "projects": "/srv/game"}),
        json!({"when": "always", "projects": ["/srv/game", 1]}),
        json!({"when": "always", "projects": ["/srv/game"], "every_project_but": []}),
    ] {
        let mut last = accepted(&facts());
        last.facts["no_sandbox"] = odd.clone();
        assert!(!accepts(Some(&last), &game), "{odd}");
    }
    let mut last = accepted(&facts());
    last.facts["no_sandbox"] = json!({"when": "always", "projects": ["/srv/game"]});
    assert!(accepts(Some(&last), &game));
}

/// The text is plain about what is given up, before anything else, and says which work it is about.
#[test]
fn the_text_says_first_what_is_given_up() {
    let f = with(
        "attended",
        "on",
        &[("/srv/game", "off"), ("/srv/web", "off")],
    );
    let t = text(&f);
    assert_eq!(t["intro"], INTRO_NO_SANDBOX);
    let said = t["no_sandbox"].to_string();
    for part in [
        "in the projects game and web",
        "What a schedule, a webhook or another agent starts there still runs in the sandbox",
        "your sign-ins and keys",
        "the files of every organization in Workroom",
        "They can connect anywhere",
        "Your approvals and rules are no wall for them",
        "change Workroom's record",
        "What follows is about agents in the sandbox",
    ] {
        assert!(said.contains(part), "{part:?} is not in {said}");
    }
    let shown = render(&f);
    let at = |part: &str| {
        shown
            .find(part)
            .unwrap_or_else(|| panic!("{part:?}: {shown}"))
    };
    assert!(at("With no sandbox") < at("Agents can"));
    let details = t["details"].to_string();
    assert!(details.contains("No sandbox in these projects (agent.sandbox)"));
    assert!(details.contains("/srv/game") && details.contains("sandbox.off"));

    let all = |own: &[(&str, &str)]| text(&with("always", "off", own))["no_sandbox"].to_string();
    assert!(all(&[]).contains("in every project, those you add later too"));
    assert!(all(&[("/srv/web", "on")]).contains("in every project but web, those"));
    assert!(all(&[]).contains("also what a schedule, a webhook or another agent starts"));
}
