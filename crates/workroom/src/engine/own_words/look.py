#!/usr/bin/env python3
"""A quick check made from a person's own sentences. This file reads the files and says what was found; Workroom wrote
it, and it is the same in every project. What is looked for is in rules.py beside it, which an agent wrote for this
project: change that one, not this one.

  python3 quick-check/look.py           look at what a task changed (Workroom names the files)
  python3 quick-check/look.py FILE...   look at these files
  python3 quick-check/look.py --all     look at every file of the project
  python3 quick-check/look.py --show    try each sentence on an example and on a made-up mistake, and on every file
  python3 quick-check/look.py --describe    say in short what the project's files hold, with no rules.py needed

rules.py holds SENTENCES, a list with one entry for each of the person's sentences, word for word:

  {"sentence": "...", "rule": a_function,       a sentence a program can check
   "example": "offers/spring.md",               a file of theirs it finds nothing wrong in; "" when every file has it wrong
   "mistake": {"at": "line 3", "becomes": "..."},   a made-up change of the example that it must catch; add
                                                "in": "FILE" when it is made in another file
   "everywhere": True}                          only for a rule that a removed file can break: then every file is looked at
  {"sentence": "...", "cannot": "judge", "why": "..."}      one that takes a reader's judgement ("sounds friendly")
  {"sentence": "...", "cannot": "internet", "why": "..."}   one that needs the internet

A rule is a function of one file that yields (place, words) for each thing that is wrong: `yield place, 'says "cheap"'`.
What a file has:
  file.name     its path from the top of the project
  file.lines    [(place, text)]: the lines of a text, the paragraphs of a Word file (those in its tables too), the filled
                cells of an Excel or CSV file
  file.links    [(place, target)]: where the links of a Markdown, Word or Excel file lead. Look here for links, not in
                the lines: a Word file's text does not say where its links lead
  file.tables   the sheets of an Excel file, the table of a CSV file, the tables in a Markdown or Word file. Each has
                .find("Amount"), .name, .height, .width, .text(row, column), .place(row, column) and .format(row, column)
                (Excel's number format, such as "dd/mm/yyyy"). Rows and columns count from 1. A date in Excel has the
                text 2026-03-31, and its format says how it shows
table.find("Amount") gives (row, column) of that title, wherever the titles are: many tables begin with a line or two that
are no titles, so never take row 1 for them; the rows after that row are the table's. find("Amount", "Sum") takes either
title. It gives None when there is no such column or it is not clear which line holds the titles, and then the person is
told that the table was not checked.
table.total_rows(row, "Total", "Summe") gives the rows after `row` that are called one of these: "TOTAL:" and "Total (EUR)"
are "Total", but "Grand total" is a name of its own. Give every name the person's own files use. When there is none it
gives [], and the person is told that the table has no total the check knows. A rule about totals must ask for them here.
table.skip("why") says the same of a table a rule cannot check for a reason of its own. Never pass over one in silence.
In a Markdown file a mistake is made in a whole line ("line 5"), also when it is in a table; one in a Word link is made at
the place file.links has for it.
Helpers to import from look: number("1,234.50") gives a Decimal, or None when it is no number; there(file, "link.md")
says whether the page a link leads to is in the project (true for a link to the internet, which is not looked at).
"""
import csv
import datetime
import decimal
import importlib.util
import io
import json
import os
import posixpath
import re
import signal
import sys
import time
import traceback
import urllib.parse
import xml.etree.ElementTree as ET
import zipfile

sys.dont_write_bytecode = True
sys.pycache_prefix = os.devnull  # nor is a compiled copy of the rules read: it may be of others than those beside it
HERE = os.path.dirname(os.path.abspath(__file__))
TOP = os.path.dirname(HERE)
OWN = os.path.basename(HERE) + "/"
READS = "plain text (.txt), Markdown (.md), CSV (.csv), Word (.docx) and Excel (.xlsx)"
TEXTS = (".txt", ".text", ".md", ".markdown")
OTHERS = {
    ".pdf": "a PDF", ".doc": "an old Word file: save it as .docx", ".xls": "an old Excel file: save it as .xlsx",
    ".xlsm": "an Excel file with macros: save it as .xlsx", ".ppt": "a presentation", ".pptx": "a presentation",
    ".odt": "an OpenDocument text: save it as .docx", ".ods": "an OpenDocument table: save it as .xlsx",
    ".html": "a web page", ".htm": "a web page", ".png": "a picture", ".jpg": "a picture", ".jpeg": "a picture",
    ".gif": "a picture", ".webp": "a picture", ".svg": "a picture",
}
MOST = 50 * 1024 * 1024  # the most bytes read of one file, or of one part of a Word or Excel file
SHOWN = 200  # the most findings that are printed
SECONDS = 40  # how long the files are gone through for --show and --describe, which are waited for
WHOLE = 95  # how long all of --show may take: Workroom ends it somewhat later
STARTED = time.monotonic()
ROOM = 24000  # the most bytes --show says: no more of an output is sure to be kept
DESCRIBED = 12000  # and --describe, which goes into an agent's message


class CannotRead(Exception):
    """Why a file was not looked at, in words."""


class NotRead(CannotRead):
    """The same, of a kind of file that is never looked at, such as a picture."""


# ---------------------------------------------------------------- what a file holds

# Characters that look like others: a hyphen or a space that keeps a line together, and a hyphen that only shows at a
# line's end.
LIKE = {0x2010: "-", 0x2011: "-", 0x00AD: None, 0x00A0: " ", 0x202F: " ", 0x200B: None, 0xFEFF: None}


def seen(text):
    """A text as a reader sees it."""
    return text.translate(LIKE)


class Cell:
    __slots__ = ("text", "format")

    def __init__(self, text, format=""):
        self.text, self.format = seen(text), format


class Table:
    def __init__(self, name, cells, where=None):
        """`where` says the place of a row and column, for a table that has no sheet and cells."""
        self.name, self.cells, self.where, self.missed = name, cells, where, []
        self._size = (0, 0, 0)

    def size(self):
        """(how many cells, height, width). Rules ask for the last two all the time, so they are counted again only when
        there are more or fewer cells than before."""
        if self._size[0] != len(self.cells):
            self._size = (len(self.cells), max(r for r, _ in self.cells), max(c for _, c in self.cells))
        return self._size

    @property
    def height(self):
        return self.size()[1]

    @property
    def width(self):
        return self.size()[2]

    def text(self, row, column):
        cell = self.cells.get((row, column))
        return cell.text if cell else ""

    def format(self, row, column):
        cell = self.cells.get((row, column))
        return cell.format if cell else ""

    def place(self, row, column):
        if self.where:
            return self.where(row, column)
        cell = f"cell {letters(column)}{row}"
        return f"sheet {self.name}, {cell}" if self.name else cell

    def skip(self, why):
        """Keep that this table was not checked and why, in words, to be said."""
        self.missed.append((self, why))

    def find(self, *titles):
        """(row, column) of the column with one of these titles, "Amount (EUR)" for "Amount" too. None when there is none
        or it is not clear which: that is kept, to be said.

        The titles are the line the columns belong to: words only, over the most columns. A line above the table ("Amount
        due", "Date: March") can look the same. So where another line could be the titles as well, none is taken."""
        titles = [" ".join(t.lower().split()) for t in titles]
        lines = {r: self.words_only(r, titles) for r in range(1, min(self.height, 60) + 1)}
        lines = {r: held for r, held in lines.items() if held}

        def same(r):
            return [c for c, t in lines[r].items() if t in titles]

        def near(r):
            return same(r) or [c for c, t in lines[r].items() if any(re.match(re.escape(want) + r"(?!\w)", t) for want in titles)]

        def valued(column, after, before):
            return any(is_value(self.text(r, column)) for r in range(after + 1, before))

        row = max(lines, key=lambda r: (len(lines[r]), -r), default=0)
        found = near(row) if row else []
        if not found:
            return self.skip("it is not clear which of its lines holds the titles of its columns" if any(map(same, lines))
                             else f"there is no column titled “{titles[0]}”")
        if len(found) > 1:
            return self.skip(f"more than one column could be “{titles[0]}”")
        column, exact = found[0], bool(same(row))
        across = range(1, self.width + 1)
        first = next((r for r in range(row + 1, self.height + 1) if any(is_value(self.text(r, c)) for c in across)), None)
        used = {c for (r, c), cell in self.cells.items() if r > row and cell.text.strip()}

        def rival(r):
            """Whether the line r could be the titles too."""
            if r < row:  # a table of its own above, with numbers under its title
                return any(valued(c, r, row) for c in near(r))
            wide = len(lines[r]) >= len(lines[row])
            if first is None:
                return not exact and (wide or used <= set(lines[r]))
            if r < first:
                return wide or bool(same(r)) or used <= set(lines[r])
            return bool(same(r)) or lines[r].get(column) == lines[row][column] or wide and not exact and not valued(column, row, r)

        if any(rival(r) for r in lines if r != row):
            return self.skip("it is not clear which of its lines holds the titles of its columns")
        return row, column

    def words_only(self, row, titles):
        """The filled cells of a row by column, as titles are compared, when it could be the line of the titles: more than
        one cell, and no number or date among them but years. Else nothing."""
        held = {c: " ".join(self.text(row, c).lower().split()) for c in range(1, self.width + 1) if self.text(row, c).strip()}
        years = [t for t in held.values() if re.fullmatch(r"(19|20)\d\d", t)]
        if len(held) < min(self.width, 2) or any(is_value(t) and t not in titles and not (t in years and len(years) > 1) for t in held.values()):
            return {}
        return held

    def total_rows(self, after, *names):
        """The rows after `after` with a cell that says one of these names, however it is written: "TOTAL:" and "Total
        (EUR)" for "Total". When there is none, that is kept, to be said."""
        bare_name = lambda t: " ".join(re.sub(r"\([^)]*\)|\b(?:eur|usd|gbp|chf)\b|[€$£¥:.=*]", " ", t.lower()).split())
        wanted = {bare_name(n) for n in names} - {""}
        rows = sorted({r for (r, _), cell in self.cells.items() if r > after and bare_name(cell.text) in wanted})
        if not rows:
            self.skip(f"it has no total I know (I know {', '.join(f'“{n}”' for n in names)})")
        return rows


class File:
    def __init__(self, name, lines=None, tables=(), links=(), notes=(), markdown=False):
        """`lines` is None where the cells of the tables are all there is. `notes`: what was not read of it, in words."""
        self.name, self.notes, self.markdown = name, list(notes), markdown
        self._lines, self._tables, self._links = lines and list(lines), list(tables), list(links)
        self.missed = []  # the tables a rule wanted a column of that is not there, and how that is said
        self._filled = None  # the lines of a file that is all tables, once they were asked for

    def copy(self, most=None):
        """The same file again, to change it. `most`: only the first so many rows or lines of it, and its last three."""
        out = File(self.name, self._lines, [], self._links, self.notes, self.markdown)
        if most and out._lines:
            out._lines = out._lines[:most] + out._lines[most:][-3:]
        for t in self._tables:
            row = {r: r for r in range(1, t.height + 1)}
            if most and t.height > most + 3:
                row = {**{r: r for r in range(1, most + 1)}, **{t.height - 2 + n: most + 1 + n for n in range(3)}}
            out._tables.append(Table(t.name, {(row[r], c): cell for (r, c), cell in t.cells.items() if r in row}, t.where))
        return out

    def size(self):
        """How many cells and lines it has."""
        return len(self._lines or ()) + sum(len(t.cells) for t in self._tables)

    @property
    def tables(self):
        found = markdown_tables(self._lines) if self.markdown else self._tables
        for t in found:
            t.missed = self.missed
        return list(found)

    @property
    def lines(self):
        if self._lines is not None:
            return list(self._lines)
        if self._filled is None:
            self._filled = [(t.place(r, c), t.cells[r, c].text) for t in self._tables for r, c in sorted(t.cells) if t.cells[r, c].text.strip()]
        return list(self._filled)

    @property
    def links(self):
        return markdown_links(self._lines) if self.markdown else list(self._links)

    def change(self, place, becomes):
        """Put `becomes` at `place`, in memory only, and give what was there."""
        self._filled = None
        for i, (at, was) in enumerate(self._links):
            if at == place:
                self._links[i] = (at, becomes)
                return was
        for t in self._tables:
            for r in range(1, t.height + 2):
                for c in range(1, t.width + 2):
                    if t.place(r, c) == place:
                        was = t.text(r, c)
                        t.cells[r, c] = Cell(becomes, t.format(r, c))
                        return was
        for i, (at, was) in enumerate(self._lines or ()):
            if at == place:
                self._lines[i] = (at, becomes)
                return was
        raise CannotRead(f"{self.name} has no {place}")


def letters(n):
    out = ""
    while n:
        n, rest = divmod(n - 1, 26)
        out = chr(65 + rest) + out
    return out


# ---------------------------------------------------------------- reading each kind

def decoded(raw):
    for code in ("utf-8-sig", "cp1252"):
        if code == "utf-8-sig" and raw[:2] in (b"\xff\xfe", b"\xfe\xff"):
            code = "utf-16"
        try:
            text = raw.decode(code)
        except UnicodeDecodeError:
            continue
        if "\0" not in text:
            return text
    raise CannotRead("it is not text, whatever its name says")


def read_text(name, raw):
    text = seen(decoded(raw))
    markdown = name.lower().endswith((".md", ".markdown"))
    notes = ["it has a table written as HTML: I read its words, not its columns"] if markdown and re.search(r"<table\b", text, re.I) else []
    return File(name, [(f"line {n}", line) for n, line in enumerate(re.split(r"\r\n|\r|\n", text), 1)], markdown=markdown, notes=notes)


def outside_code(lines):
    """The lines of a Markdown file that are not in a block of code, by their number."""
    fence = ""
    for n, (_, line) in enumerate(lines, 1):
        mark = re.match(r"\s{0,3}(`{3,}|~{3,})", line)
        if fence:
            if mark and mark[1].startswith(fence) and not line.strip().strip(fence[0]):
                fence = ""
        elif mark:
            fence = mark[1]
        else:
            yield n, line


# [words](target "title"), also with <target> and with brackets in it; [name]: target; <a href="target">
LINKS = re.compile(r"""\]\(\s*(?:<([^<>]*)>|((?:[^\s()]|\([^\s()]*\))+))|^\s{0,3}\[[^\]]+\]:\s*<?([^\s>]+)|<(?:a|img)\b[^>]*?\b(?:href|src)\s*=\s*["']([^"']*)""", re.I)


def markdown_links(lines):
    return [(f"line {n}", next(t for t in m.groups() if t is not None)) for n, line in outside_code(lines)
            for m in LINKS.finditer(re.sub(r"(`+).+?\1", "", line)) if any(t is not None for t in m.groups())]


def markdown_tables(lines):
    cells = lambda line: [c.strip().strip("*_`~").replace("\\|", "|").strip()
                          for c in re.split(r"(?<!\\)\|", re.sub(r"^\s*\||(?<!\\)\|\s*$", "", line))]
    plain, tables, n = dict(outside_code(lines)), [], 1
    while n < len(lines):
        under = plain.get(n + 1, "")
        if "|" in plain.get(n, "") and "-" in under and re.fullmatch(r"[\s|:-]+", under) and len(cells(under)) == len(cells(plain[n])):
            at = [n]
            n += 2
            while "|" in plain.get(n, ""):
                at.append(n)
                n += 1
            held = {(r, c): Cell(v) for r, line in enumerate(at, 1) for c, v in enumerate(cells(plain[line]), 1)}
            tables.append(Table("", held, lambda r, c, at=at: f"line {at[min(r, len(at)) - 1]}, column {c}"))
        else:
            n += 1
    return tables


def unsure(why):
    return CannotRead(f"I cannot tell for sure where its columns begin and end ({why}). Open it in Excel, see that each column is right, and save it as .xlsx")


def csv_rows(text):
    """The rows of a CSV file. What parts its columns is nowhere said in it: it is the mark that gives most rows the same
    number of cells, whatever stands above the table. Where that is not clear, CannotRead."""
    split = lambda mark: list(csv.reader(io.StringIO(text, newline=""), delimiter=mark))
    said = re.match(r'"?sep=([,;\t|])"?\r?\n', text)
    if said:
        return split(said[1])
    ways = {}
    for mark in ",;\t|":
        rows = split(mark)
        # A row's cells up to its last filled one; a row with one is a line above the table, or below it.
        long = {r: max((c for c, v in enumerate(row, 1) if v.strip()), default=0) for r, row in enumerate(rows, 1)}
        full = {r: len(row) for r, row in enumerate(rows, 1) if len(row) > 1 and long[r]}
        if full:
            counts = list(full.values())
            width = max(set(counts), key=lambda w: (counts.count(w), w))
            ways[mark] = (counts.count(width), width, rows, long, full)
    if not ways:
        return split(",")
    # A comma is also in numbers and in words, so where another mark fits as many rows, it is that one.
    mark = max(ways, key=lambda m: (ways[m][0], m != ",", ways[m][1]))
    count, width, rows, long, full = ways[mark]
    first = next(r for r in full if full[r] == width)
    wider = next((r for r in long if long[r] > width), None)
    if wider:
        raise unsure(f"row {wider} has more cells than most others")
    if count * 2 < sum(map(bool, long.values())):
        raise unsure("most of its rows differ in how many cells they have")
    if any(r < first for r in full) and any(number(v) is not None for v in rows[first - 1]):
        raise unsure("its rows have more cells than its titles")
    if any(r > first for r in full) and not any(full[r] == width for r in full if r > first):
        raise unsure("its rows have fewer cells than its titles")
    in_number = lambda t: all(re.match(r"\d,\d", t[m.start() - 1:]) for m in re.finditer(",", t) if m.start()) and not t.startswith(",")
    if mark == "," and '"' not in text and all(in_number(line) for line in text.splitlines()):
        raise unsure("its commas may be those of its numbers")
    if mark != "," and "," in ways and ways[","][0] >= count and not all(in_number(v) for row in rows[first:] for v in row):
        raise unsure(f"both a comma and {'a tab' if mark == chr(9) else f'“{mark}”'} would fit")
    return rows


def read_csv(name, raw):
    csv.field_size_limit(MOST)
    try:
        rows = csv_rows(decoded(raw))
    except csv.Error as e:
        raise CannotRead(f"its table could not be read ({e})")
    return File(name, tables=[Table("", {(r, c): Cell(v) for r, row in enumerate(rows, 1) for c, v in enumerate(row, 1)})])


def parts_of(raw, what):
    """A function that gives a part of a Word or Excel file as XML, or None, and the names of its parts."""
    if raw[:4] == b"\xd0\xcf\x11\xe0":
        raise CannotRead(f"it is locked with a password, or an old {what.split()[1]} file under a new name")
    try:
        packed = zipfile.ZipFile(io.BytesIO(raw))
    except Exception:  # damaged bytes fail in many ways
        raise CannotRead(f"it is not {what} file, or it is damaged")
    names = set(packed.namelist())

    def part(at):
        if at not in names:
            return None
        if packed.getinfo(at).file_size > MOST:
            raise CannotRead("it is too large")
        try:
            return ET.fromstring(packed.read(at))
        except Exception:  # such as zlib.error, which is none of zipfile's own
            raise CannotRead(f"it is not {what} file, or it is damaged")
    return part, names


def bare(tag):
    return tag.rsplit("}", 1)[-1]


def below(node, *path):
    """The children of `node` along a path of names, whatever namespace a writer used."""
    found = [node] if node is not None else []
    for name in path:
        found = [child for one in found for child in one if bare(child.tag) == name]
    return found


def attribute(node, name):
    return next((v for k, v in node.attrib.items() if bare(k) == name), None)


def read_word(name, raw):
    part, names = parts_of(raw, "a Word")
    if part("word/document.xml") is None:
        raise CannotRead("it is not a Word file, or it is damaged")
    lines, tables, links, notes = [], [], [], []
    # Not looked into: what a text box holds is there twice, the second time for old programs; and what was moved away
    # while changes were tracked is there still.
    TWICE = ("Fallback", "moveFrom")

    def within(node, want, stop=()):
        """What is called `want` below a node, in order, but nothing below what is in `stop`."""
        for child in node:
            kind = bare(child.tag)
            if kind == want:
                yield child
            if kind not in TWICE and kind not in stop:
                yield from within(child, want, stop)

    def words(node):
        for child in node:
            kind = bare(child.tag)
            if kind == "t":
                yield child.text or ""
            elif kind in ("tab", "br", "cr"):
                yield " "
            elif kind == "noBreakHyphen":
                yield "-"
            elif kind not in ("p", "pPr") + TWICE:
                yield from words(child)

    def targets(p, leads):
        """Where the links of a paragraph lead: a link's own, a linked picture's, and those written as a field."""
        for kind in ("hyperlink", "hlinkClick"):
            for link in within(p, kind, ("p",)):
                if attribute(link, "id") in leads:
                    yield leads[attribute(link, "id")]
        fields = ["".join(i.text or "" for i in within(p, "instrText", ("p",)))] + [attribute(f, "instr") or "" for f in within(p, "fldSimple", ("p",))]
        for field in fields:
            yield from re.findall(r'HYPERLINK\s+"([^"]+)"', field)

    def table(tbl, called):
        cells, down = {}, False
        for r, row in enumerate(within(tbl, "tr", ("tbl", "tr")), 1):
            c = 1 + sum(int(attribute(g, "val") or 0) for g in below(row, "trPr", "gridBefore"))
            for cell in within(row, "tc", ("tbl", "tc")):
                down = down or any(attribute(m, "val") != "restart" for m in below(cell, "tcPr", "vMerge"))
                cells[r, c] = Cell(" ".join("".join(words(p)) for p in within(cell, "p", ("tbl",))).strip())
                c += max([int(attribute(g, "val") or 1) for g in below(cell, "tcPr", "gridSpan")] or [1])
        if down:
            notes.append(f"{called} has cells joined over several rows: I read its words, not its columns")
        else:
            tables.append(Table(called, cells, lambda r, c: f"{called}, row {r}, column {c}"))

    beside = [re.fullmatch(r"word/(header|footer|footnotes|endnotes)\d*\.xml", at) for at in sorted(names)]
    for at, before in [("word/document.xml", "")] + [(m[0], f"{m[1]}, ") for m in beside if m]:
        page, leads = part(at), links_of(part, at)
        for n, p in enumerate(within(page, "p"), 1):
            lines.append((f"{before}paragraph {n}", seen("".join(words(p)))))
            links += [(f"{before}paragraph {n}, link {k}", to) for k, to in enumerate(targets(p, leads), 1)]
        for n, tbl in enumerate(within(page, "tbl"), 1):
            table(tbl, f"{before}table {n}")
    return File(name, lines, tables, links, notes)


def links_of(part, at):
    """Where the links in a part of a Word or Excel file lead, by the name the part has for each."""
    folder, file = posixpath.split(at)
    beside = part(f"{folder}/_rels/{file}.rels")
    return {attribute(r, "Id"): attribute(r, "Target") or "" for r in (beside if beside is not None else ())
            if (attribute(r, "Type") or "").endswith("/hyperlink")}


# The number formats that every Excel file has without saying them, those of dates and times.
DATES = {14: "mm-dd-yy", 15: "d-mmm-yy", 16: "d-mmm", 17: "mmm-yy", 18: "h:mm AM/PM", 19: "h:mm:ss AM/PM", 20: "h:mm",
         21: "h:mm:ss", 22: "m/d/yy h:mm", 45: "mm:ss", 46: "[h]:mm:ss", 47: "mmss.0"}


def is_date(form):
    return bool(re.search(r"[dy]", re.sub(r'"[^"]*"|\\.|\[[^\]]*\]', "", form), re.I))


def read_excel(name, raw):
    part, _ = parts_of(raw, "an Excel")
    book, links = part("xl/workbook.xml"), part("xl/_rels/workbook.xml.rels")
    if book is None or links is None:
        raise CannotRead("it is not an Excel file, or it is damaged")
    targets = {attribute(r, "Id"): attribute(r, "Target") or "" for r in links}
    # What a phonetic guide (rPh) says beside a word is not in the cell.
    joined = lambda node: "".join(t.text or "" for t in below(node, "t") + below(node, "r", "t"))
    strings = [joined(s) for s in below(part("xl/sharedStrings.xml"), "si")]
    styles = part("xl/styles.xml")
    forms = {**DATES, **{int(attribute(f, "numFmtId") or 0): attribute(f, "formatCode") or "" for f in below(styles, "numFmts", "numFmt")}}
    of_style = [forms.get(int(attribute(x, "numFmtId") or 0), "") for x in below(styles, "cellXfs", "xf")]
    begins = datetime.datetime(1904, 1, 1) if any(attribute(p, "date1904") in ("1", "true") for p in below(book, "workbookPr")) \
        else datetime.datetime(1899, 12, 30)
    # Set by programs that write formulas and leave the working out to Excel: a result of 0 in such a file is none.
    left_out = any(attribute(c, "fullCalcOnLoad") in ("1", "true") for c in below(book, "calcPr"))

    dated, columns, kinds = {}, {}, {}  # what is worked out once for all cells: of a format, of letters, of a tag

    def as_shown(value, form):
        value = as_number(value)
        if form not in dated:
            dated[form] = is_date(form)
        if dated[form]:
            try:
                day = begins + datetime.timedelta(days=float(value))
                return day.date().isoformat() if day.time() == datetime.time() else day.isoformat(" ", "minutes")
            except OverflowError:
                pass
        return value

    tables, links, unsaved = [], [], []
    for sheet in below(book, "sheets", "sheet"):
        target = targets.get(attribute(sheet, "id"), "")
        at_page = target.lstrip("/") if target.startswith("/") else posixpath.normpath("xl/" + target)
        page = part(at_page)
        if page is None or bare(page.tag) != "worksheet":
            continue  # a chart on a page of its own
        table, r = Table(attribute(sheet, "name") or "", {}), 0
        numbers, formulas = {}, {}  # the numbers as saved, and the formulas whose result is not
        for row in below(page, "sheetData", "row"):
            r, c = int(attribute(row, "r") or r + 1), 0
            for cell in below(row, "c"):
                at = (cell.get("r") or "").rstrip("0123456789")
                if at not in columns:
                    columns[at] = sum((ord(x) - 64) * 26 ** i for i, x in enumerate(reversed(at))) if re.fullmatch("[A-Z]+", at) else 0
                c = columns[at] or c + 1
                kind, style = cell.get("t") or "n", int(cell.get("s") or 0)
                form = of_style[style] if style < len(of_style) else ""
                value, sums = "", []
                for part_of in cell:
                    if part_of.tag not in kinds:
                        kinds[part_of.tag] = bare(part_of.tag)
                    if kinds[part_of.tag] == "v":
                        value += part_of.text or ""
                    elif kinds[part_of.tag] == "f":
                        sums.append(part_of.text or "")
                if kind == "s" and value:
                    value = strings[int(value)]
                elif kind == "inlineStr":
                    value = "".join(joined(i) for i in below(cell, "is"))
                elif kind == "b" and value:
                    value = "TRUE" if value == "1" else "FALSE"
                formula = "".join(sums)
                if "HYPERLINK" in formula:
                    links += [(f"{table.place(r, c)}, link", to) for to in re.findall(r'HYPERLINK\("([^"]+)"', formula)]
                if sums and (not value and kind != "str" or left_out and kind == "n" and not float(value or 0)):
                    formulas[r, c], value = formula, ""
                elif kind == "n" and value:
                    numbers[r, c] = decimal.Decimal(value)
                    value = as_shown(value, form)
                table.cells[r, c] = Cell(value, form)
        for (r, c), total in worked_out(formulas, numbers, table).items():
            if total is None:
                unsaved.append(table.place(r, c))
            else:
                table.cells[r, c] = Cell(as_shown(str(total), table.format(r, c)), table.format(r, c))
        leads = links_of(part, at_page)
        for link in below(page, "hyperlinks", "hyperlink"):
            if attribute(link, "id") in leads:
                links.append((f"sheet {table.name}, cell {(attribute(link, 'ref') or '').split(':')[0]}, link", leads[attribute(link, "id")]))
        tables.append(table)
    if unsaved:
        some = "; ".join(unsaved[:3]) + (f" and {len(unsaved) - 3} more" if len(unsaved) > 3 else "")
        raise CannotRead(f"it has formulas whose results are not saved in it ({some}). Open it in Excel and save it, then I can check it")
    return File(name, tables=tables, links=links)


def worked_out(formulas, numbers, table):
    """The results of formulas no program has worked out: sums of cells of the same sheet, as in SUM(B2:B9) or B2+B3-B4.
    None for any other."""
    done, under_way = {}, set()

    def at(cell):
        letters_of, row = re.fullmatch(r"([A-Z]+)(\d+)", cell).groups()
        return int(row), sum((ord(x) - 64) * 26 ** i for i, x in enumerate(reversed(letters_of)))

    def value(cell, listed):
        """What a cell adds; `listed`, in the brackets of SUM, where words add nothing."""
        if cell in formulas:
            return result(cell)
        if cell in numbers:
            return numbers[cell]
        text = table.text(*cell)
        return None if text and (not listed or text.startswith("#")) else decimal.Decimal(0)

    def total(parts):
        parts = list(parts)
        return None if None in parts else sum(parts, decimal.Decimal(0))

    def listed(part):
        if re.fullmatch(r"\d+(\.\d+)?", part):
            return decimal.Decimal(part)
        if re.fullmatch(r"[A-Z]+\d+", part):
            return value(at(part), True)
        if not re.fullmatch(r"[A-Z]+\d+:[A-Z]+\d+", part):
            return None
        (r1, c1), (r2, c2) = map(at, part.split(":"))
        few = (r2 - r1 + 1) * (c2 - c1 + 1) < len(table.cells)  # a sum in each row looks at its own row alone
        within_it = ((r, c) for r in range(r1, r2 + 1) for c in range(c1, c2 + 1) if (r, c) in table.cells) if few \
            else ((r, c) for r, c in list(table.cells) if r1 <= r <= r2 and c1 <= c <= c2)
        return total(value(cell, True) for cell in within_it)

    def result(cell):
        if cell in under_way:
            return None  # it leads back to itself
        if cell not in done:
            under_way.add(cell)
            text = re.sub(r"[\s$]", "", formulas[cell]).upper()
            term = r"SUM\([A-Z0-9:.,]+\)|[A-Z]+\d+|\d+(?:\.\d+)?"
            found = None
            if re.fullmatch(rf"[+-]?(?:{term})(?:[+-](?:{term}))*", text):
                found = []
                for sign, one in re.findall(rf"([+-]?)({term})", text):
                    v = total(map(listed, one[4:-1].split(","))) if one.startswith("SUM(") else \
                        decimal.Decimal(one) if one[0].isdigit() else value(at(one), False)
                    found.append(-v if v is not None and sign == "-" else v)
                found = total(found)
            done[cell] = found
            under_way.discard(cell)
        return done[cell]

    return {cell: result(cell) for cell in formulas}


def as_number(value):
    """A number as Excel shows it: it saves 0.1 + 0.2 as 0.30000000000000004."""
    try:
        return format(decimal.Decimal(format(float(value), ".15g")), "f")
    except (ValueError, decimal.InvalidOperation):
        return value


def read(name):
    """The file `name`; CannotRead says in words why it is not looked at."""
    at, ending = os.path.join(TOP, name), os.path.splitext(name)[1].lower()
    how = read_text if ending in TEXTS else {".csv": read_csv, ".docx": read_word, ".xlsx": read_excel}.get(ending)
    if os.path.islink(at):
        raise CannotRead("it is a link to another file")
    if not how:
        raise NotRead(OTHERS.get(ending) or (f"a kind of file I do not read ({ending})" if ending else "its name does not say what kind of file it is"))
    try:
        with open(at, "rb") as f:
            raw = f.read(MOST + 1)
    except OSError as e:
        raise CannotRead(f"it could not be opened ({e.strerror})")
    if len(raw) > MOST:
        raise CannotRead("it is too large")
    try:
        return how(name, raw)
    except CannotRead:
        raise
    except Exception:  # one damaged file, whatever is wrong in it, is no reason not to look at the others
        raise CannotRead("what is in it could not be made out: it may be damaged")


# ---------------------------------------------------------------- for the rules

def number(text):
    """The number a text says, as a Decimal: "1,234.50", "1.234,50", "€ 12", "800,-", "(5)" for -5, "12-". None when it
    says none. A lone comma with three digits after it parts thousands, a lone point is a decimal point."""
    t = re.sub(r"[\s\u00a0\u202f']|[$€£¥]|\b(?:EUR|USD|GBP|CHF)\b", "", str(text))
    t = re.sub(r"(?<=\d)([.,])[-\u2013\u2014]+$", r"\g<1>00", t)  # "800,-": no cents
    minus = bool(re.fullmatch(r"\(.*\)|[-\u2212].*|.*-", t))
    t = t.strip("()-\u2212+")
    if not re.fullmatch(r"\d[\d.,]*|[.,]\d+", t):
        return None
    comma, point = t.rfind(","), t.rfind(".")
    if comma > point and not (point < 0 and re.fullmatch(r"\d{1,3}(,\d{3})+", t)):
        t = t.replace(".", "").replace(",", ".")
    elif t.count(".") > 1 and comma < 0:
        if not re.fullmatch(r"\d{1,3}(\.\d{3})+", t):
            return None  # a date such as 31.03.2026
        t = t.replace(".", "")
    try:
        n = decimal.Decimal(t.replace(",", ""))
    except decimal.InvalidOperation:
        return None
    return -n if minus else n


def is_value(text):
    """Whether a cell holds a number or a date, and not words: also "5 %", "31.03.2026" and "31 March 2026"."""
    return number(text) is not None or bool(re.search(r"\d", text)) and not re.search(r"[^\W\d_]", text) \
        or bool(re.match(r"\s*\d{1,4}[-./ ]+\w+[-./ ]+\d{1,4}\b", text))


def there(file, link):
    """Whether the page or file a link leads to is in the project. True for a link to the internet, to a mail address or
    to a place in the same page: those are not looked at. False for one to a file outside the project, such as on
    somebody's own disk (C:\\...): others do not have it."""
    link = link.strip().strip("<>")
    if re.match(r"file:|[a-zA-Z]:[\\/]|\\\\", link, re.I):
        return False
    if re.match(r"[a-zA-Z][a-zA-Z0-9+.-]*:|//|#", link) or not link:
        return True
    path = urllib.parse.unquote(re.split(r"[?#]", link)[0]).replace("\\", "/")
    start = TOP if path.startswith("/") else os.path.join(TOP, os.path.dirname(file.name))
    at = os.path.normpath(os.path.join(start, path.lstrip("/")))
    return (at == TOP or at.startswith(TOP + os.sep)) and os.path.exists(at)


# ---------------------------------------------------------------- looking

def named_in(variable):
    """The names in a list Workroom gives, each ended by a zero byte; None when it gives none."""
    at = os.environ.get(variable)
    if not at:
        return None
    with open(at, "rb") as f:
        return [os.fsdecode(n) for n in f.read().split(b"\0") if n]


def every_file():
    out = []
    for folder, inside, files in os.walk(TOP):
        inside[:] = sorted(d for d in inside if not d.startswith(".") and d != "node_modules")
        out += [os.path.relpath(os.path.join(folder, f), TOP) for f in sorted(files) if not f.startswith(".")]
    return [f for f in out if not f.startswith(OWN)]


def rules():
    sys.path.insert(0, HERE)
    sys.modules["look"] = sys.modules[__name__]
    spec = importlib.util.spec_from_file_location("rules", os.path.join(HERE, "rules.py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module.SENTENCES


def found_by(entry, file):
    file.missed.clear()
    return [(str(place), " ".join(str(words).split())) for place, words in entry["rule"](file) or ()]


def filled(t):
    return any(c.text.strip() for c in t.cells.values())


def not_checked(file):
    """The tables the rule that ran last could not check: [(which one, why)], in words. The first is "" for a CSV file."""
    called = lambda t: t.place(1, 1).split(",")[0] if t.where else f"sheet {t.name}" if t.name else ""
    return list(dict.fromkeys((called(t), why) for t, why in file.missed if filled(t)))


def none_checked(file):
    """Whether the rule that ran last could check none of the file's tables."""
    return bool(file.missed) and {t.place(1, 1) for t, _ in file.missed} >= {t.place(1, 1) for t in file.tables if filled(t)}


def listed(some, most):
    return ", ".join(some[:most]) + (f" and {len(some) - most} more" if len(some) > most else "")


CANNOT = {"judge": "a program cannot judge it", "internet": "it needs the internet, which a check does not have"}


def look(asked):
    entries = rules()
    changed, gone = named_in("WORKROOM_CHANGED_FILES"), named_in("WORKROOM_REMOVED_FILES") or []
    if asked == ["--all"] or not asked and changed is None:
        names = every_file()
    else:
        names = asked or [n for n in changed if not n.startswith(OWN)]
    more = [n for n in every_file() if n not in names] if gone and any(e.get("everywhere") for e in entries) else []
    # What was not looked at: of the files that are read, and the kinds that never are.
    said, looked, passed_over, others = [], 0, [], []
    unchecked = {}  # the tables each sentence was not checked in, by sentence and why: said once for all of them
    for name in names + more:
        try:
            file = read(name)
        except CannotRead as why:
            if name in names:
                (others if isinstance(why, NotRead) else passed_over).append(f"I did not look at {name}: {why}.")
            continue
        if name in names:
            passed_over += [f"In {name}, {note}." for note in file.notes]
        checked, missed = [], []
        for entry in entries:
            if "rule" not in entry or name in more and not entry.get("everywhere"):
                continue
            try:
                said += [f"{name}, {place}: {words}" for place, words in found_by(entry, file)]
                checked.append(not none_checked(file))
                missed += [(entry["sentence"], *one) for one in not_checked(file)]
            except Exception as e:  # a rule is an agent's code: its fault is said, and the others go on
                checked.append(True)
                said.append(f"{name}: I could not check “{entry['sentence']}” here, because the check itself has a fault ({type(e).__name__}: {e}).")
        if name not in names:
            continue
        if checked and not any(checked):  # no sentence was checked in it, so it is not one I looked at
            whys = dict.fromkeys((f"{at}: " if at else "") + why for _, at, why in missed)
            passed_over.append(f"I did not look at {name}: {'; '.join(whys)}.")
            continue
        looked += 1
        for sentence, at, why in missed:
            unchecked.setdefault((sentence, why), {}).setdefault(name, []).append(at)
    for (sentence, why), files in unchecked.items():
        places = [name + (f" ({listed(at, 5)})" if at != [""] else "") for name, at in files.items()]
        passed_over.append(f"I did not check “{sentence}” in {listed(places, 20)}: {why}.")
    for line in said[:SHOWN]:
        print(line)
    if len(said) > SHOWN:
        print(f"… and {len(said) - SHOWN} more like these.")
    print(("\n" if said else "") + f"I looked at {looked} {'file' if looked == 1 else 'files'}.")
    for some, most in ((passed_over, 50), (others, 20)):
        for line in some[:most]:
            print(line)
        if len(some) > most:
            print(f"… and {len(some) - most} more that I did not look at.")
    if others:
        print(f"I read {READS}.")
    for entry in entries:
        if "rule" not in entry:
            print(f"Not checked here: “{entry['sentence']}” ({CANNOT.get(entry.get('cannot'), 'it cannot be checked')}).")
    return 1 if said else 0


# ---------------------------------------------------------------- showing that it works

def fault_of(e):
    """What went wrong in a rule, for the agent that wrote it: Python's words, and the line of rules.py."""
    at = [f.lineno for f in traceback.extract_tb(e.__traceback__) if os.path.basename(f.filename) == "rules.py"]
    return f"{type(e).__name__}: {e}"[:300] + (f" (rules.py, line {at[-1]})" if at else "")


class TooLong(BaseException):
    """What runs was given no more time. No Exception, so that a rule that takes those does not take this one."""


class Slow(Exception):
    """Why a rule was not tried to its end, in words, where the rule is not at fault: a file is too big, or the time was up."""


class Endless(Exception):
    """A rule that does not come to an end, in words for the agent that wrote it."""


def within(what, works, waits):
    """What `what` gives. TooLong, "work" when it worked for longer than `works` seconds, and "time" when `waits` seconds
    went by: a computer that is busy with other things takes long over the smallest rule. A loop in which nothing is
    called may not hear the clock (Python 3.10): that one is ended by Workroom, with the whole trial."""
    if not hasattr(signal, "setitimer"):
        return what()
    clocks, on = ((signal.ITIMER_PROF, signal.SIGPROF, works, "work"), (signal.ITIMER_REAL, signal.SIGALRM, waits, "time")), [True]

    def over(kind):
        def ring(*_):
            if on:
                raise TooLong(kind)
        return ring
    try:
        try:
            for clock, sign, seconds, kind in clocks:
                signal.signal(sign, over(kind))
                signal.setitimer(clock, max(seconds, 0.01), 0.5)  # again and again: a rule may catch the first
            return what()
        finally:
            on.clear()
    finally:
        for clock, *_ in clocks:
            signal.setitimer(clock, 0)


BIG = 20000  # the cells and lines of a file that can take a rule long, however good it is


def allowed(file):
    """How many seconds a rule may work on a file."""
    return min(3 + file.size() / 4000, 30)


SHORT = 3  # how many seconds it may work on a short part of one


def never_ends(entry, file, worked):
    """Whether a rule that worked for `worked` seconds on this file does not come to an end, by how long it takes over a
    short part of it. One that would have ended had it looked at every pair of the rows is slow, and no more."""
    rows = max([t.height for t in file.tables] + [len(file._lines or ())])
    while file.size() > 500 and rows > 20:
        rows //= 16
        part, since = file.copy(rows), time.process_time()
        try:
            within(lambda: found_by(entry, part), SHORT, 2 * SHORT)
        except TooLong as e:
            if e.args[0] == "time":
                return False
            file, worked = part, SHORT
            continue
        except Exception:  # it says nothing of the time it takes
            return False
        return (time.process_time() - since) * 16 * 16 + 1 < worked
    return True


class Trial:
    """The person's files and the rules, each file read once and each rule run on it once."""

    def __init__(self, entries, own):
        self.entries, self.own, self.ends = entries, own, STARTED + WHOLE
        self.keep = {n for e in entries for n in (e.get("example"), (e.get("mistake") or {}).get("in")) if n}
        self.read_ones, self.ran, self.took = {}, {}, {}

    def left(self, ends):
        left = ends - time.monotonic()
        if left <= 0:
            raise self.no_time()
        return left

    def no_time(self):
        name, (_, size) = max(self.took.items(), key=lambda one: one[1][0], default=("", (0, 0)))
        return Slow(f"{name} is so big that the time was up before this was tried" if size > BIG
                    else "the time was up before this was tried: this computer is very busy")

    def spent(self, name, since, size):
        self.took[name] = (self.took.get(name, (0, 0))[0] + time.monotonic() - since, size)

    def file(self, name, ends=None):
        if name in self.read_ones:
            return self.read_ones[name]
        since, left = time.monotonic(), self.left(ends or self.ends)
        try:
            file = within(lambda: read(name), 40, left)
        except TooLong as e:
            big = os.path.getsize(os.path.join(TOP, name))
            self.spent(name, since, big // 20)
            raise Slow(f"{name} is too big to try it on ({big / 1e6:.1f} MB)") if e.args[0] == "work" else self.no_time()
        self.spent(name, since, file.size())
        if name in self.keep:
            self.read_ones[name] = file
        return file

    def run(self, n, file, ends=None):
        """What the rule of the sentence `n` finds in a file, whether it could check none of its tables, and which not."""
        entry, limit = self.entries[n], allowed(file)
        since, left = time.monotonic(), self.left(ends or self.ends)
        try:
            return within(lambda: (found_by(entry, file), none_checked(file), not_checked(file)), limit, left)
        except TooLong as e:
            if e.args[0] == "time":
                self.spent(file.name, since, file.size())
                raise self.no_time()
            if never_ends(entry, file, limit):
                raise Endless(f"it worked on {file.name} for {limit:.0f} seconds and did not come to its end, and the size of the file is not why")
            raise Slow(f"{file.name} is too big to try it on ({file.size():,} filled cells and lines)")
        finally:
            self.spent(file.name, since, file.size())

    def once(self, n, name):
        """The same of a file as it is, by its name."""
        if (n, name) not in self.ran:
            try:
                self.ran[n, name] = self.run(n, self.file(name))
            except (Slow, Endless) as e:
                self.ran[n, name] = e
        if isinstance(self.ran[n, name], Exception):
            raise self.ran[n, name]
        return self.ran[n, name]


def gone_through(trial):
    """What each rule makes of the person's own files as they are, and how many of them there was no time for."""
    seen = [{"found": [], "missed": [], "clean": "", "fault": None, "left": 0} for _ in trial.entries]
    ends = time.monotonic() + SECONDS
    # What the sentences are tried on needs to be read in any case: first, so that the time does not end before it.
    order = sorted(trial.own, key=lambda name: name not in trial.keep)
    for n, name in enumerate(order):
        try:
            file = trial.file(name, ends)
        except CannotRead:
            continue
        except Slow:
            for one in seen:
                one["left"] += 1
            if time.monotonic() < ends:
                continue
            for one in seen:
                one["left"] += len(order) - n - 1
            break
        for i, one in enumerate(seen):
            if "rule" not in trial.entries[i] or one["fault"]:
                continue
            try:
                wrong, none, missed = trial.run(i, file, ends)
                if name in trial.keep:
                    trial.ran[i, name] = wrong, none, missed
                one["found"] += [f"{name}, {place}: {words}" for place, words in wrong]
                one["missed"] += [f"{name}{f' ({at})' if at else ''}: {why}" for at, why in missed]
                if not wrong and not none:
                    one["clean"] = one["clean"] or name
            except Slow as why:
                one["left"] += 1
                if name in trial.keep and time.monotonic() < ends:
                    trial.ran[i, name] = why
            except Endless as why:
                one["fault"] = (f"its rule does not come to an end at {name}", str(why), True)
            except Exception as e:
                one["fault"] = (f"its rule stops with a fault of its own at {name}", fault_of(e), False)
    return seen


def shown(trial, n, seen):
    """What the person is shown of one sentence before they say yes. `problem` says what is not as it should be, and
    `fault` what Python says of it, for the agent alone. `slow`: the rule is not at fault, it could not be tried."""
    entry, own = trial.entries[n], trial.own
    row = {"sentence": str(entry.get("sentence", ""))[:400]}
    if "rule" not in entry:
        row.update(can=False, needs=entry.get("cannot"), why=str(entry.get("why", ""))[:300])
        if entry.get("cannot") not in CANNOT:
            row["problem"] = 'it has no rule, and "cannot" is neither "judge" nor "internet"'
        return row
    row["can"] = True
    if seen["fault"] and seen["fault"][2]:  # one that never ends is not waited for again
        row["problem"], row["fault"] = seen["fault"][:2]
        return row
    example, mistake = entry.get("example", ""), entry.get("mistake") or {}
    name = example
    try:
        name, place, becomes = mistake.get("in") or example, mistake.get("at", ""), str(mistake.get("becomes", ""))
        for one in {example, name} - {""}:
            if one not in own:
                row["problem"] = f"{one} is not a file the person had before this task" if os.path.exists(os.path.join(TOP, one)) \
                    else f"there is no file {one}"
                return row
        if example:
            wrong, none, missed = trial.once(n, example)
            if none:
                row["problem"] = f"it does not look at {example}, the example it should let through: {missed[0][1]}"
                return row
            if wrong:
                row["problem"] = f"it finds something in {example}, the example it should let through: {wrong[0][0]}: {wrong[0][1]}"
                return row
        elif seen["clean"]:
            row["problem"] = f"no example is named, though it finds nothing wrong in {seen['clean']}"
            return row
        if not name:
            row["problem"] = "no made-up mistake is named"
            return row
        before, file = set(trial.once(n, name)[0]), trial.file(name).copy()
        was = file.change(place, becomes)
        new = [f for f in trial.run(n, file)[0] if f not in before]
        row.update(example=example, file=name, place=place, was=was[:200], becomes=becomes[:200])
        if was == becomes:
            row["problem"] = f"the made-up mistake changes nothing at {place} of {name}"
        elif not new:
            row["problem"] = f"it does not catch its made-up mistake ({name}, {place})"
        elif seen["fault"]:
            row["problem"], row["fault"] = seen["fault"][:2]
        else:
            row["says"] = f"{name}, {new[0][0]}: {new[0][1]}"[:400]
    except Slow as why:
        row.update(problem=str(why), slow=True)
    except Endless as why:
        row.update(problem=f"its rule does not come to an end at {name}", fault=str(why))
    except CannotRead as why:
        row["problem"] = str(why)
    except Exception as e:
        row.update(problem=f"its rule stops with a fault of its own{f' at {name}' if name else ''}", fault=fault_of(e))
    return row


def show():
    # What the task wrote itself is no example of the person's.
    made = set(named_in("WORKROOM_CHANGED_FILES") or [])
    try:
        entries = within(rules, 10, WHOLE)
    except TooLong:
        raise RuntimeError("rules.py does not come to an end when it is read") from None
    trial = Trial(entries, [n for n in every_file() if n not in made])
    seen = gone_through(trial)
    rows = [shown(trial, n, one) for n, one in enumerate(seen)]
    # What it finds in the person's own files is no fault of the rules: it is theirs to read. As much as there is room for.
    for most in (3, 1, 0):
        for row, one in zip(rows, seen):
            if row["can"]:
                row.update(finds=len(one["found"]), found=[f[:300] for f in one["found"][:most]],
                           misses=len(one["missed"]), missed=[m[:200] for m in one["missed"][:most]], left=one["left"])
        said = json.dumps(rows, ensure_ascii=False)
        if len(said.encode("utf-8", "replace")) <= ROOM:
            break
    return said


# ---------------------------------------------------------------- what the files hold, for an agent that writes the rules

def brief(text, most):
    text = " ".join(text.split())
    return text if len(text) <= most else text[:most - 1] + "…"


def row_said(t, r):
    """A row of a table in short, after the place of its first cell; a date with how Excel shows it."""
    cell = lambda c: brief(t.text(r, c), 40) + (f" [{t.format(r, c)}]" if is_date(t.format(r, c)) else "")
    return f"{t.place(r, 1)}: " + " | ".join(cell(c) for c in range(1, min(t.width, 12) + 1)) + (" | …" if t.width > 12 else "")


def table_said(t):
    """(the head of a table, its first and last rows, what it is like): two that are alike need no telling twice."""
    lines = {r: t.words_only(r, []) for r in range(1, min(t.height, 60) + 1)}
    row = max(lines, key=lambda r: (len(lines[r]), -r), default=0)
    titles = [t.text(row, c) for c in sorted(lines[row])] if row else []
    if not any(t.find(title) for title in titles[:12]):
        row, titles = 0, []
    t.missed.clear()
    full = sorted({r for (r, _), cell in t.cells.items() if cell.text.strip()})
    first = [r for r in full if r <= row + 2][:6] if row else full[:3]
    last = [r for r in full[-3:] if r not in first]
    head = f"{len(full)} filled rows, {t.width} columns, " + (f"titles at {t.place(row, 1)}: {', '.join(brief(x, 40) for x in titles[:20])}" if titles
                                                          else "and it is not clear which line holds the titles of its columns")
    ends = tuple(cell.text for (r, _), cell in sorted(t.cells.items()) if full and r == full[-1] and cell.text.strip() and not is_value(cell.text))
    forms = tuple(t.format(row + 1, c) for c in range(1, t.width + 1))
    return head, [row_said(t, r) for r in first] + (["…"] if last and last[0] > first[-1] + 1 else []) + [row_said(t, r) for r in last], (row, tuple(titles), ends, forms)


def cut(line, most):
    """A line of no more than so many bytes: a Chinese letter takes three."""
    held = line.encode("utf-8", "replace")
    return line if len(held) <= most else held[:most - 3].decode("utf-8", "ignore") + "…"


def file_said(name, file, known):
    """What a file holds, in lines. `known`: the tables told of so far, by what they are like."""
    out, tables = [], [t for t in file.tables if filled(t)]
    if file._lines is not None:
        full = [(place, text) for place, text in file.lines if text.strip()]
        out += [f"{place}: {brief(text, 100)}" for place, text in full[:8 if name.lower().endswith(".docx") else 3]]
        if len(full) > len(out):
            out.append(f"… {len(full)} filled lines in all")
    links = file.links
    out += [f"{place} leads to {brief(to, 80)}" for place, to in links[:3]] + ([f"… {len(links)} links in all"] if len(links) > 3 else [])
    for n, t in enumerate(tables):
        if sum(map(len, out)) > 2500:
            out.append(f"… and {len(tables) - n} more tables: {brief(', '.join(x.place(1, 1).split(',')[0] for x in tables[n:]), 200)}")
            break
        called = "" if name.lower().endswith(".csv") else f"sheet {t.name}" if t.name and not t.where else t.place(1, 1)
        head, rows, like = table_said(t)
        if like[1] and like in known:
            out.append(f"{called or 'it'}: the same titles, and names in its last row, as {known[like]}")
            continue
        known[like] = f"{called} of {name}" if called else name
        out += [f"{called}: {head}" if called else head] + rows
    return out + [f"not read of it: {note}" for note in file.notes]


def describe():
    """What the project's files hold, short enough for a message, and how much was left out of it. The kinds an agent has
    no tool to open go first, and then a file of each folder before the second of one."""
    names, order, so_far = every_file(), {}, {}
    for name in names:
        ending = os.path.splitext(name)[1].lower()
        rank = 0 if ending in (".docx", ".xlsx") else 1 if ending == ".csv" else 2 if ending in TEXTS else 3
        alike = (os.path.dirname(name), ending)
        order[name] = (rank, so_far.get(alike, 0))
        so_far[alike] = so_far.get(alike, 0) + 1
    own = sorted((n for n in names if order[n][0] < 3), key=lambda n: (*order[n], n))
    others = [n for n in names if order[n][0] == 3]
    ends, out, room, known, told = time.monotonic() + SECONDS, [], DESCRIBED - 1500, {}, set()
    size = lambda lines: sum(len(line.encode("utf-8", "replace")) + 1 for line in lines)
    for name in own:
        left = ends - time.monotonic()
        if left <= 0 or room < 100:
            break
        before = dict(known)
        try:
            lines = [f"{name}:"] + ["  " + line for line in within(lambda: file_said(name, read(name), known), SECONDS, left)]
        except CannotRead as why:
            lines = [f"{name}: the check cannot read it: {brief(str(why), 200)}"]
        except TooLong:
            known = before
            continue
        except Exception:  # whatever is odd in one file, the others are told of
            known, lines = before, [f"{name}: what it holds could not be told in short"]
        if size(lines) > min(room, DESCRIBED // 4):
            lines = [cut(line, 200) for line in lines]
        if size(lines) > room:  # no reason to leave out what comes after it: a small one may still have room
            known, ends = before, min(ends, time.monotonic() + 10)
            continue
        out, room = out + lines, room - size(lines)
        told.add(name)
    print(f"{len(names)} files in the project, {len(own)} of a kind the check reads.")
    print("\n".join(out))
    rest = [n for n in own if n not in told]
    if rest:
        kinds = sorted({os.path.splitext(n)[1].lower() for n in rest})
        print(f"Left out here, for want of room or time: {len(rest)} more files ({', '.join(f'{sum(n.lower().endswith(k) for n in rest)} {k}' for k in kinds)}), "
              f"such as {', '.join(brief(n, 80) for n in rest[:5])}.")
    if others:
        print(f"Of a kind the check never reads: {len(others)}, such as {', '.join(brief(n, 80) for n in others[:5])}.")


def main(asked):
    if asked == ["--show"]:
        print("SHOWN " + show())
        return 0
    if asked == ["--describe"]:
        describe()
        return 0
    return look(asked)


if __name__ == "__main__":
    for out in (sys.stdout, sys.stderr):
        out.reconfigure(encoding="utf-8", errors="replace")
    try:
        code = main(sys.argv[1:])
    except Exception as e:
        print(f"I could not look: the check itself has a fault ({fault_of(e)}).")
        code = 1
    sys.exit(code)
