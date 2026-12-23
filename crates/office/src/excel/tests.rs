use super::*;

fn typed(rows: &[&[&str]]) -> Vec<Vec<Cell>> {
    rows.iter()
        .map(|r| r.iter().map(|c| Cell::typed(c)).collect())
        .collect()
}

fn sheet(name: &str, rows: &[&[&str]]) -> Sheet {
    Sheet {
        name: name.into(),
        rows: typed(rows),
        header: true,
        formats: BTreeMap::new(),
    }
}

#[test]
fn text_typed_into_a_cell_is_what_a_person_means_by_it() {
    for (text, want) in [
        ("24", Cell::Number(24.0)),
        ("-3.50", Cell::Number(-3.5)),
        ("0.5", Cell::Number(0.5)),
        ("12.5%", Cell::Percent(0.125)),
        ("=B2 * 3", Cell::Formula("B2 * 3".into())),
        ("2026-12-24", Cell::Date(46380.0)),
        ("1900-03-01", Cell::Date(61.0)),
        ("2000-02-29", Cell::Date(36585.0)),
        ("", Cell::Empty),
    ] {
        assert_eq!(Cell::typed(text), want, "{text}");
    }
    for words in [
        "007",
        "24.",
        ".5",
        "1e5",
        "1,250",
        "€24",
        "=",
        "2026-02-30",
        "1900-02-01",
        "2026-13-01",
        "12-24-2026",
        "1234567890123456",
        "Refill",
        "+49 30 1",
    ] {
        assert_eq!(Cell::typed(words), Cell::Words(words.into()), "{words}");
    }
}

#[test]
fn a_day_reads_as_it_was_typed() {
    for day in [
        "1900-03-01",
        "1999-12-31",
        "2000-02-29",
        "2026-01-01",
        "2026-12-24",
        "2100-03-01",
        "9999-12-31",
    ] {
        let Cell::Date(n) = Cell::typed(day) else {
            panic!("{day} is a day");
        };
        assert_eq!(date(n), day);
    }
}

#[test]
fn columns_have_excels_letters() {
    for (n, name) in [(0, "A"), (25, "Z"), (26, "AA"), (701, "ZZ"), (702, "AAA")] {
        assert_eq!(letters(n), name);
        assert_eq!(column_of(name), Some(n));
        assert_eq!(column_of(&name.to_lowercase()), Some(n));
    }
    for bad in ["", "A1", "ABCD", "é"] {
        assert_eq!(column_of(bad), None, "{bad}");
    }
}

#[test]
fn a_workbook_says_what_its_formulas_come_to_and_what_to_look_at() {
    let mut budget = sheet(
        "Budget",
        &[
            &["Item", "Cost", "Share"],
            &["Ads", "120", "=B2/B$4"],
            &["Print", "€80", "=B3/B$4"],
            &["Total", "=SUM(B2:B3)", "=VLOOKUP(1,A1:B2,2)"],
        ],
    );
    budget.formats.insert(1, "0.00 \"€\"".into());
    let made = workbook(&[budget]).unwrap();
    let results: Vec<String> = made
        .results
        .iter()
        .map(|(at, got)| format!("{at}={got}"))
        .collect();
    assert_eq!(
        results,
        ["Budget!C2=1", "Budget!C3=?", "Budget!B4=120", "Budget!C4=?"]
    );
    let said = made.remarks.join("\n");
    assert_eq!(made.remarks.len(), 3, "{said}");
    for part in [
        "Budget!B3 holds \"€80\" as words",
        "Budget!C3 (=B3/B$4) was not worked out here: it counts with the words \"€80\"",
        "VLOOKUP is not known here",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
    assert!(crate::made_here(&made.bytes));
}

#[test]
fn an_amount_is_told_from_words() {
    for amount in ["€24", "1,250", "24 €", "$ 1,250.00", "12.000,50", "EUR 5 €"] {
        assert!(looks_like_an_amount(amount), "{amount}");
    }
    for words in [
        "Room 3",
        "007",
        "3 posts",
        "A, b",
        "24/12",
        "costs $5 a month",
        "v1.2",
    ] {
        assert!(!looks_like_an_amount(words), "{words}");
    }
}

#[test]
fn a_formula_reads_nothing_outside_its_workbook() {
    for (bad, why) in [
        (
            "WEBSERVICE(\"https://a.example\")",
            "reads from outside the workbook",
        ),
        ("'[Other.xlsx]S'!A1", "no sheet \"[Other.xlsx]S\""),
        ("'C:\\a\\[b.xlsx]S'!A1", "reads no other file"),
        ("Other!A1", "no sheet \"Other\""),
        ("cmd|'/c calc'!A1", "cannot be used"),
        ("1+", "something is missing"),
    ] {
        let one = sheet("S", &[&["a"], &[&format!("={bad}")]]);
        let said = workbook(&[one]).err().unwrap();
        assert!(said.contains("S!A2") && said.contains(why), "{bad}: {said}");
    }
}

#[test]
fn a_number_format_is_one_excel_takes_or_is_refused_with_why() {
    for (said, want) in [
        ("0.00", "0.00"),
        ("#,##0.00 €", "#,##0.00 \"€\""),
        (
            "#,##0.00 \"€\";[Red]-#,##0.00 \"€\"",
            "#,##0.00 \"€\";[Red]-#,##0.00 \"€\"",
        ),
        ("[$€-407] 0", "[$€-407] 0"),
        ("general", "General"),
        ("0.0%", "0.0%"),
        ("0.00E+00", "0.00E+00"),
        ("dd/mm/yyyy", "dd/mm/yyyy"),
        ("[h]:mm:ss.00", "[h]:mm:ss.00"),
        ("h:mm AM/PM", "h:mm AM/PM"),
        ("[>=1000]0.0,\"k\";0", "[>=1000]0.0,\"k\";0"),
        ("_(* #,##0_)", "_(* #,##0_)"),
        ("0 \\k\\g", "0 \\k\\g"),
        ("ss.000", "ss.000"),
        ("# ?/16", "# ?/16"),
        ("# ??/100", "# ??/100"),
        ("[=0]\"-\";0", "[=0]\"-\";0"),
        ("0.0,,\" m\"", "0.0,,\" m\""),
        ("[$-en-US]m/d/yyyy", "[$-en-US]m/d/yyyy"),
        ("General;[Red]-General", "General;[Red]-General"),
        ("[Color10]0", "[Color10]0"),
        ("h:mm a/p", "h:mm a/p"),
        ("0 5", "0 \"5\""),
        ("0\\/16", "0\\/\"1\"\"6\""),
        ("[=0]\"-\";0;@", "[=0]\"-\";0;@"),
        ("[=1]\"one day\";0", "[=1]\"one day\";0"),
        ("[>0]0;[<0]-0;\"-\"", "[>0]0;[<0]-0;\"-\""),
        (
            "[Red][<0]-0;[Blue][>0]0;0;\"n/a\"",
            "[Red][<0]-0;[Blue][>0]0;0;\"n/a\"",
        ),
        ("[>=1000]0,\"k\";0;;@", "[>=1000]0,\"k\";0;;@"),
        ("\"Total: \"General", "\"Total: \"General"),
        ("0;-0;\"-\";@", "0;-0;\"-\";@"),
        ("0;-0;;@", "0;-0;;@"),
        ("@", "@"),
        ("[$-409]d mmm yyyy", "[$-409]d mmm yyyy"),
    ] {
        assert_eq!(format_of(said).map(|f| f.0).as_deref(), Ok(want), "{said}");
    }
    for bad in [
        "",
        " ",
        "0.00 EUR",
        "0 \"kg",
        "[Pink]0",
        "[0",
        "0\\",
        "0;0;0;0;0",
        "0 dd",
        "currency",
        "0é",
        "0E+",
        "[=<=5]0",
        "[>nan]0",
        "[Red][Blue]0",
        "yyyy.00",
        "0@",
        "0\n",
        "ss.0000",
        "[>1]0;[>2]0;[>3]0",
        "0;@;0",
        "0E+0E+0",
        "[$-ZZZZ]0",
        &"\u{1f600}".repeat(79),
        // These hide what a cell holds.
        ";;;",
        "\"0.00\"",
        "0;",
        "0;\"none\"",
        "[<0]0;[=0]0;\"12 000\"",
        "[>99999]0;[<0]0;\"5\"",
        "[>0]\"5\";0",
        "\"12 000\"#,,,,,,",
        "0,,,,,,.0",
        "0*0",
        "[=0]\"-\";@",
        "[=1]\"a\";[=2]\"b\";@",
        "[<0]-0;[=0]\"-\";@",
        "[=0]\"-\"",
        "[White]0",
        "[Color+3]0",
        "General0",
        "0General",
        "GeneralGeneral",
        "0/16/2",
        "[Color2]0",
        "0 \"\nSheet B: 3 rows\"",
    ] {
        assert!(format_of(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn what_excel_would_not_open_is_refused_with_why() {
    let refused = |sheets: &[Sheet]| workbook(sheets).err().expect("refused");
    assert!(refused(&[]).contains("1 to 30 sheets"));
    for name in [
        "",
        "a/b",
        "x[1]",
        "'a'",
        &"n".repeat(32),
        &"\u{1f600}".repeat(16),
        "\u{ffff}",
        "A\u{ffff}",
    ] {
        assert!(
            refused(&[sheet(name, &[])]).contains("cannot name a sheet"),
            "{name}"
        );
    }
    assert!(refused(&[sheet("A", &[]), sheet("a", &[])]).contains("two sheets"));
    assert!(refused(&[sheet("history", &[])]).contains("History"));
    let many = format!("={}1", "S!A2+".repeat(1200));
    assert!(refused(&[sheet("S", &[&[&many]])]).contains("too long"));
    let wide = Sheet {
        rows: vec![vec![Cell::Empty; MOST_COLUMNS + 1]],
        ..sheet("W", &[])
    };
    assert!(refused(&[wide]).contains("W, row 1"));
    let long = Sheet {
        rows: vec![vec![Cell::Words("x".repeat(MOST_WORDS + 1))]],
        ..sheet("L", &[])
    };
    assert!(refused(&[long]).contains("L!A1"));
    assert!(workbook(&[sheet("Empty", &[])]).is_ok());
}

#[test]
fn a_day_keeps_its_look_and_a_columns_own_look_for_days_is_used() {
    let part = |formats: &[(usize, &str)]| {
        let mut one = sheet("S", &[&["Day", "Later"], &["2026-12-24", "=A2+30"]]);
        one.formats = formats.iter().map(|(c, f)| (*c, f.to_string())).collect();
        let sheets = [one];
        let formulas = check(&sheets).unwrap();
        let book = Book::new(&sheets, &formulas);
        let (mut looks, mut results) = (Looks::default(), Vec::new());
        page(
            0,
            &sheets[0],
            &book,
            &mut looks,
            &mut HashSet::new(),
            &mut results,
            &mut Vec::new(),
        );
        let of_days: Vec<u32> = looks.looks.iter().filter(|l| !l.1).map(|l| l.0).collect();
        (of_days, results)
    };
    let told = vec![("S!B2".to_string(), "2027-01-23".to_string())];
    assert_eq!(part(&[]), (vec![DAY], told.clone()));
    assert_eq!(part(&[(0, "0.00"), (1, "0.00")]), (vec![DAY], told.clone()));
    assert_eq!(
        part(&[(0, "dd.mm.yyyy"), (1, "dd.mm.yyyy")]),
        (vec![OWN], told)
    );
}

#[test]
fn the_last_of_several_days_and_what_gives_days_are_shown_as_days() {
    let one = sheet(
        "S",
        &[
            &["Day", "Shown"],
            &["2026-12-24", "=MAX(A2:A3)"],
            &["2026-12-31", "=MIN(A2,A3)+1"],
            &["5", "=TODAY()"],
            &["", "=A3-A2"],
            &["", "=MAX(A4:A5)"],
        ],
    );
    let sheets = [one];
    let formulas = check(&sheets).unwrap();
    let book = Book::new(&sheets, &formulas);
    let days: Vec<bool> = (1..6)
        .map(|row| book.is_day((0, row, 1), &HashSet::new()))
        .collect();
    assert_eq!(days, [true, true, true, false, false]);
    let made = workbook(&sheets).unwrap();
    assert_eq!(made.results[0].1, "2026-12-31");
    assert_eq!(made.results[1].1, "2026-12-25");
}

#[test]
fn words_that_look_like_a_coded_character_stay_as_they_are() {
    for (said, want) in [
        ("_x0041__x0042_", "_x005F_x0041__x005F_x0042_"),
        ("a_X00e9_b", "a_x005F_X00e9_b"),
        ("_x004_ _y0041_ _x00", "_x004_ _y0041_ _x00"),
        ("_\u{e9}x0041_ & _", "_\u{e9}x0041_ &amp; _"),
    ] {
        assert_eq!(words(said), want, "{said}");
    }
    // Elsewhere office programs differ in how they read them.
    let refused = |sheet: Sheet| workbook(&[sheet]).err().expect("refused");
    let mut formats = sheet("S", &[]);
    formats.formats.insert(0, "0 \"_x0041_\"".into());
    for one in [
        sheet("a_x0041_b", &[]),
        sheet("S", &[&["=\"_x0041_\""]]),
        formats,
    ] {
        assert!(refused(one).contains("_x0041_ cannot stand here"));
    }
}

#[test]
fn a_sheet_prints_as_wide_as_the_paper() {
    let printed = |cells: usize| {
        let row = vec![Cell::Words("ten letters".into()); cells];
        let sheet = Sheet {
            name: "S".into(),
            rows: vec![row],
            ..Sheet::default()
        };
        let made = workbook(&[sheet]).unwrap();
        let xml = crate::read::zip::Package::open(&made.bytes).unwrap();
        let xml = xml.part("xl/worksheets/sheet1.xml").unwrap();
        assert!(xml.contains("<sheetPr><pageSetUpPr fitToPage=\"1\"/></sheetPr><sheetViews>"));
        let at = xml.find("</sheetData><pageSetup ").unwrap();
        xml[at + 12..].to_string()
    };
    let how = |turned| {
        format!(
            "<pageSetup orientation=\"{turned}\" fitToWidth=\"1\" fitToHeight=\"0\"/></worksheet>"
        )
    };
    assert_eq!(printed(3), how("portrait"));
    assert_eq!(printed(12), how("landscape"));
}
