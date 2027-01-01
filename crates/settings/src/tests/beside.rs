//! What a person wrote beside a setting, and above it, when the page or `workroom config set` changes that setting.

use super::*;

#[test]
fn a_change_keeps_what_the_person_wrote_beside_the_value_and_above_it() {
    let mut s = from(
        "# mine\n\n# the firewall\nport = 7500 # only 7500 to 7510 go through\n\n[machine]\n# the laptop\nturns   =  \"2\"   # more and it swaps\n",
    )
    .unwrap();
    s.put("port", Some("7505"));
    s.put("machine.turns", Some("3"));
    assert_eq!(
        s.doc.to_string(),
        "# mine\n\n# the firewall\nport = 7505 # only 7500 to 7510 go through\n\n[machine]\n# the laptop\nturns   =  \"3\"   # more and it swaps\n"
    );
}

#[test]
fn a_setting_written_inline_or_with_a_dotted_key_keeps_its_line_too() {
    let mut s =
        from("machine = { turns = \"2\" } # all of it\nintake.schedules = \"on\" # at night\n")
            .unwrap();
    s.put("machine.turns", Some("3"));
    s.put("intake.schedules", Some("off"));
    assert_eq!(
        s.doc.to_string(),
        "machine = { turns = \"3\" } # all of it\nintake.schedules = \"off\" # at night\n"
    );
}

#[test]
fn a_named_tables_line_keeps_its_comment_and_one_that_goes_away_takes_it_along() {
    let mut s = from(
        "[budgets.work]\nscope = \"account:claude\"\nmeasure = \"turns\" # cheap to count\nlimit = 5 # my word\nperiod = \"day\"\nwarn_at = 50 # half\n\n[machine]\nturns = \"2\" # why\n",
    )
    .unwrap();
    let mut b = s.budget_text("work").unwrap();
    (b.limit, b.warn_at) = ("9".into(), String::new());
    s.put_budget("work", Some(&b));
    s.put("machine.turns", None);
    let text = s.doc.to_string();
    assert!(text.contains("limit = 9 # my word\n"), "{text}");
    assert!(
        text.contains("measure = \"turns\" # cheap to count\n"),
        "{text}"
    );
    assert!(!text.contains("half") && !text.contains("# why"), "{text}");
}
