use super::*;

/// The body of the document made of `markdown`.
fn body(markdown: &str) -> String {
    let mut w = Writer {
        width: 9000,
        ..Writer::default()
    };
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    Parser::new_ext(markdown, options).for_each(|e| w.take(e));
    w.end_paragraph();
    w.body
}

/// Its words, a paragraph a line.
fn words(markdown: &str) -> Vec<String> {
    let body = body(markdown);
    body.split("</w:p>")
        .map(|p| {
            p.split("<w:t xml:space=\"preserve\">")
                .skip(1)
                .filter_map(|t| t.split("</w:t>").next())
                .collect::<String>()
        })
        .filter(|w| !w.is_empty())
        .collect()
}

#[test]
fn every_word_of_the_text_is_in_the_document_once() {
    let text = "# Launch\n\nThe **refill** is *here* & <b>new</b>.\nSame line.\n\n> Quoted\n\n- one\n- two\n\n  more of two\n  - deep\n\n1. first\n2. second\n\n| Day | Post |\n|:--|--:|\n| Mon | Hello<br>there |\n\n```\na = 1\n  b\n```\n\n- [x] done\n- [ ] open\n\n![A candle](c.png)";
    assert_eq!(
        words(text),
        [
            "Launch",
            "The refill is here &amp; &lt;b&gt;new&lt;/b&gt;. Same line.",
            "Quoted",
            "one",
            "two",
            "more of two",
            "deep",
            "first",
            "second",
            "Day",
            "Post",
            "Mon",
            "Hellothere",
            "a = 1  b",
            "\u{2611} done",
            "\u{2610} open",
            "[Picture: A candle]"
        ]
    );
    assert!(body("a<br>b").contains("</w:t></w:r><w:r><w:br/></w:r><w:r>"));
}

#[test]
fn headings_lists_and_tables_are_words_own() {
    assert!(body("## Plan").contains("<w:pStyle w:val=\"Heading2\"/>"));
    let list = body("- a\n  - b\n\n1. c\n\ntext\n\n4. d");
    for (level, id) in [(0, 1), (1, 1), (0, 2), (0, 3)] {
        let mark = format!("<w:ilvl w:val=\"{level}\"/><w:numId w:val=\"{id}\"/>");
        assert_eq!(list.matches(&mark).count(), 1, "{mark}");
    }
    assert!(numbering(&[1, 4]).contains("<w:startOverride w:val=\"4\"/>"));
    let table = body("- x\n\n  | A | B |\n  |---|--:|\n  | 1 | 2 |");
    assert_eq!(table.matches("<w:tr>").count(), 2);
    assert_eq!(table.matches("<w:tblHeader/>").count(), 1);
    assert_eq!(table.matches("<w:jc w:val=\"right\"/>").count(), 2);
    assert_eq!(table.matches("<w:numPr>").count(), 1);
}

#[test]
fn a_link_leads_to_the_web_or_a_mail_address_and_nowhere_else() {
    let of = |text: &str| {
        let mut w = Writer::default();
        Parser::new(text).for_each(|e| w.take(e));
        w.end_paragraph();
        (
            w.relations().matches("hyperlink").count(),
            w.body.matches("<w:hyperlink").count(),
        )
    };
    assert_eq!(
        of("[shop](https://shop.example/?a=1&b=2) <a@b.example>"),
        (2, 2)
    );
    assert_eq!(
        of("[x](file:///etc/passwd) [y](javascript:1) [z](../a.md)"),
        (0, 0)
    );
}

#[test]
fn a_deep_list_and_odd_text_still_make_a_document() {
    let deep: String = (0..30)
        .map(|n| format!("{}- {n}\n", "  ".repeat(n)))
        .collect();
    assert_eq!(words(&deep).len(), 30);
    assert!(!body(&deep).contains(&format!("<w:ilvl w:val=\"{DEEPEST}\"/>")));
    assert!(document(&deep, Page::Letter).is_ok());
    assert!(document("</b> <br", Page::A4).is_ok());
    assert!(document(" \n", Page::A4).is_err());
    assert!(document(&"x".repeat(MOST_TEXT + 1), Page::A4).is_err());
}

#[test]
fn a_comment_is_left_out_and_lines_of_html_stay_apart() {
    let text = "a\n\n<!-- one\nhidden\n-->\n\n<div>\nshown\n</div>\n\nb <!-- not --> c";
    let said = words(text).join("|");
    assert!(
        !said.contains("hidden") && !said.contains("not") && !said.contains("--"),
        "{said}"
    );
    assert!(said.contains("&lt;div&gt; shown &lt;/div&gt;"), "{said}");
}

#[test]
fn a_table_wider_than_words_own_limit_is_refused() {
    let table = |n: usize| format!("{}\n{}\n", "|a".repeat(n), "|-".repeat(n));
    assert!(document(&table(63), Page::A4).is_ok());
    assert!(document(&table(64), Page::A4).unwrap_err().contains("63"));
}
