"""Two small folders of work that is not code, and the rules an agent writes for a person's sentences about each: what the
tests of a quick check made from a person's own sentences share (tests/checks/test_own_words.py, flow_own_words.py)."""
import base64, io, json, pathlib, zipfile
from xml.sax.saxutils import escape

LOOK = pathlib.Path(__file__).resolve().parents[1] / "src/engine/own_words/look.py"
MAIN = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
RELS = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
WORD = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"


def packed(parts):
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for name, text in parts.items():
            z.writestr(name, '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n' + text)
    return out.getvalue()


def links_part(links):
    return '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">' + "".join(
        f'<Relationship Id="r{n}" Type="{RELS}/hyperlink" Target="{escape(to)}" TargetMode="External"/>' for n, to in enumerate(links, 1)) + "</Relationships>"


def word_table(*rows):
    """A table in a Word file: rows of texts. A cell ("down", text) begins one joined over rows, None goes on with it."""
    def cell(v):
        joined = '<w:vMerge w:val="restart"/>' if isinstance(v, tuple) else "<w:vMerge/>" if v is None else ""
        return f"<w:tc><w:tcPr>{joined}</w:tcPr><w:p><w:r><w:t>{escape(v[1] if isinstance(v, tuple) else v or '')}</w:t></w:r></w:p></w:tc>"
    return "<w:tbl>" + "".join(f"<w:tr>{''.join(map(cell, row))}</w:tr>" for row in rows) + "</w:tbl>"


def word_file(paragraphs, footer="", links=()):
    """A Word file: each paragraph in two runs, as Word itself cuts a sentence up. One that begins with "<w:" is taken as
    it is; `links` are where the links in it lead, named r1, r2 and so on."""
    p = lambda t: t if t.startswith("<w:") else f'<w:p><w:r><w:t xml:space="preserve">{escape(t[:4])}</w:t></w:r><w:r><w:t xml:space="preserve">{escape(t[4:])}</w:t></w:r></w:p>'
    parts = {"word/_rels/document.xml.rels": links_part(links), "word/document.xml": f'<w:document xmlns:w="{WORD}" xmlns:r="{RELS}"><w:body>{"".join(map(p, paragraphs))}</w:body></w:document>'}
    if footer:
        parts["word/footer1.xml"] = f'<w:ftr xmlns:w="{WORD}">{p(footer)}</w:ftr>'
    return packed(parts)


def excel_file(sheets, left_out=False):
    """An Excel file from {sheet: rows}. A cell is a text, a number, ("day", serial) for a date shown as day/month/year,
    ("us", serial) for one shown as month-day-year, ("sum", formula, value) for a formula, or None. Texts are shared, as
    Excel saves them. A sum with the value None was never worked out by a program. `left_out`: the file says that Excel is
    to work everything out, as those that programs write do."""
    texts, pages = [], {}
    for n, rows in enumerate(sheets.values(), 1):
        out = ""
        for r, row in enumerate(rows, 1):
            cells = ""
            for c, v in enumerate(row):
                at = f'r="{chr(65 + c)}{r}"'
                if isinstance(v, str):
                    texts.append(v)
                    cells += f'<c {at} t="s"><v>{len(texts) - 1}</v></c>'
                elif isinstance(v, tuple) and v[0] == "sum":
                    cells += f"<c {at}><f>{v[1]}</f>" + (f"<v>{v[2]}</v>" if v[2] is not None else "") + "</c>"
                elif isinstance(v, tuple):
                    cells += f'<c {at} s="{1 if v[0] == "day" else 2}"><v>{v[1]}</v></c>'
                elif v is not None:
                    cells += f"<c {at}><v>{v!r}</v></c>"
            out += f'<row r="{r}">{cells}</row>'
        pages[f"xl/worksheets/sheet{n}.xml"] = f'<worksheet xmlns="{MAIN}"><sheetData>{out}</sheetData></worksheet>'
    calc = '<calcPr calcId="1" fullCalcOnLoad="1"/>' if left_out else ""
    names = "".join(f'<sheet name="{escape(s)}" sheetId="{n}" r:id="rId{n}"/>' for n, s in enumerate(sheets, 1))
    links = "".join(f'<Relationship Id="rId{n}" Type="{RELS}/worksheet" Target="worksheets/sheet{n}.xml"/>' for n in range(1, len(sheets) + 1))
    return packed({
        "xl/workbook.xml": f'<workbook xmlns="{MAIN}" xmlns:r="{RELS}"><sheets>{names}</sheets>{calc}</workbook>',
        "xl/_rels/workbook.xml.rels": f'<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{links}</Relationships>',
        "xl/sharedStrings.xml": f'<sst xmlns="{MAIN}">' + "".join(f"<si><t>{escape(t)}</t></si>" for t in texts) + "</sst>",
        "xl/styles.xml": f'<styleSheet xmlns="{MAIN}"><numFmts count="1"><numFmt numFmtId="164" formatCode="dd/mm/yyyy"/></numFmts>'
                         '<cellXfs count="3"><xf numFmtId="0"/><xf numFmtId="164"/><xf numFmtId="14"/></cellXfs></styleSheet>',
        **pages,
    })


# ---------------------------------------------------------------- a marketing person's texts

TEXTS = {
    "index.md": "# Welcome\n\nMeet Northwind Tea, picked by hand.\n\nRead [the offer](offer.md) or [our story](pages/story.md).\n",
    "offer.md": "# The offer\n\nThree tins of Northwind Tea for the price of two.\n\nBack to [the start](index.md), or [write to us](mailto:tea@example.com).\n",
    "pages/story.md": "# Our story\n\nNorthwind Tea began in a kitchen.\n\nSee [the offer](../offer.md) and [tea on Wikipedia](https://en.wikipedia.org/wiki/Tea).\n",
    "letter.docx": word_file(["Dear reader,", "Northwind Tea is back this spring."], footer="Northwind Tea, Harbour Street 4"),
    "logo.png": b"\x89PNG\r\n\x1a\n\0",
}
TEXT_SENTENCES = [
    "The words cheap, guarantee and world-class are never used",
    "Every page names the product Northwind Tea, written just so",
    "No link leads to a page that is not there",
    "It sounds friendly",
    "Links to other websites still work",
]
TEXT_RULES = '''import re
from look import there

NEVER = re.compile(r"\\b(cheap|guarantee|world-class)", re.I)
NAME = re.compile(r"north\\s*-?wind\\s*tea", re.I)


def words(file):
    for place, text in file.lines:
        for m in NEVER.finditer(text):
            yield place, f"says “{m[0]}”, a word you never want."


def name(file):
    for place, text in file.lines:
        for m in NAME.finditer(text):
            if m[0] != "Northwind Tea":
                yield place, f"writes the product as “{m[0]}”; it should be “Northwind Tea”."


def links(file):
    for place, link in file.links:
        if not there(file, link):
            yield place, f"links to “{link}”, and there is no such page."


SENTENCES = [
    {"sentence": "The words cheap, guarantee and world-class are never used", "rule": words, "example": "offer.md",
     "mistake": {"at": "line 3", "becomes": "Three cheap tins of Northwind Tea."}},
    {"sentence": "Every page names the product Northwind Tea, written just so", "rule": name, "example": "letter.docx",
     "mistake": {"at": "paragraph 2", "becomes": "NorthWind tea is back this spring."}},
    {"sentence": "No link leads to a page that is not there", "rule": links, "example": "index.md", "everywhere": True,
     "mistake": {"at": "line 5", "becomes": "Read [the offer](offers.md)."}},
    {"sentence": "It sounds friendly", "cannot": "judge", "why": "What sounds friendly is for a reader to say."},
    {"sentence": "Links to other websites still work", "cannot": "internet", "why": "Only the internet can say whether a page elsewhere is still there."},
]
'''

# ---------------------------------------------------------------- a finance person's spreadsheets

SHEETS = {
    "january.csv": "Item,Amount,Date\nPaper,\"1,250.50\",05/01/2026\nInk,99.50,19/01/2026\nTotal,\"1,350.00\",\n",
    "spring.xlsx": excel_file({
        "March": [["Item", "Amount", "Date"], ["Rent", 800, ("day", 46082)], ["Power", 0.1, ("day", 46090)], ["Water", 0.2, ("day", 46091)],
                  ["Total", ("sum", "SUM(B2:B4)", "800.30000000000007"), None]],
        "April": [["Item", "Amount", "Date"], ["Rent", 800, ("day", 46113)], ["Total", ("sum", "SUM(B2:B2)", "800"), None]],
    }),
}
SHEET_SENTENCES = [
    "Every table's total is the sum of its rows",
    "No amount is empty",
    "All dates are written as day/month/year",
    "The amounts look plausible",
]
SHEET_RULES = '''import re
from look import number


TOTALS = ("Total", "Grand total", "Summe")  # what these files call their totals


def totals(file):
    for table in file.tables:
        titles, amount = table.find("Amount") or (0, 0)
        if not amount:
            continue
        ends = table.total_rows(titles, *TOTALS)
        adds_up = sum(number(table.text(row, amount)) or 0 for row in range(titles + 1, table.height + 1) if row not in ends)
        for row in ends:
            says = number(table.text(row, amount))
            if says is None or abs(says - adds_up) >= 0.005:
                yield table.place(row, amount), f"the total says {table.text(row, amount) or 'nothing'}, but its rows add up to {adds_up:,.2f}."


def empty(file):
    for table in file.tables:
        titles, amount = table.find("Amount") or (0, 0)
        for row in range(titles + 1, table.height + 1) if amount else ():
            if table.text(row, 1).strip() and not table.text(row, amount).strip():
                yield table.place(row, amount), f"the amount of “{table.text(row, 1)}” is empty."


def dates(file):
    for table in file.tables:
        titles, day = table.find("Date") or (0, 0)
        for row in range(titles + 1, table.height + 1) if day else ():
            text, shows = table.text(row, day).strip(), table.format(row, day)
            if text and shows != "dd/mm/yyyy" and not re.fullmatch(r"\\d\\d/\\d\\d/\\d{4}", text):
                yield table.place(row, day), f"the date {text} is not shown as day/month/year."


SENTENCES = [
    {"sentence": "Every table's total is the sum of its rows", "rule": totals, "example": "spring.xlsx",
     "mistake": {"at": "sheet March, cell B2", "becomes": "900"}},
    {"sentence": "No amount is empty", "rule": empty, "example": "january.csv", "mistake": {"at": "cell B3", "becomes": ""}},
    {"sentence": "All dates are written as day/month/year", "rule": dates, "example": "january.csv",
     "mistake": {"at": "cell C2", "becomes": "2026-01-05"}},
    {"sentence": "The amounts look plausible", "cannot": "judge", "why": "What is plausible takes somebody who knows the business."},
]
'''


def put(rules):
    """What a stand-in agent is told to do to write these rules."""
    return f"putnow quick-check/rules.py {base64.b64encode(rules.encode()).decode()}"


# Put before rules: the trial that reads them waits at a gate, as a command does at GATE (flowlib.py), until `open_gate`.
GATED = '''import os, time
open("at-gate", "w").close()
while not os.path.exists("go"):
    time.sleep(0.05)
for name in ("at-gate", "go"):
    os.remove(name)
'''


def turns(*each):
    """The file that says what the stand-in agents do in each of their turns, when they are asked by Workroom's own prompt
    for a quick check, or to mend one: a list of their commands for each. The check looks at no file of such a name."""
    return {".stand-in-turns.json": json.dumps(each)}


def lay_out(folder, files):
    """Write the files of one of the two folders."""
    for name, held in files.items():
        at = pathlib.Path(folder) / name
        at.parent.mkdir(parents=True, exist_ok=True)
        at.write_bytes(held if isinstance(held, bytes) else held.encode())
