use super::*;

mod covers;
mod no_sandbox;
mod text;

/// The hash of `facts()`'s text. A change to it is a change of what people accepted, so it changes only with VERSION.
/// Once it did not: agents can do less since (their commands and tool programs lost the network), and an acceptance
/// of the text before covers that, so nobody was asked again. Why is at [`VERSION`]; that the older acceptances hold,
/// and what still asks them again, is tested in `covers.rs`.
const TEXT_OF_THIS_VERSION: &str =
    "ca114d07f46ad19c00fdb35f2cf7d44b24481d9c3f363ffe1af1cbdb8f6afcdf";

fn facts() -> Facts {
    Facts {
        kind: AgentKind::Claude,
        program: "/usr/local/bin/claude".into(),
        args: None,
        network: vec!["api.anthropic.com:443".into()],
        data: "/srv/workroom".into(),
        tools: vec![],
        commands_egress: vec![],
        extra_ro: vec![],
        sign_in: Some("/srv/me/.claude/.credentials.json".into()),
        sign_in_none: false,
        rules: rules_facts(&Rules::default()),
        projects: vec![],
        choices: vec![],
        chosen: BTreeMap::new(),
        new_work: None,
        mcp: vec![],
        mcp_users: BTreeMap::new(),
        each_project: BTreeMap::new(),
        intake: vec![],
        searches: None,
        no_sandbox: None,
        names: BTreeMap::new(),
    }
}

fn scratch(name: &str) -> testdir::TestDir {
    testdir::TestDir::new("workroom-consent", name)
}

/// The last word is the last of them in the record, whichever kinds came before, and a record with bytes in it that
/// are not text is no ground to start an agent on: the damaged line could be the withdrawal.
#[test]
fn the_last_of_several_words_counts_and_a_record_that_is_not_text_accepts_nothing() {
    let home = scratch("last-word");
    let f = facts();
    let file = crate::paths::record_file(&home);
    let version = VERSION.to_string();
    accept_here(&home, &f, &version, "terminal").unwrap();
    append(&home, "consent.withdraw", json!({"version": VERSION})).unwrap();
    assert_eq!(
        last_word(&file).unwrap().unwrap().action,
        "consent.withdraw"
    );
    accept_here(&home, &f, &version, "page").unwrap();
    let last = last_word(&file).unwrap().unwrap();
    assert_eq!(
        (last.action.as_str(), last.version),
        ("consent.accept", VERSION)
    );
    assert!(
        is_accepted(&file, &f).unwrap(),
        "accepted again after the withdrawal"
    );

    // A withdrawal whose line was damaged: one byte of it is no text any more.
    append(&home, "consent.withdraw", json!({"version": VERSION})).unwrap();
    assert!(!is_accepted(&file, &f).unwrap());
    let mut bytes = std::fs::read(&file).unwrap();
    let at = bytes.len() - 3;
    bytes[at] = 0xff;
    std::fs::write(&file, &bytes).unwrap();
    assert!(std::fs::read_to_string(&file).is_err());
    let said = is_accepted(&file, &f).unwrap_err();
    assert!(said.contains("the record cannot be read"), "{said}");
    assert!(status(&file, &f).is_err());
}

#[test]
fn accepting_withdrawing_and_a_change_are_read_back_from_the_record() {
    let home = scratch("record");
    let f = facts();
    let file = crate::paths::record_file(&home);
    assert!(
        !is_accepted(&file, &f).unwrap(),
        "nothing accepted on a new record"
    );
    assert!(
        accept_here(&home, &f, "0", "terminal").is_err(),
        "only the current version"
    );
    accept_here(&home, &f, &VERSION.to_string(), "terminal").unwrap();
    assert!(is_accepted(&file, &f).unwrap());
    let mut wider = f.clone();
    wider.network.push("example.com:443".into());
    assert!(
        !is_accepted(&file, &wider).unwrap(),
        "a wider network asks again"
    );
    let s = status(&file, &wider).unwrap();
    assert_eq!(s["changed"], json!(["where an agent can connect"]));
    append(&home, "consent.withdraw", json!({"version": VERSION})).unwrap();
    assert!(!is_accepted(&file, &f).unwrap(), "withdrawn");
    assert_eq!(status(&file, &f).unwrap()["withdrawn"], true);
    // The record still checks out after both, and holds both.
    let anchors = store::Store::open_read_only(&crate::paths::db_file(&home))
        .unwrap()
        .anchors()
        .unwrap();
    let r = ledger::report::verify(&file, Some(&anchors)).unwrap();
    assert!(r.ok && r.entries == 2, "{:?}", r.problems);
    let _ = std::fs::remove_dir_all(home);
}
