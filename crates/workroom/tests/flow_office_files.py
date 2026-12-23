"""The flow check's `office_files` part, in a Workroom of its own: `flow.py WORKROOM --only office_files` runs it
alone. What the parts share is in flowlib.py."""
import io, json, pathlib, zipfile
from flow_same_tools import answered
from flowlib import check, new_repo, record_of, says, step_yaml, workflow_yaml, Workroom

TEXT = "# Launch plan\n\nThe **refill** comes on 5 January.\n\n| Day | Post |\n|---|---|\n| Mon | Hello |\n"
SHEETS = [{"name": "Budget", "formats": {"B": "0.00"}, "rows": [["Item", "Cost"], ["Wax", 120.5], ["Boxes", "€80"], ["Total", "=SUM(B2:B3)"]]}]


def part(file, name):
    with zipfile.ZipFile(io.BytesIO(file.read_bytes())) as z:
        assert z.testzip() is None
        return z.read(name).decode()


# fits: crates/workroom/src/engine/office_files.rs crates/workroom/src/engine/allowed.rs crates/office/src
# seconds: 6
def office_files(base, others):
    """An agent makes a Word document and an Excel workbook from text and rows it gives, with no program of its own: the
    person sees one card, the one for writing a file, with what goes into it. It is a change of a file like any other:
    a no saves nothing, a task that accepts edits asks nothing, and a turn that may change nothing makes none. A file
    the person made is not replaced, and none is put outside the work copy. A quick chat has the tools too."""
    h = Workroom(base / "h-office").start(); others.append(h)
    repo = new_repo(base / "repo-office")
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    make = lambda tool, **args: f"wr make_{tool}_file {json.dumps(args)}"

    def run(*lines, decide=lambda p: {"decision": "allow"}, **how):
        t = h.new_task(project, "\n".join(lines), title=lines[0][:30], start=True, **how)
        v, asked = answered(h, t, decide)
        return t, pathlib.Path(v["task"]["worktree"]), "\n".join(says(v)), asked

    t, work, said, asked = run(make("word", path="out/Launch plan", text=TEXT), make("excel", path="Budget.xlsx", sheets=SHEETS))
    document, sheet = part(work / "out" / "Launch plan.docx", "word/document.xml"), part(work / "Budget.xlsx", "xl/worksheets/sheet1.xml")
    check("Launch plan" in document and "<w:tbl>" in document and "<f>SUM(B2:B3)</f><v>120.5</v>" in sheet,
          "an agent makes a Word document and an Excel workbook, the result of its sum in it", document[:600] + sheet[-600:])
    check("Budget!B4 = 120.5" in said and 'Budget!B3 holds "€80" as words' in said, "it is told what the sum comes to, and which amount no sum counts", said[-900:])
    check([(p["tool"], p["input"]["file_path"]) for p in asked] == [("Write", "out/Launch plan.docx"), ("Write", "Budget.xlsx")]
          and asked[0]["input"]["content"] == TEXT and "Total | =SUM(B2:B3)" in asked[1]["input"]["content"],
          "the person is asked once for each, on the card for writing a file, with what goes into it", json.dumps(asked)[:1500])
    record = [(e["tool"], e["decision"]) for e in record_of(h, t, "permission.answer")]
    check(record == [("Write", "allow")] * 2, "the record has what was allowed", str(record))

    _, work, said, asked = run(make("word", path="No.docx", text="x"), decide=lambda p: {"decision": "deny", "message": "Not now."})
    check(len(asked) == 1 and "Nothing was saved. Not now." in said and not (work / "No.docx").exists(), "a file the person says no to is not made, and the agent hears why", said[-400:])
    t, work, said, asked = run(make("word", path="Yes.docx", text="one"), make("word", path="Yes.docx", text="two"), mode="accept-edits")
    check(not asked and "Made anew: Yes.docx" in said and "two" in part(work / "Yes.docx", "word/document.xml"),
          "a task that accepts edits asks nothing, and the agent makes its own file anew", said[-500:])

    reader = h.ok("POST", "/api/orgs/default/agents", {"name": "Looker", "kind": "claude"})["agent"]["id"]
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("looks", "todo", step_yaml("todo", "To do", "backlog"),
        step_yaml("look", "Looking", "active", agent=reader, access="read", on={"enter": ["start_agent"]}, outcomes={"done": "end"}), step_yaml("end", "End", "done"))})
    reads = h.new_task(project, make("word", path="R.docx", text="x"), title="Reads", workflow="looks")
    h.ok("POST", f"/api/tasks/{reads}/move", {"step": "look"})
    plans = h.new_task(project, make("word", path="R.docx", text="x"), title="Plans", mode="plan", start=True)
    for how, t in (("that only reads", reads), ("in plan mode", plans)):
        v, asked = answered(h, t)
        check(not asked and "Nothing was saved" in "\n".join(says(v)) and not (pathlib.Path(v["task"]["worktree"]) / "R.docx").exists(),
              f"a turn {how} makes no file, and nobody is asked", json.dumps(says(v))[-600:])

    outside = base / "office-outside"; outside.mkdir()
    t, work, _, _ = run("writenow Prices.xlsx the person's own")
    h.prompt(t, "\n".join([make("excel", path="Prices.xlsx", sheets=SHEETS), make("word", path="../../up.docx", text="x"), make("word", path=str(outside / "x.docx"), text="x"),
                           make("word", path=".git/x.docx", text="x"),
                           make("excel", path="Web.xlsx", sheets=[{"name": "S", "rows": [['=WEBSERVICE("http://a.example")']]}])]))
    v, asked = answered(h, t)
    said = "\n".join(says(v))
    check(not asked and said.count("workroom refused") == 5 and "Give yours another name" in said and "person's own" in (work / "Prices.xlsx").read_text()
          and not list(outside.iterdir()) and not (work / "Web.xlsx").exists(),
          "a file made elsewhere is not replaced, none goes outside the work copy or among hidden ones, none reads the web, and nobody is asked", said[-1500:])

    chat = h.ok("POST", "/api/chats", {"prompt": make("word", path="Letter.docx", text="Dear all")})["id"]
    v, asked = answered(h, chat)
    check(len(asked) == 1 and "Dear all" in part(pathlib.Path(v["task"]["worktree"]) / "Letter.docx", "word/document.xml"), "a quick chat makes one too", json.dumps(says(v))[-500:])
