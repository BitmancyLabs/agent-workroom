# seconds: 20
# fits: crates/workroom/src/engine/own_words/look.py crates/workroom/tests/own_words_samples.py
"""The reader of a quick check made from a person's own sentences (engine/own_words/look.py), run as Workroom runs it: what
it says of texts and of spreadsheets, which files it reads and which it refuses in words, and what it shows before the
person is asked. Workroom's own part around it is in crates/workroom/tests/flow_own_words.py."""
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "crates/workroom/tests"))
import own_words_samples as samples  # noqa: E402


class Folder:
    """A project's folder with the check in it."""

    def __init__(self, top, files, rules):
        self.top = pathlib.Path(top)
        samples.lay_out(self.top, files)
        samples.lay_out(self.top / "quick-check", {"look.py": samples.LOOK.read_bytes(), "rules.py": rules})

    def run(self, *args, changed=None, removed=()):
        env = {"PATH": os.environ["PATH"]}
        for name, files in (("CHANGED", changed), ("REMOVED", removed)):
            if changed is not None:
                at = self.top.parent / f"{name}-list"
                at.write_bytes(b"".join(f.encode() + b"\0" for f in files))
                env[f"WORKROOM_{name}_FILES"] = str(at)
        ran = subprocess.run([sys.executable, "quick-check/look.py", *args], cwd=self.top, env=env, capture_output=True, text=True, timeout=60)
        return ran.returncode, ran.stdout + ran.stderr

    def tried(self, before):
        """What `--show` says with `before` run in the reader first, such as shorter times."""
        code = f"import sys, json; sys.path.insert(0, 'quick-check'); import look; {before}\nprint(json.dumps(json.loads(look.show())))"
        ran = subprocess.run([sys.executable, "-c", code], cwd=self.top, capture_output=True, text=True, timeout=300)
        assert ran.returncode == 0, ran.stderr
        *more, rows = ran.stdout.splitlines()
        return json.loads(rows), more

    def shown(self, **given):
        code, said = self.run("--show", **given)
        assert code == 0 and said.startswith("SHOWN "), said
        return {row["sentence"]: row for row in json.loads(said[6:])}


class OwnWords(unittest.TestCase):
    def folder(self, files, rules):
        held = tempfile.TemporaryDirectory()
        self.addCleanup(held.cleanup)
        return Folder(pathlib.Path(held.name) / "work", files, rules)

    def texts(self, **more):
        return self.folder({**samples.TEXTS, **more}, samples.TEXT_RULES)

    def sheets(self, **more):
        return self.folder({**samples.SHEETS, **more}, samples.SHEET_RULES)

    def test_texts_are_told_of_by_file_and_line(self):
        f = self.texts()
        code, said = f.run("--all")
        self.assertEqual(code, 0, said)
        self.assertIn("I looked at 4 files.", said)
        self.assertIn("I did not look at logo.png: a picture.", said)
        samples.lay_out(f.top, {"offer.md": "# The offer\n\nWe guarantee it: northwind tea.\n\n[Gone](old%20page.md#x)\n",
                                "letter.docx": samples.word_file(["Dear reader,", "Our tea is world-class."], footer="NorthWind Tea")})
        code, said = f.run(changed=["offer.md", "letter.docx", "quick-check/rules.py"])
        self.assertEqual(code, 1)
        for line in ("offer.md, line 3: says “guarantee”, a word you never want.",
                     "offer.md, line 3: writes the product as “northwind tea”; it should be “Northwind Tea”.",
                     "offer.md, line 5: links to “old%20page.md#x”, and there is no such page.",
                     "letter.docx, paragraph 2: says “world-class”, a word you never want.",
                     "letter.docx, footer, paragraph 1: writes the product as “NorthWind Tea”; it should be “Northwind Tea”.",
                     "I looked at 2 files."):
            self.assertIn(line, said.splitlines())

    def test_a_removed_page_is_missed_where_an_unchanged_one_links_to_it(self):
        f = self.texts(**{"index.md": samples.TEXTS["index.md"] + "\nA cheap word that was there before.\n"})
        (f.top / "pages/story.md").unlink()
        code, said = f.run(changed=[], removed=["pages/story.md"])
        self.assertEqual(code, 1)
        self.assertIn("index.md, line 5: links to “pages/story.md”, and there is no such page.", said)
        # The other rules keep to what changed.
        self.assertNotIn("cheap", said)

    def test_tables_are_told_of_by_sheet_and_cell(self):
        f = self.sheets()
        code, said = f.run("--all")
        self.assertEqual(code, 0, said)
        samples.lay_out(f.top, {
            "january.csv": "Item;Amount;Date\r\nPaper;1.250,50;05/01/2026\r\nInk;;19/01/2026\r\nTotal;1.350,00;\r\n",
            "spring.xlsx": samples.excel_file({"March": [["Item", "Amount", "Date"], ["Rent", 800, ("us", 46082)], ["Total", ("sum", "SUM(B2:B2)", "801"), None]]})})
        code, said = f.run(changed=["january.csv", "spring.xlsx"])
        self.assertEqual(code, 1)
        for line in ("january.csv, cell B4: the total says 1.350,00, but its rows add up to 1,250.50.",
                     "january.csv, cell B3: the amount of “Ink” is empty.",
                     "spring.xlsx, sheet March, cell B3: the total says 801, but its rows add up to 800.00.",
                     "spring.xlsx, sheet March, cell C2: the date 2026-03-01 is not shown as day/month/year."):
            self.assertIn(line, said.splitlines())

    def test_a_sum_no_program_worked_out_is_added_up_and_any_other_formula_is_said(self):
        def book(formula, value=None, left_out=False):
            rows = [["Item", "Amount"], ["Rent", 800], ["Power", 0.1], ["Water", 0.2], ["Total", ("sum", formula, value)]]
            return samples.excel_file({"May": rows}, left_out)
        f = self.sheets()
        for formula in ("SUM(B2:B4)", "SUM($B$2:$B$3, B4)", "B2+B3+B4", "SUM(B2:B4)+0-0"):
            for file in (book(formula), book(formula, "0", True)):
                samples.lay_out(f.top, {"new.xlsx": file})
                code, said = f.run(changed=["new.xlsx"])
                self.assertEqual(code, 0, formula + said)
                self.assertIn("I looked at 1 file.", said)
        # The sum leaves a row out.
        samples.lay_out(f.top, {"new.xlsx": book("SUM(B2:B3)")})
        code, said = f.run(changed=["new.xlsx"])
        self.assertEqual(code, 1)
        self.assertIn("new.xlsx, sheet May, cell B5: the total says 800.1, but its rows add up to 800.30.", said)
        # One it does not work out, one that leads back to itself, and a result of 0 that is none.
        for file in (book("ROUND(SUM(B2:B4),2)"), book("SUM(B2:B5)"), book("B2*1.2", "0", True)):
            samples.lay_out(f.top, {"new.xlsx": file})
            code, said = f.run(changed=["new.xlsx"])
            self.assertEqual(code, 0, said)
            self.assertIn("I did not look at new.xlsx: it has formulas whose results are not saved in it (sheet May, cell B5). Open it in Excel and save it", said)
            self.assertIn("I looked at 0 files.", said)

    def test_an_export_with_lines_above_its_table_is_read_by_its_titles(self):
        f = self.sheets()
        wrong = "the total says 1.400,00, but its rows add up to 1,350.00."
        table = "Paper;1.250,50;05/01/2026\nInk;99,50;19/01/2026\nTotal;1.400,00;\n"
        for top, cell in [("Item;Amount;Date\n", "B4"), ("Statement for January, 2026\nItem;Amount;Date\n", "B5"), ("\n\nItem;Amount;Date\n", "B6"),
                          ("Item;Amount, EUR;Date\n", "B4"), ("sep=;\nItem;Amount (net, EUR);Date\n", "B5"), ("Statement;January\n\nItem;Amount;Date\n", "B6")]:
            samples.lay_out(f.top, {"bank.csv": top + table})
            code, said = f.run(changed=["bank.csv"])
            self.assertEqual(code, 1, top + said)
            self.assertIn(f"bank.csv, cell {cell}: {wrong}", said.splitlines(), top)
        quoted = 'Shop report, all branches\n\nItem,"Amount, EUR",Date\nPaper,"1,250.50",05/01/2026\nInk,99.50,19/01/2026\nTotal,"1,400.00",\n'
        samples.lay_out(f.top, {"shop.csv": quoted})
        self.assertIn("shop.csv, cell B6: the total says 1,400.00, but its rows add up to 1,350.00.", f.run(changed=["shop.csv"])[1])

    def test_a_table_that_is_not_clear_is_said_and_never_passes_in_silence(self):
        f = self.sheets()
        for text, why in [
            ("Item,Amount (net, EUR),Date\nPaper,10,05/01/2026\nInk,5,19/01/2026\nTotal,99,\n", "row 1 has more cells than most others"),
            ("Item,Amount,Date\nPaper,1250,50,05/01/2026\nInk,99,50,19/01/2026\n", "its rows have more cells than its titles"),
            ("Amount\n12,50\n13,10\n", "its commas may be those of its numbers"),
        ]:
            samples.lay_out(f.top, {"bank.csv": text})
            code, said = f.run(changed=["bank.csv"])
            self.assertEqual(code, 0, said)
            self.assertIn(f"I did not look at bank.csv: I cannot tell for sure where its columns begin and end ({why}).", said)
            self.assertIn("I looked at 0 files.", said)
        # A column with another name: the sentences about it are named.
        samples.lay_out(f.top, {"bank.csv": "Item,Betrag,Date\nPaper,10,05/01/2026\nTotal,99,\n", "two.csv": "Item,Amount net,Amount gross\nPaper,10,12\nTotal,9,9\n"})
        code, said = f.run(changed=["bank.csv", "two.csv"])
        self.assertEqual(code, 0, said)
        for line in ("I did not check “Every table's total is the sum of its rows” in bank.csv: there is no column titled “amount”.",
                     "I did not check “No amount is empty” in bank.csv: there is no column titled “amount”.",
                     # No sentence was checked in this one, so it is not one it looked at.
                     "I did not look at two.csv: more than one column could be “amount”; there is no column titled “date”.",
                     "I looked at 1 file."):
            self.assertIn(line, said.splitlines())
        # And no example that a rule does not look at is shown as one it lets through.
        f = self.folder({**samples.SHEETS, "other.csv": "Item,Betrag\nPaper,1\n"}, samples.SHEET_RULES.replace('"example": "january.csv", "mistake": {"at": "cell B3"', '"example": "other.csv", "mistake": {"at": "cell B2"'))
        self.assertIn("it does not look at other.csv", f.shown()["No amount is empty"].get("problem", ""))

    def test_a_line_above_the_table_is_never_taken_for_its_titles(self):
        f = self.sheets()
        table = [["Item", "Amount", "Date"], ["Rent", 800, "01/02/2026"], ["Ink", None, "19/02/2026"], ["Total", 800, None]]
        csv = "Item;Amount;Date\nRent;800;01/02/2026\nInk;;19/02/2026\nTotal;800;\n"
        # Known for what they are: they have a number or a date, or fewer cells than the titles.
        for n, (top, cells) in enumerate([("Amount due;1.350,00;EUR\n", ["Amount due", 1350, "EUR"]), ("Date:;28/02/2026;\n", ["Date:", "28/02/2026"]),
                                          ("Date range;February;\n", ["Date range", "February"]), ("Amount due;see below;\n", ["Amount due", "see below"]),
                                          ("Date range;1 Feb 2026 to 28 Feb 2026;x\n", ["Date range", "1 Feb 2026 to 28 Feb 2026", "x"])]):
            samples.lay_out(f.top, {"bank.csv": top + csv, "bank.xlsx": samples.excel_file({"May": [cells, *table]})})
            code, said = f.run(changed=["bank.csv", "bank.xlsx"])
            self.assertEqual(said.splitlines(), ["bank.csv, cell B4: the amount of “Ink” is empty.", "bank.xlsx, sheet May, cell B4: the amount of “Ink” is empty.",
                                                 "", "I looked at 2 files.", *said.splitlines()[4:]], top)
            self.assertNotIn("did not", said, top)
        # As wide as the titles and in words too: which of the two holds them is not clear, whether a sentence's word is in both or not.
        unclear = "it is not clear which of its lines holds the titles of its columns"
        for top in (["Amount due", "see below", "in euros"], ["Amount", "see below", "in euros", "thank you"]):
            samples.lay_out(f.top, {"bank.xlsx": samples.excel_file({"May": [top, *table]})})
            code, said = f.run(changed=["bank.xlsx"])
            self.assertEqual(code, 0, said)
            self.assertIn(f"I did not look at bank.xlsx: sheet May: {unclear}.", said.splitlines())
            self.assertIn("I looked at 0 files.", said)
        for rows in ([["Amount due", "see below"], ["Item", "Betrag"], ["Ink", 5]], [["Amount due", "see below"], ["Account", 123], ["Item", "Betrag"], ["Ink", 5]],
                     [["Date", "February"], ["Date of issue", "Betrag"], ["Ink", 5]],
                     # Two tables below each other.
                     [["Item", "Amount"], ["Ink", 5], ["Total", 9], ["Name", "Shop", "Amount"], ["Paper", "Bo", 5]]):
            samples.lay_out(f.top, {"bank.xlsx": samples.excel_file({"May": rows})})
            code, said = f.run(changed=["bank.xlsx"])
            self.assertEqual(code, 0, said)
            self.assertIn("I looked at 0 files.", said)
            self.assertIn("I did not look at bank.xlsx: sheet May: ", said)
            self.assertIn(unclear, said)
        # What is no trouble: a title that is not there, a column with nothing in it, words in the place of an amount, and years as titles.
        for rows, cell in (([[None, "Amount", "Note"], ["Rent", 5, None], ["Ink", None, None], ["Total", 5, None]], "B3"),
                           ([["Item", "Amount (EUR)", "Kind"], ["Ink", None, "Office"], ["Rent", 5, "Home"], ["Tea", "none yet", "Home"], ["Total", 5]], "B2"),
                           ([["Item", "2025", "2026", "Amount"], ["Ink", 1, 2, None], ["Total", 1, 2, 0]], "D2")):
            samples.lay_out(f.top, {"bank.xlsx": samples.excel_file({"May": rows})})
            self.assertIn(f"bank.xlsx, sheet May, cell {cell}: the amount of “Ink” is empty.", f.run(changed=["bank.xlsx"])[1].splitlines())

    def test_a_total_by_any_name_is_checked_or_the_table_is_named(self):
        f = self.sheets()
        for name in ("Total", "TOTAL:", "Total (EUR)", "Grand total", "Summe", "Total EUR"):
            samples.lay_out(f.top, {"bank.csv": f"Item;Amount\nPaper;10\nInk;5\n{name};99\n"})
            code, said = f.run(changed=["bank.csv"])
            self.assertEqual(code, 1, name + said)
            self.assertIn("bank.csv, cell B4: the total says 99, but its rows add up to 15.00.", said.splitlines(), name)
        # One it does not know, and none at all: by file, and never as looked at for the sentence about totals.
        samples.lay_out(f.top, {"a.csv": "Item;Amount\nPaper;10\nAltogether;99\n", "b.csv": "Item;Amount\nPaper;10\nInk;5\n"})
        code, said = f.run(changed=["a.csv", "b.csv"])
        self.assertEqual(code, 0, said)
        self.assertIn("I did not check “Every table's total is the sum of its rows” in a.csv, b.csv: it has no total I know (I know “Total”, “Grand total”, “Summe”).", said.splitlines())
        # A project with that sentence alone has then looked at neither.
        only = samples.SHEET_RULES + "SENTENCES = SENTENCES[:1]\n"
        f = self.folder({**samples.SHEETS, "a.csv": "Item;Amount\nPaper;10\nAltogether;99\n"}, only)
        said = f.run(changed=["a.csv"])[1]
        self.assertIn("I looked at 0 files.", said)
        self.assertIn("I did not look at a.csv: it has no total I know", said)
        # Nor is such a table shown as an example it lets through.
        f = self.folder({**samples.SHEETS, "a.csv": "Item;Amount\nPaper;10\nAltogether;10\n"}, only.replace('"example": "spring.xlsx"', '"example": "a.csv"'))
        self.assertIn("it does not look at a.csv", f.shown()[samples.SHEET_SENTENCES[0]].get("problem", ""))

    def test_a_column_that_is_not_there_is_said_once_for_all_files(self):
        table = [["Item", "Amount"], ["Rent", 1], ["Total", 1]]
        f = self.sheets(**{"a.csv": "Item;Amount\nInk;5\nTotal;5\n", "b.xlsx": samples.excel_file({"May": table, "June": table})})
        said = f.run(changed=["a.csv", "b.xlsx"])[1]
        self.assertEqual([line for line in said.splitlines() if "“date”" in line],
                         ["I did not check “All dates are written as day/month/year” in a.csv, b.xlsx (sheet May, sheet June): there is no column titled “date”."])

    def test_a_word_files_hyphens_links_and_tables_are_looked_at(self):
        link = lambda n, words: f'<w:p><w:hyperlink r:id="r{n}"><w:r><w:t>{words}</w:t></w:r></w:hyperlink></w:p>'
        field = '<w:p><w:r><w:instrText>HYPERLINK "lost.md"</w:instrText></w:r><w:r><w:t>Lost</w:t></w:r></w:p>'
        file = samples.word_file(["<w:p><w:r><w:t>Our tea is world</w:t><w:noBreakHyphen/><w:t>class.</w:t></w:r></w:p>", "It is world\u2011class.",
                                  link(1, "the offer"), link(2, "our story"), link(3, "elsewhere"), field, link(4, "my disk"),
                                  samples.word_table(["Price", "A cheap tin"])],
                                 links=["offer.md", "gone.md", "https://example.com/x", "file:///C:/me/x.docx"])
        code, said = self.texts(**{"letter.docx": file}).run(changed=["letter.docx"])
        self.assertEqual(code, 1)
        never = "says “world-class”, a word you never want."
        for line in (f"letter.docx, paragraph 1: {never}", f"letter.docx, paragraph 2: {never}", "letter.docx, paragraph 9: says “cheap”, a word you never want.",
                     "letter.docx, paragraph 4, link 1: links to “gone.md”, and there is no such page.",
                     "letter.docx, paragraph 6, link 1: links to “lost.md”, and there is no such page.",
                     "letter.docx, paragraph 7, link 1: links to “file:///C:/me/x.docx”, and there is no such page."):
            self.assertIn(line, said.splitlines())
        self.assertNotIn("offer.md”", said)
        self.assertNotIn("example.com", said)
        rows = (["Item", "Amount"], ["Rent", "800"], ["Power", "20"], ["Total", "810"])
        f = self.sheets(**{"bill.docx": samples.word_file(["The bill", samples.word_table(*rows)])})
        code, said = f.run(changed=["bill.docx"])
        self.assertIn("bill.docx, table 1, row 4, column 2: the total says 810, but its rows add up to 820.00.", said.splitlines())
        # Cells joined downwards: its columns are not sure, and that is said.
        samples.lay_out(f.top, {"bill.docx": samples.word_file([samples.word_table(rows[0], [("down", "Rent"), "800"], [None, "20"], rows[3])])})
        self.assertIn("In bill.docx, table 1 has cells joined over several rows: I read its words, not its columns.", f.run(changed=["bill.docx"])[1])

    def test_a_markdown_files_tables_and_links_are_looked_at(self):
        table = "# Bill\n\n| Item | Amount |\n|:--|--:|\n| Rent | 800 |\n| Power | 20 |\n| **Total** | **810** |\n"
        f = self.sheets(**{"bill.md": table})
        self.assertIn("bill.md, line 7, column 2: the total says 810, but its rows add up to 820.00.", f.run(changed=["bill.md"])[1])
        samples.lay_out(f.top, {"bill.md": "<table><tr><td>Total</td></tr></table>\n"})
        self.assertIn("In bill.md, it has a table written as HTML", f.run(changed=["bill.md"])[1])
        page = "[a](gone(1).md) [b](<gone two.md> \"x\") ![c](gone.png)\n[d]: gone-three.md\n<a href=\"gone-four.md\">e</a>\n`[f](code.md)`\n```\n[g](code.md)\n```\n[h](../../etc/passwd)\n"
        said = self.texts(**{"page.md": page}).run(changed=["page.md"])[1]
        for n, to in ((1, "gone(1).md"), (1, "gone two.md"), (1, "gone.png"), (2, "gone-three.md"), (3, "gone-four.md"), (8, "../../etc/passwd")):
            self.assertIn(f"page.md, line {n}: links to “{to}”, and there is no such page.", said.splitlines())
        self.assertNotIn("code.md", said)

    def test_one_damaged_file_is_named_and_the_others_are_looked_at(self):
        good = samples.excel_file({"May": [["Item", "Amount"], ["Rent", 1], ["Total", 2]]})
        at = good.index(b"xl/worksheets/sheet1.xml") + len("xl/worksheets/sheet1.xml")
        f = self.sheets(**{"a.xlsx": good[:at] + b"\xff" * 12 + good[at + 12:], "b.xlsx": good[:200], "c.xlsx": good})
        code, said = f.run(changed=["a.xlsx", "b.xlsx", "c.xlsx"])
        self.assertEqual(code, 1, said)
        for line in ("I did not look at a.xlsx: it is not an Excel file, or it is damaged.",
                     "I did not look at b.xlsx: it is not an Excel file, or it is damaged.",
                     "c.xlsx, sheet May, cell B3: the total says 2, but its rows add up to 1.00."):
            self.assertIn(line, said.splitlines())

    def test_other_kinds_of_file_are_refused_in_words(self):
        f = self.texts(**{"a.pdf": b"%PDF", "old.doc": b"x", "broken.docx": b"not a zip", "locked.xlsx": b"\xd0\xcf\x11\xe0rest", "notes": b"x",
                          "b.txt": b"a\0b", "win.txt": "Grüße".encode("cp1252"), "c.key": b"x", "half.docx": samples.packed({"a.xml": "<a/>"})})
        (f.top / "link.md").symlink_to("offer.md")
        code, said = f.run("--all")
        self.assertEqual(code, 0, said)
        for line in ("I did not look at a.pdf: a PDF.", "I did not look at old.doc: an old Word file: save it as .docx.",
                     "I did not look at broken.docx: it is not a Word file, or it is damaged.",
                     "I did not look at half.docx: it is not a Word file, or it is damaged.",
                     "I did not look at locked.xlsx: it is locked with a password, or an old Excel file under a new name.",
                     "I did not look at b.txt: it is not text, whatever its name says.", "I did not look at link.md: it is a link to another file.",
                     "I did not look at notes: its name does not say what kind of file it is.", "I did not look at c.key: a kind of file I do not read (.key).",
                     "I read plain text (.txt), Markdown (.md), CSV (.csv), Word (.docx) and Excel (.xlsx)."):
            self.assertIn(line, said.splitlines())
        self.assertIn("I looked at 5 files.", said)

    def test_what_cannot_be_checked_is_said_each_time(self):
        _, said = self.texts().run(changed=["offer.md"])
        self.assertIn("Not checked here: “It sounds friendly” (a program cannot judge it).", said)
        self.assertIn("Not checked here: “Links to other websites still work” (it needs the internet, which a check does not have).", said)

    def test_the_example_and_the_mistake_are_really_tried(self):
        rows = self.texts().shown()
        self.assertEqual(list(rows), samples.TEXT_SENTENCES)
        self.assertFalse([r for r in rows.values() if "problem" in r])
        name = rows["Every page names the product Northwind Tea, written just so"]
        self.assertEqual((name["example"], name["was"], name["says"]), ("letter.docx", "Northwind Tea is back this spring.",
                         "letter.docx, paragraph 2: writes the product as “NorthWind tea”; it should be “Northwind Tea”."))
        self.assertEqual([r["needs"] for r in rows.values() if not r["can"]], ["judge", "internet"])
        rows = self.sheets().shown()
        self.assertFalse([r for r in rows.values() if "problem" in r])
        # One amount is made up, and it is the total that is told of.
        self.assertEqual(rows["Every table's total is the sum of its rows"]["says"],
                         "spring.xlsx, sheet March, cell B5: the total says 800.3, but its rows add up to 900.30.")

    def test_a_check_that_does_not_work_is_never_shown_as_one_that_does(self):
        first = samples.TEXT_SENTENCES[0]
        entry = '"example": "offer.md",\n     "mistake": {"at": "line 3", "becomes": "Three cheap tins of Northwind Tea."}'
        for new, why in [
            (entry.replace("cheap", "good"), "it does not catch its made-up mistake (offer.md, line 3)"),
            (entry.replace("Three cheap tins of Northwind Tea.", "Three tins of Northwind Tea for the price of two."), "changes nothing"),
            (entry.replace("line 3", "line 99"), "offer.md has no line 99"),
            (entry.replace("offer.md", "bad.md"), "it finds something in bad.md"),
            (entry.replace("offer.md", "mine.md"), "mine.md is not a file the person had before this task"),
            (entry.replace("offer.md", "gone.md"), "there is no file gone.md"),
            (entry.replace("offer.md", ""),"no example is named, though it finds nothing wrong in"),
            (entry.replace("offer.md", "logo.png"), "a picture"),
            ('"example": "offer.md"', "offer.md has no "),
        ]:
            f = self.folder({**samples.TEXTS, "bad.md": "cheap", "mine.md": "a\n\nb"}, samples.TEXT_RULES.replace(entry, new))
            row = f.shown(changed=["mine.md"])[first]
            self.assertIn(why, row.get("problem", ""), new)
            self.assertNotIn("says", row)

    def test_the_files_are_described_for_an_agent_that_can_open_none_of_them(self):
        f = self.sheets(**{"letter.docx": samples.TEXTS["letter.docx"], "logo.png": b"x", "bad.xlsx": b"x"})
        (f.top / "quick-check/rules.py").unlink()  # there are no rules yet when an agent is told of the files
        code, said = f.run("--describe")
        self.assertEqual(code, 0, said)
        for line in ("sheet March: 5 filled rows, 3 columns, titles at sheet March, cell A1: Item, Amount, Date", "sheet March, cell A2: Rent | 800 | 2026-03-01 [dd/mm/yyyy]",
                     "sheet March, cell A5: Total | 800.3 |", "sheet April: the same titles, and names in its last row, as sheet March of spring.xlsx",
                     "4 filled rows, 3 columns, titles at cell A1: Item, Amount, Date", "footer, paragraph 1: Northwind Tea, Harbour Street 4",
                     "bad.xlsx: the check cannot read it: it is not an Excel file, or it is damaged", "Of a kind the check never reads: 1, such as logo.png."):
            self.assertIn(line, [one.strip() for one in said.splitlines()])
        self.assertFalse((f.top / "quick-check/__pycache__").exists())

    def test_many_files_are_described_in_short_and_the_rest_is_counted(self):
        wide = samples.excel_file({"May": [[f"Column {n} " + "x" * 60 for n in range(26)]] + [["é" * 90] * 26 for _ in range(9)]})
        f = self.folder({**{f"d{n % 7}/f{n}.md": f"# T{n}\n\nword\n" for n in range(900)}, "wide.xlsx": wide, "z/spring.xlsx": samples.SHEETS["spring.xlsx"]}, "")
        _, said = f.run("--describe")
        self.assertLess(len(said.encode()), 12001)
        lines = said.splitlines()
        # What no tool of the agent's opens is first, and each folder is there.
        self.assertLess(lines.index("z/spring.xlsx:"), lines.index("d0/f0.md:"))
        self.assertTrue(all(any(line.startswith(f"d{n}/") for line in lines) for n in range(7)))
        told = sum(line.endswith(":") and not line.startswith(" ") for line in lines)
        self.assertIn(f"Left out here, for want of room or time: {902 - told} more files ({902 - told} .md), such as ", said)

    def test_one_odd_table_spoils_nothing_of_what_is_told(self):
        number = lambda n: [[None, None, None]] * n + [[r, r * 2, r * 3] for r in range(1, 9)]
        pairs = [[None] * 4] * 4 + [["Item", "Amount", "Item", "Amount"]] + [["Ink", 5, "Tea", 7]] * 4
        f = self.sheets(**{"a/numbers.xlsx": samples.excel_file({"N": number(3)}), "b/pairs.xlsx": samples.excel_file({"P": pairs}),
                           "c/late.xlsx": samples.excel_file({"L": [[None]] * 69 + [["Item", "Amount"], ["Ink", 5], ["Total", 5]]}),
                           "d/lines.csv": "\n\n\n\n\n1;2;3\n4;5;6\n7;8;9\n", "e/note.md": "# A note\n"})
        code, said = f.run("--describe")
        self.assertEqual(code, 0, said)
        lines = [line.strip() for line in said.splitlines()]
        for line in ("sheet N, cell A4: 1 | 2 | 3", "sheet P, cell A5: Item | Amount | Item | Amount", "sheet L, cell A70: Item | Amount", "cell A6: 1 | 2 | 3",
                     "line 1: # A note", "sheet March, cell A5: Total | 800.3 |"):
            self.assertIn(line, lines)
        # Whatever else may be odd in one file, only that one is not told of.
        code = "import sys; sys.path.insert(0, 'quick-check'); import look; old = look.table_said\ndef odd(t):\n    if t.name == 'N': raise ValueError('odd')\n    return old(t)\nlook.table_said = odd; look.describe()"
        said = subprocess.run([sys.executable, "-c", code], cwd=f.top, capture_output=True, text=True, timeout=60).stdout
        self.assertIn("a/numbers.xlsx: what it holds could not be told in short", said.splitlines())
        self.assertIn("b/pairs.xlsx:", said.splitlines())

    def test_a_file_there_is_no_room_for_hides_none_after_it(self):
        chinese = samples.excel_file({"长": [["标题" * 30 + str(n) for n in range(14)]] + [["很长的文字" * 20] * 14 for _ in range(20)]})
        f = self.sheets(**{"a-first.xlsx": chinese})
        _, said = f.run("--describe")
        self.assertIn("a-first.xlsx:", said.splitlines())  # cut short, it has room
        self.assertIn("spring.xlsx:", said.splitlines())
        # One that has none however short it is told: a few hundred links, sheets and lines of its own.
        f = self.sheets(**{"a-first.xlsx": chinese})
        code = "import sys; sys.path.insert(0, 'quick-check'); import look; old = look.file_said\nlook.file_said = lambda name, *more: ['x' * 200] * 90 if name == 'a-first.xlsx' else old(name, *more)\nlook.describe()"
        said = subprocess.run([sys.executable, "-c", code], cwd=f.top, capture_output=True, text=True, timeout=60).stdout
        self.assertIn("spring.xlsx:", said.splitlines())
        self.assertIn("january.csv:", said.splitlines())
        self.assertIn("Left out here, for want of room or time: 1 more files (1 .xlsx), such as a-first.xlsx.", said)

    # A workbook of many rows, and rules for it: `work` is what each does with every row.
    def big(self, work, rows=5000, sentences=1):
        rules = f"""def rule(file):
    for t in file.tables:
        titles, c = t.find("Amount") or (0, 0)
        for row in range(titles + 1, t.height + 1) if c else ():
            {work}
            if not t.text(row, c).strip():
                yield t.place(row, c), "is empty"
SENTENCES = [{{"sentence": f"S{{n}}", "rule": rule, "example": "big.xlsx", "mistake": {{"at": "sheet D, cell B9", "becomes": ""}}}} for n in range({sentences})]
"""
        table = [["Item", "Amount", "A", "B", "C", "D"]] + [[f"name {r}", r, 1, 2, 3, 4] for r in range(rows)]
        return self.folder({"big.xlsx": samples.excel_file({"D": table}), "small.csv": "Item;Amount\nInk;5\n"}, rules)

    def test_a_big_file_is_read_once_for_all_sentences_and_its_size_is_not_counted_for_each_row(self):
        rows, counts = self.big("pass", sentences=12).tried("""
reads, runs, scans = [], [], []
read, found_by, size = look.read, look.found_by, look.Table.size
look.read = lambda name: reads.append(name) or read(name)
look.found_by = lambda entry, file: runs.append(file.name) or found_by(entry, file)
class Counted(dict):
    def __iter__(self): scans.append(1); return dict.__iter__(self)
table = look.Table.__init__
def made(self, name, cells, where=None): table(self, name, Counted(cells), where)
look.Table.__init__ = made
import atexit; show = look.show
def counted():
    said = show(); print(json.dumps([sorted(reads), runs.count('big.xlsx'), len(scans)])); return said
look.show = counted""")
        self.assertEqual([r.get("problem") for r in rows], [None] * 12)
        reads, runs, scans = json.loads(counts[0])
        self.assertEqual(reads, ["big.xlsx", "small.csv"])
        self.assertEqual(runs, 24)  # each sentence on the file as it is, and with its mistake
        self.assertLess(scans, 100)

    def test_a_file_that_is_too_big_is_told_from_a_rule_that_never_ends(self):
        quick = "look.allowed = lambda file: 0.4; look.SHORT = 0.4"
        busy = "sum(range(20000))"
        row = self.big(busy).tried(quick)[0][0]
        self.assertEqual((row["problem"], row["slow"]), ("big.xlsx is too big to try it on (30,006 filled cells and lines)", True))
        self.assertNotIn("fault", row)
        # One that never ends does not end on a short part of the file, nor on a small file; a rule that takes every exception is no way out.
        for endless in ("while True: pass", "while row > 1:\n                try: t.text(row, c)\n                except Exception: pass"):
            row = self.big(endless).tried(quick)[0][0]
            self.assertIn("its rule does not come to an end at ", row["problem"])
            self.assertIn("did not come to its end", row["fault"])
            self.assertNotIn("slow", row)
        # And one that hangs far down in a big file is known by how quick it is on a part of it.
        rows, _ = self.big("while row == 4000: pass").tried("look.allowed = lambda file: 4; look.SECONDS = look.WHOLE = 250")
        self.assertIn("does not come to an end at big.xlsx", rows[0]["problem"])

    def test_when_the_time_is_up_no_rule_is_blamed(self):
        # The rules sleep, so that the time is up and not the work they may do. Until the file is read there is time enough,
        # also on a busy computer: then the reader's clock is put to half a second before the end.
        def up_after(name):
            return f"""
import time, types
ahead, read = [0], look.read
def read_then(name):
    file = read(name)
    if name == {name!r}:
        ahead[0] = look.STARTED + look.WHOLE - 0.5 - time.monotonic()
    return file
look.read, look.SECONDS = read_then, look.WHOLE
look.time = types.SimpleNamespace(monotonic=lambda: time.monotonic() + ahead[0], process_time=time.process_time)"""
        row = self.big("__import__('time').sleep(99)", sentences=2).tried(up_after("big.xlsx"))[0]
        self.assertEqual([r["slow"] for r in row], [True, True])
        self.assertIn("big.xlsx is so big that the time was up before this was tried", row[1]["problem"])
        row = self.folder({"small.csv": "Item;Amount\nInk;5\n"}, "import time\ndef r(f):\n    time.sleep(99)\n    return []\nSENTENCES = [{'sentence': 'S', 'rule': r, 'example': 'small.csv', 'mistake': {'at': 'cell B2', 'becomes': ''}}]\n").tried(up_after("small.csv"))[0][0]
        self.assertEqual((row["slow"], row["problem"]), (True, "the time was up before this was tried: this computer is very busy"))
        f = self.folder(samples.TEXTS, "while True: pass\n")
        code = "import sys; sys.path.insert(0, 'quick-check'); import look; look.WHOLE = 0.5; look.show()"
        ran = subprocess.run([sys.executable, "-c", code], cwd=f.top, capture_output=True, text=True, timeout=60)
        self.assertIn("rules.py does not come to an end when it is read", ran.stderr)

    def test_a_sum_in_each_row_of_a_big_table_is_worked_out_from_its_row(self):
        table = [["Item", "Net", "Tax", "Amount"]] + [[f"n{r}", 1, 2, ("sum", f"SUM(B{r}:C{r})", None)] for r in range(2, 3002)] + [["Total", None, None, ("sum", "SUM(D2:D3001)", None)]]
        f = self.sheets(**{"new.xlsx": samples.excel_file({"May": table})})
        code, said = f.run(changed=["new.xlsx"])
        self.assertEqual(code, 0, said)
        self.assertIn("I looked at 1 file.", said)

    def test_what_a_rule_finds_in_the_persons_own_files_is_shown_and_is_no_problem(self):
        files = {**samples.SHEETS, "old.csv": "Item;Amount;Date\nInk;5;01/02/2026\nTotal;9;\n", "a.csv": "Item;Betrag\nInk;5\n"}
        row = self.folder(files, samples.SHEET_RULES).shown()[samples.SHEET_SENTENCES[0]]
        self.assertNotIn("problem", row)
        self.assertEqual((row["finds"], row["found"]), (1, ["old.csv, cell B3: the total says 9, but its rows add up to 5.00."]))
        self.assertEqual((row["misses"], row["missed"], row["left"]), (1, ["a.csv: there is no column titled “amount”"], 0))
        # The file the task wrote itself is none of the person's.
        self.assertEqual(self.folder(files, samples.SHEET_RULES).shown(changed=["old.csv"])[samples.SHEET_SENTENCES[0]]["finds"], 0)

    def test_what_is_shown_stays_short_enough_to_be_kept(self):
        rules = "def r(f):\n    for p, t in f.lines:\n        yield p, '漢' * 900\n\n\nSENTENCES = [{'sentence': f'{n} ' + 'é' * 290, 'rule': r, 'example': '', 'mistake': {'in': 'a.txt', 'at': 'line 1', 'becomes': 'b'}} for n in range(12)]\n"
        code, said = self.folder({"a.txt": "a\nb\nc\nd\n"}, rules).run("--show")
        self.assertEqual(code, 0)
        self.assertLess(len(said.encode()), 32 * 1024)
        self.assertEqual([r["finds"] for r in json.loads(said[6:])], [5] * 12)

    def test_a_rule_that_breaks_off_is_a_problem_with_the_line_for_the_agent(self):
        broken = "for m in NOWHERE.finditer(text):"
        row = self.folder(samples.TEXTS, samples.TEXT_RULES.replace("for m in NEVER.finditer(text):", broken)).shown()[samples.TEXT_SENTENCES[0]]
        line = samples.TEXT_RULES.replace("for m in NEVER.finditer(text):", broken).splitlines().index(f"        {broken}") + 1
        self.assertEqual(row["problem"], "its rule stops with a fault of its own at offer.md")
        self.assertIn("NameError", row["fault"])
        self.assertIn(f"(rules.py, line {line})", row["fault"])
        # In a file that is neither the example nor the mistake's, too.
        only = samples.TEXT_RULES.replace("    for place, text in file.lines:\n        for m in NEVER", "    assert 'Welcome' not in file.lines[0][1]\n    for place, text in file.lines:\n        for m in NEVER")
        row = self.folder(samples.TEXTS, only).shown()[samples.TEXT_SENTENCES[0]]
        self.assertEqual(row["problem"], "its rule stops with a fault of its own at index.md")
        self.assertNotIn("says", row)

    def test_a_folder_where_every_file_has_it_wrong_needs_no_example(self):
        rules = samples.TEXT_RULES.replace('"example": "offer.md",\n     "mistake": {', '"example": "",\n     "mistake": {"in": "bad.md", ').replace('"at": "line 3"', '"at": "line 1"')
        rows = self.folder({"bad.md": "it is a guarantee"}, rules).shown()
        row = rows[samples.TEXT_SENTENCES[0]]
        self.assertEqual((row["example"], row["says"]), ("", "bad.md, line 1: says “cheap”, a word you never want."))

    def test_a_fault_in_a_rule_is_said_and_finds_no_nothing(self):
        f = self.folder(samples.TEXTS, samples.TEXT_RULES.replace("for m in NEVER.finditer(text):", "for m in NOWHERE.finditer(text):"))
        code, said = f.run(changed=["offer.md"])
        self.assertEqual(code, 1)
        self.assertIn(f"offer.md: I could not check “{samples.TEXT_SENTENCES[0]}” here, because the check itself has a fault (NameError", said)
        code, said = self.folder(samples.TEXTS, "SENTENCES = [").run(changed=["offer.md"])
        self.assertEqual(code, 1)
        self.assertIn("I could not look: the check itself has a fault (SyntaxError", said)

    def test_numbers_are_read_as_people_write_them(self):
        f = self.texts()
        say = "import sys; sys.path.insert(0, 'quick-check'); from look import number; print([str(number(x)) for x in sys.argv[1:]])"
        given = {"1,234.50": "1234.50", "1.234,50": "1234.50", "€ 12": "12", "(5)": "-5", "12-": "-12", "-3.5": "-3.5", "1,234": "1234", "1.234": "1.234",
                 "1.234.567": "1234567", "12,5": "12.5", "1 234,50": "1234.50", "31.03.2026": "None", "2026-03-31": "None", "05/01/2026": "None", "n/a": "None", "": "None",
                 "800,-": "800.00", "1.250,–": "1250.00", "-800,-": "-800.00", "800.--": "800.00"}
        ran = subprocess.run([sys.executable, "-c", say, *given], cwd=f.top, capture_output=True, text=True, timeout=60)
        self.assertEqual(ran.stdout.strip(), str(list(given.values())), ran.stderr)


if __name__ == "__main__":
    unittest.main()
