"""The flow check's `taken_apart` part, in a Workroom of its own: `flow.py WORKROOM --only taken_apart` runs it alone.
What the parts share is in flowlib.py."""
# fits: crates/workroom/src/engine/moved.rs crates/workroom/src/engine/versions.rs crates/worktree/src/clash.rs
from flowlib import check, git, idle, record_of
from flow_documents import Desk, docx, GIT_WORDS, notes, put, texts, zip_of

OLD, NEW = "The figure for the north is 4,100.", "The figure for the north is 4,700."
CHAPTERS = [
    ["Chapter 1", "Sales rose in every region this autumn.", "The south did best of all."],
    ["Chapter 2", "The new shop opened in October.", "It has nine people and a terrace."],
    ["Chapter 3", OLD, "It is the third year in a row that it grew."],
    ["Chapter 4", "Next year begins with a fair in Leipzig.", "Thanks to everyone who helped."]]
FIXED = ["Chapter 3", NEW, CHAPTERS[2][2]]


def md(*lines):
    return ("\n\n".join(lines) + "\n").encode()


def whole(change=None):
    return [change(p) if change else p for c in CHAPTERS for p in c]


def edited():
    return whole(lambda p: NEW if p == OLD else p)


def sheets(**named):
    """A workbook with these sheets, each a list of rows."""
    names = list(named)
    cells = lambda rows: "".join(f'<row r="{r}">' + "".join(f'<c r="{chr(65 + c)}{r}" t="inlineStr"><is><t>{v}</t></is></c>' for c, v in enumerate(row)) + "</row>"
                                 for r, row in enumerate(rows, 1))
    return zip_of({"xl/workbook.xml": "<workbook><sheets>" + "".join(f'<sheet name="{n}" sheetId="{i}" r:id="r{i}"/>' for i, n in enumerate(names, 1)) + "</sheets></workbook>",
                   "xl/_rels/workbook.xml.rels": "<Relationships>" + "".join(f'<Relationship Id="r{i}" Target="worksheets/sheet{i}.xml"/>' for i in range(1, len(names) + 1)) + "</Relationships>",
                   **{f"xl/worksheets/sheet{i}.xml": f"<worksheet><sheetData>{cells(named[n])}</sheetData></worksheet>" for i, n in enumerate(names, 1)}})


def parts(end, make):
    """What a task does that splits the report into a file for each chapter."""
    return [*[put(f"chapter-{n}.{end}", make(*c)) for n, c in enumerate(CHAPTERS, 1)], f"helper rm report.{end}"]


def settled(v, words):
    """Its turn ended well, nobody was asked, and the conversation says where the change is now."""
    said = texts(v)
    return v["turns"][-1]["state"] == "done" and any(words in x for x in said) and not any(n.get("ask_versions") for n in notes(v))


def plainly(v):
    start = next((n for n, x in enumerate(texts(v)) if "The agent is " in x), 0)
    return start and not any(w in x.lower() for x in texts(v)[start:] for w in GIT_WORDS)


# seconds: 30
def taken_apart(base, others):
    """One task splits, renames or merges a file while another edits it: the edit ends up where the text went."""
    d = Desk(base, others, "apart")
    for plain in (False, True):
        split_while_edited(d, plain, "docx", docx)
        edited_while_split(d, plain)
        not_brought_over(d, plain)
    split_while_edited(d, False, "md", md)
    another_name(d)
    for ours in (False, True):
        gave_half_away(d, ours)
    two_into_one(d)
    its_own_all_along(d)
    a_sentence_removed(d)
    really_removed(d)
    sheets_became_files(d)
    marked_text(d)
    a_restart(d)


def split_while_edited(d, plain, end, make):
    """The project has the file split by the time the task that edited it comes."""
    where, report = f"{'plain folder' if plain else 'git project'}, {end}", f"report.{end}"
    folder, p = d.project({report: make(*whole())}, plain)
    t = d.behind(p, parts(end, make), [put(report, make(*edited())), "onversions " + put(f"chapter-3.{end}", make(*FIXED))])
    status, said = d.h.finish(t)
    if plain:
        shown = said["api"]["versions"][0]
        check(status == 409 and said["api"]["agent"] and sorted(shown["went"]) == [f"chapter-{n}.{end}" for n in range(1, 5)] and shown["ours"]["changes"],
              f"{where}: Finish says where the text of the split file is, and offers the agent", str(said)[:600])
    v = d.update(t)
    prompt = v["turns"][-1]["prompt"]
    check(f"was \u201c{OLD}\u201d, now \u201c{NEW}\u201d" in prompt and f"chapter-3.{end}" in prompt and "(before both changes)" in prompt,
          f"{where}: the agent is told what changed and where the text is now", prompt)
    check(settled(v, f"This task's change to {report} is now in chapter-3.{end}. {report} stays removed.") and (not plain or plainly(v)),
          f"{where}: the change is in the new file, and nobody was asked", str(v["turns"][-1]["outcome"]) + str(texts(v)[-4:]))
    status, said = d.h.finish(t)
    check(status == 200 and not (folder / report).exists() and (folder / f"chapter-3.{end}").read_bytes() == make(*FIXED)
          and (folder / f"chapter-1.{end}").read_bytes() == make(*CHAPTERS[0]) and d.fetch(t, "this task's version") == make(*edited()),
          f"{where}: finished, the figure is right in its chapter, the old file stays away and can still be had", str(said)[:300])
    kept = [x["kept"] for x in record_of(d.h, t, "task.version")]
    check(kept == [f"its change, now in chapter-3.{end}"], f"{where}: the record says where it went", str(kept))


def edited_while_split(d, plain):
    """The other way round: the task split the file, and the project has the edit."""
    where = "plain folder" if plain else "git project"
    folder, p = d.project({"report.docx": docx(*whole())}, plain)
    t = d.behind(p, [put("report.docx", docx(*edited()))], [*parts("docx", docx), "onversions " + put("chapter-3.docx", docx(*FIXED))])
    v = d.update(t)
    check(settled(v, "The change from the task \u201cAutumn budget\u201d to report.docx is now in chapter-3.docx. report.docx stays removed."),
          f"{where}: another task's change to a file this one split is in the chapter", str(v["turns"][-1]["outcome"]) + str(texts(v)[-4:]))
    status, said = d.h.finish(t)
    check(status == 200 and not (folder / "report.docx").exists() and (folder / "chapter-3.docx").read_bytes() == docx(*FIXED)
          and d.fetch(t, "Autumn budget") == docx(*edited()), f"{where}: and goes in that way", str(said)[:300])


def not_brought_over(d, plain):
    """The agent ends its turn without it: the person is asked, with what each choice means."""
    where = "plain folder" if plain else "git project"
    folder, p = d.project({"report.docx": docx(*whole())}, plain)
    both = ["Chapter 3", OLD, NEW, CHAPTERS[2][2]]
    t = d.behind(p, parts("docx", docx), [put("report.docx", docx(*edited())), "onversions " + put("chapter-3.docx", docx(*both))])
    v = d.update(t)
    now = d.h.ok("GET", f"/api/tasks/{t}/versions")
    shown = now["versions"][0]
    check(v["turns"][-1]["state"] == "failed" and any("does not count as brought over" in x and "still in them" in x for x in texts(v))
          and now["agent"] and len(shown["went"]) == 4 and shown["theirs"]["removed"] and (not plain or plainly(v)),
          f"{where}: the new figure beside the old one does not count, and the person is asked", str(texts(v)[-4:]) + str(now)[:400])
    status, said = d.choose(t, {"report.docx": "agent"})
    said = texts(d.h.wait(t, idle))
    check(status == 200 and any("You kept this task's version of report.docx." in x and "there twice now" in x and "chapter-3.docx" in x for x in said),
          f"{where}: the changed one kept, it says that the text is there twice", str(said[-3:]))
    check(d.h.finish(t)[0] == 200 and (folder / "report.docx").read_bytes() == docx(*edited()), f"{where}: and that is what goes in")


def another_name(d):
    folder, p = d.project({"report.docx": docx(*whole())}, False)
    renamed = ["Report of the autumn", *whole()]
    fixed = ["Report of the autumn", *edited()]
    t = d.behind(p, [put("final.docx", docx(*renamed)), "helper rm report.docx"], [put("report.docx", docx(*edited())), "onversions " + put("final.docx", docx(*fixed))])
    v = d.update(t)
    check(settled(v, "This task's change to report.docx is now in final.docx.") and d.h.finish(t)[0] == 200
          and (folder / "final.docx").read_bytes() == docx(*fixed) and not (folder / "report.docx").exists(),
          "given another name and changed a little: the change follows it", str(texts(v)[-4:]))


def gave_half_away(d, ours):
    """The file keeps its name, and half its chapters went to a new one."""
    who = "this task" if ours else "another task"
    first, rest = whole()[:6], whole()[6:]
    fixed = [NEW if p == OLD else p for p in rest]
    folder, p = d.project({"report.docx": docx(*whole())}, False)
    split, edit = [put("report.docx", docx(*first)), put("second-half.docx", docx(*rest))], [put("report.docx", docx(*edited()))]
    right = ["onversions " + put("second-half.docx", docx(*fixed)), "onversions " + put("report.docx", docx(*first))]
    t = d.behind(p, edit, [*split, *right]) if ours else d.behind(p, split, [*edit, *right])
    v = d.update(t)
    whose = "The change from the task \u201cAutumn budget\u201d" if ours else "This task's change"
    check(settled(v, f"{whose} to report.docx is now in second-half.docx.") and "Part of the text of report.docx is now in second-half.docx" in v["turns"][-1]["prompt"],
          f"{who} gave half of it away: the change is in the new file, and nobody was asked", str(v["turns"][-1]["outcome"]) + str(texts(v)[-4:]))
    status, said = d.h.finish(t)
    check(status == 200 and (folder / "report.docx").read_bytes() == docx(*first) and (folder / "second-half.docx").read_bytes() == docx(*fixed),
          f"{who} gave half of it away: both files are right", str(said)[:300])


def two_into_one(d):
    a, b = docx(*whole()[:6]), docx(*whole()[6:])
    both = ["Everything", *whole()]
    fixed = ["Everything", *edited()]
    folder, p = d.project({"one.docx": a, "two.docx": b}, False)
    t = d.behind(p, [put("all.docx", docx(*both)), "helper rm one.docx two.docx"],
                 [put("two.docx", docx(*[NEW if x == OLD else x for x in whole()[6:]])), "onversions " + put("all.docx", docx(*fixed))])
    v = d.update(t)
    check(settled(v, "This task's change to two.docx is now in all.docx.") and d.h.finish(t)[0] == 200 and (folder / "all.docx").read_bytes() == docx(*fixed),
          "two files put into one: the change is in that one", str(texts(v)[-4:]))


def its_own_all_along(d):
    """The text went into a file that had the added line for its own part before: that line is not this change."""
    line = "Approved by the board in March."
    own = ["Handbook", line]
    for brings in (True, False):
        folder, p = d.project({"report.md": md(*whole()), "handbook.md": md(*own)}, False)
        does = put("handbook.md", md(*own, *whole(), line)) if brings else "writenow notes.txt looked"
        t = d.behind(p, [put("handbook.md", md(*own, *whole())), "helper rm report.md"],
                     [put("report.md", md(*whole(), line)), "onversions " + does])
        v = d.update(t)
        if brings:
            check(settled(v, "This task's change to report.md is now in handbook.md."), "a line its new file had for itself, and has twice now, came over", str(texts(v)[-4:]))
        else:
            check(v["turns"][-1]["state"] == "failed" and any("does not count as brought over" in x for x in texts(v)),
                  "a line its new file had for itself all along is not taken for the change", str(texts(v)[-4:]))


def a_sentence_removed(d):
    """An edit that only takes a sentence away: it has to go from the new file too."""
    gone = [p for p in whole() if p != OLD]
    for brings in (True, False):
        folder, p = d.project({"report.docx": docx(*whole())}, False)
        does = ["onversions " + put("chapter-3.docx", docx("Chapter 3", CHAPTERS[2][2]))] if brings else ["onversions writenow notes.txt looked"]
        t = d.behind(p, parts("docx", docx), [put("report.docx", docx(*gone)), *does])
        v = d.update(t)
        if brings:
            check(settled(v, "This task's change to report.docx is now in chapter-3.docx."), "a sentence taken away is gone from the chapter too", str(texts(v)[-4:]))
        else:
            check(v["turns"][-1]["state"] == "failed" and any("still in them" in x for x in texts(v)), "a sentence still there is not taken for removed", str(texts(v)[-4:]))


def really_removed(d):
    """The text is nowhere: the person is asked at once, sees what would be lost, and may have the agent look."""
    folder, p = d.project({"report.docx": docx(*whole()), "notes.md": b"Notes\n"}, False)
    t = d.behind(p, ["helper rm report.docx", "writenow other.md something else"],
                 [put("report.docx", docx(*edited())), "onversions writenow notes.md The north: 4,700."])
    n = len(d.h.task(t)["turns"])
    d.h.ok("POST", f"/api/tasks/{t}/update")
    v, now = d.h.task(t), d.h.ok("GET", f"/api/tasks/{t}/versions")
    shown = now["versions"][0]
    check(len(v["turns"]) == n and idle(v) and not now["agent"] and now["look"] and shown["went"] is None
          and shown["ours"]["changes"] == [f"was \u201c{OLD}\u201d, now \u201c{NEW}\u201d"], "really removed: the person is asked at once, and sees what changed", str(now)[:500])
    d.h.ok("POST", f"/api/tasks/{t}/update", {"look": True})
    v = d.h.wait(t, lambda v: idle(v) and len(v["turns"]) > n)
    check("Workroom did not find their text in other files" in v["turns"][-1]["prompt"] and settled_after_look(v, "This task's change to report.docx is now in notes.md."),
          "had it look: what the agent brought into another file counts", str(v["turns"][-1]["outcome"]) + str(texts(v)[-4:]))
    check(d.h.finish(t)[0] == 200 and not (folder / "report.docx").exists() and "4,700" in (folder / "notes.md").read_text(), "and goes in")

    folder, p = d.project({"report.docx": docx(*whole())}, False)
    t = d.behind(p, ["helper rm report.docx"], [put("report.docx", docx(*edited()))])
    d.h.ok("POST", f"/api/tasks/{t}/update")
    n = len(d.h.task(t)["turns"])
    d.h.ok("POST", f"/api/tasks/{t}/update", {"look": True})
    v = d.h.wait(t, lambda v: idle(v) and len(v["turns"]) > n)
    check(v["turns"][-1]["state"] == "failed" and d.h.ok("GET", f"/api/tasks/{t}/versions")["versions"], "it found no place: the person is asked again", str(texts(v)[-3:]))


def settled_after_look(v, words):
    return v["turns"][-1]["state"] == "done" and any(words in x for x in texts(v))


def sheets_became_files(d):
    rent, food = [["Rent", "January", "100"], ["Rent", "February", "110"]], [["Food", "January", "50"], ["Food", "February", "55"]]
    more = [["Food", "January", "50"], ["Food", "February", "65"]]
    folder, p = d.project({"budget.xlsx": sheets(Rent=rent, Food=food)}, True)
    t = d.behind(p, [put("rent.xlsx", sheets(Rent=rent)), put("food.xlsx", sheets(Food=food)), "helper rm budget.xlsx"],
                 [put("budget.xlsx", sheets(Rent=rent, Food=more)), "onversions " + put("food.xlsx", sheets(Food=more))])
    v = d.update(t)
    check(settled(v, "This task's change to budget.xlsx is now in food.xlsx.") and "Food, C2: was 55, now 65" in v["turns"][-1]["prompt"] and d.h.finish(t)[0] == 200
          and (folder / "food.xlsx").read_bytes() == sheets(Food=more) and not (folder / "budget.xlsx").exists(),
          "a spreadsheet whose sheets became files: the cell is right in its file", str(texts(v)[-4:]))


def marked_text(d):
    """Git follows the larger part of a text by itself. A change in the smaller part it marks in the wrong file."""
    big, small = whole()[:9], whole()[9:]
    changed = [p.replace("Leipzig", "Vienna") for p in whole()]
    folder, p = d.project({"report.md": md(*whole())}, False)
    t = d.behind(p, [put("part-1.md", md(*big)), put("part-2.md", md(*small)), "helper rm report.md"], [put("report.md", md(*changed))])
    n = len(d.h.task(t)["turns"])
    d.h.ok("POST", f"/api/tasks/{t}/update")
    v = d.h.wait(t, lambda v: idle(v) and len(v["turns"]) > n)
    prompt = v["turns"][-1]["prompt"]
    check("these files have conflicts: part-1.md" in prompt and "is now in part-2.md. A change the other side made in that part belongs there" in prompt,
          "a text split in two, changed in the smaller part: the agent is told where that part is", prompt[:900])


def a_restart(d):
    """Workroom is killed after the agent wrote the chapter and before its turn ended: nothing is settled by that."""
    folder, p = d.project({"report.docx": docx(*whole())}, False)
    t = d.behind(p, parts("docx", docx), [put("report.docx", docx(*edited())), "onversions " + put("chapter-3.docx", docx(*FIXED)), "onversions helper sleep 120"])
    d.h.ok("POST", f"/api/tasks/{t}/update")
    d.h.wait(t, lambda v: sum(e["kind"] == "tool_result" for e in v["events"]) >= 2)
    d.h.kill(); d.up(cut_waits=True)
    v = d.h.wait(t, idle)
    status, said = d.h.finish(t)
    check(status == 409 and said["api"].get("both_changed") == ["report.docx"] and said["api"]["agent"] and not (folder / "report.docx").exists(),
          "after a restart in the middle it is still open", str(said)[:400] + str(texts(v)[-3:]))
    status, said = d.choose(t, {"report.docx": "mine"})
    check(status == 200 and d.fetch(t, "this task's version") == docx(*edited()), "left removed, the change can still be had", str(said)[:300])
