"""The flow check's `documents` part, in a Workroom of its own: `flow.py WORKROOM --only documents` runs it alone.
What the parts share is in flowlib.py."""
import base64, hashlib, io, pathlib, zipfile
from flowlib import check, git, idle, new_repo, record_of, says, Workroom

# Words a person who writes offers and budgets has no use for.
GIT_WORDS = ("git", "commit", "branch", "merge", "conflict", "marker", "<<<")
AT = "/opt/ref/both-versions"


def zip_of(files):
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for name, text in files.items():
            z.writestr(zipfile.ZipInfo(name, (2026, 1, 1, 0, 0, 0)), text)
    return out.getvalue()


def docx(*paragraphs):
    body = "".join(f"<w:p><w:r><w:t>{p}</w:t></w:r></w:p>" for p in paragraphs)
    return zip_of({"[Content_Types].xml": "<Types/>", "word/document.xml": f"<w:document><w:body>{body}</w:body></w:document>"})


def xlsx(*rows):
    cells = "".join(f'<row r="{r}">' + "".join(f'<c r="{chr(65 + c)}{r}" t="inlineStr"><is><t>{v}</t></is></c>' for c, v in enumerate(row)) + "</row>"
                    for r, row in enumerate(rows, 1))
    return zip_of({"xl/workbook.xml": '<workbook><sheets><sheet name="Budget" sheetId="1" r:id="r1"/></sheets></workbook>',
                   "xl/_rels/workbook.xml.rels": '<Relationships><Relationship Id="r1" Target="worksheets/sheet1.xml"/></Relationships>',
                   "xl/worksheets/sheet1.xml": f"<worksheet><sheetData>{cells}</sheetData></worksheet>"})


def put(name, data):
    """The stand-in's line that writes `data` to `name`."""
    return f"putnow {name} {base64.b64encode(data).decode()}"


def digest(data):
    return hashlib.sha256(data).hexdigest()[:12]


# An offer before both changes, with the price of one task, with the date of the other, and with both.
START = docx("Offer", "Price: 100", "Thanks")
PRICE = docx("Offer", "Price: 120", "Thanks")
DATE = docx("Offer", "Price: 100", "Thanks", "Valid until May")
BOTH = docx("Offer", "Price: 120", "Thanks", "Valid until May")
BESIDE = "offer (from Winter offer).docx"


class Desk:
    """A Workroom with projects of documents, and what a person does in it."""

    def __init__(self, base, others, name="documents"):
        self.base, self.others, self.made, self.name = base, others, 0, name
        self.up()

    def up(self, **how):
        self.settings = self.base / f"{self.name}.toml"
        self.h = Workroom(self.base / f"h-{self.name}", {"WORKROOM_CONFIG": str(self.settings)}).start(**how); self.others.append(self.h)

    def project(self, files, plain):
        self.made += 1
        folder = self.base / f"{self.name}-{self.made}"
        folder.mkdir() if plain else new_repo(folder)
        for name, data in files.items():
            (folder / name).write_bytes(data)
        if not plain:
            git(folder, "add", "-A"); git(folder, "commit", "-q", "-m", "files")
        return folder, self.h.ok("POST", "/api/projects", {"path": str(folder), **({"keep_history": True} if plain else {})})

    def task(self, p, title, lines):
        """A task whose agent did `lines`, asked for what it may do and allowed it."""
        t = self.h.new_task(p, "\n".join(lines), title=title, mode="accept-edits", start=True)
        want = lambda v: v["permissions"] or (idle(v) and v["turns"])
        v = self.h.wait(t, want)
        while v["permissions"]:
            self.h.call("POST", f"/api/permissions/{v['permissions'][0]['id']}/answer", {"decision": "allow"})
            v = self.h.wait(t, want)
        return t

    def behind(self, p, first, second):
        """Two tasks start from the same files. The first is finished; gives the second."""
        one, other = self.task(p, "Autumn budget", first), self.task(p, "Winter offer", second)
        status, said = self.h.goes_in(one)
        assert status == 200, said
        return other

    def update(self, t):
        """Update, and the agent's turn after it. Gives the task."""
        n = len(self.h.task(t)["turns"])
        self.h.ok("POST", f"/api/tasks/{t}/update")
        return self.h.wait(t, lambda v: idle(v) and len(v["turns"]) > n)

    def choose(self, t, choices):
        return self.h.call("POST", f"/api/tasks/{t}/versions", {"choices": choices})

    def fetch(self, t, named):
        """The bytes of the version a line of the conversation offers and calls `named`."""
        for e in reversed(self.h.task(t)["events"]):
            for n, g in enumerate(e["data"].get("get") or [] if e["kind"] == "note" else []):
                if named in g["says"]:
                    return base64.b64decode(self.h.ok("GET", f"/api/tasks/{t}/version?note={e['id']}&n={n}")["data"])
        return None

    def clean_up(self, folder, plain):
        """What git does by itself after some weeks: everything no commit or name holds is thrown away."""
        for repo in (self.base / f"h-{self.name}" / "history").glob("*.git") if plain else [folder]:
            git(repo, "reflog", "expire", "--expire=now", "--all"); git(repo, "gc", "-q", "--prune=now")

    def put_out(self):
        """The folders of versions put out for agents now."""
        beside = self.base / f"h-{self.name}-versions"
        return [d.name for d in beside.iterdir()] if beside.exists() else []


def notes(v):
    return [e["data"] for e in v["events"] if e["kind"] == "note"]


def texts(v):
    return [n.get("text", "") for n in notes(v)]


# seconds: 33
def documents(base, others):
    """Two tasks, or a task and the person, change the same file git cannot mark: neither change goes without a word."""
    d = Desk(base, others)
    for plain in (False, True):
        left_alone(d, plain)
        made_of_both(d, plain)
        went_on_with_its_own(d, plain)
    a_spreadsheet(d)
    a_picture(d)
    for plain, first_removed, choice in ((False, True, "agent"), (True, True, "mine"), (False, False, "mine"), (True, False, "agent")):
        one_removed_it(d, plain, first_removed, choice)
    text_and_a_document(d)
    the_persons_own(d)
    kept_their_own(d)
    no_room_for_the_agent(d)
    a_restart(d)


def left_alone(d, plain):
    where = "plain folder" if plain else "git project"
    folder, p = d.project({"offer.docx": START}, plain)
    look = [f"onversions digest {AT}/{n}.docx" for n in
            ("offer (this task's version)", "offer (from the task Autumn budget)", "offer (before both changes)")]
    t = d.behind(p, [put("offer.docx", PRICE)], [put("offer.docx", DATE), *look])
    status, said = d.h.finish(t)
    check(status == 409 and "The task \u201cAutumn budget\u201d changed" in str(said) and "you and the agent" not in said["error"]
          and (folder / "offer.docx").read_bytes() == PRICE,
          f"{where}: finish does not go through, and says which task changed the document, not the person", str(said))
    v = d.update(t)
    turn, asked = v["turns"][-1], [n for n in notes(v) if n.get("ask_versions")]
    check(turn["state"] == "failed" and turn["outcome"] == "Two versions wait for your choice: offer.docx" and len(asked) == 1
          and "The task \u201cAutumn budget\u201d changed offer.docx too" in asked[0]["text"],
          f"{where}: a document the agent left alone is not settled: the person is asked", str(turn) + str(texts(v)))
    said = " ".join(says(v))
    check(all(f": {digest(x)}" in said for x in (DATE, PRICE, START)),
          f"{where}: the agent could read each version and the one before both", said[-600:])
    check("was \u201cPrice: 100\u201d, now \u201cPrice: 120\u201d" in turn["prompt"] and "added \u201cValid until May\u201d" in turn["prompt"],
          f"{where}: it is told what each side changed in the document", turn["prompt"])
    start = next((n for n, x in enumerate(texts(v)) if "The agent is combining" in x), 0)
    check(start and not any(w in x.lower() for x in texts(v)[start:] for w in GIT_WORDS), f"{where}: what the person reads of it has no git words",
          str(texts(v)[start:]))
    status, said = d.h.finish(t)
    shown = said["api"]["versions"][0] if status == 409 else {}
    check("nothing changed. The task \u201cAutumn budget\u201d changed offer.docx too. Choose" in said["error"],
          f"{where}: finish says who changed the document in whole sentences", said["error"])
    check(status == 409 and said["api"]["under_way"] and said["api"]["agent"] and shown["theirs"]["who"] == "From \u201cAutumn budget\u201d"
          and shown["ours"]["who"] == "This task's" and shown["second"] == BESIDE and not shown["you"]
          and d.h.ok("GET", f"/api/tasks/{t}/versions")["versions"] == [shown],
          f"{where}: finish asks for the choice, with whose each version is", str(said))
    check(d.choose(t, {"nothing": "both"})[0] == 409 and d.choose(t, {"offer.docx": "x"})[0] == 400, f"{where}: half a choice settles nothing")
    status, said = d.choose(t, {"offer.docx": "both"})
    v = d.h.wait(t, idle)
    check(status == 200 and v["turns"][-1]["state"] == "done" and d.choose(t, {"offer.docx": "both"})[0] == 409 and d.put_out() == [],
          f"{where}: chosen, nothing waits, and the versions put out for the agent are gone", str(said)[:300] + str(d.put_out()))
    now = d.h.ok("GET", f"/api/tasks/{t}/versions")
    check(not now["versions"] and not now["under_way"], f"{where}: nothing waits, and it says so", str(now))
    status, said = d.h.goes_in(t)
    check(status == 200 and (folder / "offer.docx").read_bytes() == PRICE and (folder / BESIDE).read_bytes() == DATE,
          f"{where}: with both kept, both changes are in the project", f"{said} {sorted(x.name for x in folder.iterdir())}")


def made_of_both(d, plain):
    where = "plain folder" if plain else "git project"
    folder, p = d.project({"offer.docx": START}, plain)
    t = d.behind(p, [put("offer.docx", PRICE)], [put("offer.docx", DATE), "onversions " + put("offer.docx", BOTH)])
    v = d.update(t)
    check(v["turns"][-1]["state"] == "done" and any("The agent made one file of the two versions" in x for x in texts(v)) and d.put_out() == [],
          f"{where}: a document the agent made of both is settled", str(v["turns"][-1]) + str(texts(v)[-4:]))
    status, said = d.h.goes_in(t)
    check(status == 200 and (folder / "offer.docx").read_bytes() == BOTH, f"{where}: and goes in, with both changes", str(said))
    d.clean_up(folder, plain)
    check(d.fetch(t, "Autumn budget") == PRICE and d.fetch(t, "this task's") == DATE,
          f"{where}: both versions it was made of can still be had after finish")


def went_on_with_its_own(d, plain):
    """The agent changes its own version once more and has nothing of the other's in it: that is not both."""
    where = "plain folder" if plain else "git project"
    alone = docx("Offer", "Price: 100", "Thanks", "Valid until May", "Regards")
    folder, p = d.project({"offer.docx": START}, plain)
    t = d.behind(p, [put("offer.docx", PRICE)], [put("offer.docx", DATE), "onversions " + put("offer.docx", alone)])
    v = d.update(t)
    check(v["turns"][-1]["state"] == "failed" and any("does not count" in x for x in texts(v)) and d.fetch(t, "what the agent wrote") == alone,
          f"{where}: a document with nothing of the other version in it is not taken for both", str(texts(v)[-4:]))
    d.choose(t, {"offer.docx": "mine"})
    said = texts(d.h.task(t))
    check(any("nothing to finish" in x for x in said) and not any("then finish" in x for x in said),
          f"{where}: with nothing of its own left, the task says there is nothing to finish", str(said[-3:]))
    status, said = d.h.goes_in(t)
    d.clean_up(folder, plain)
    v = d.h.task(t)
    check(status == 200 and (folder / "offer.docx").read_bytes() == PRICE
          and any("You kept the version from the task \u201cAutumn budget\u201d of offer.docx. This task's version was not kept" in x for x in texts(v)),
          f"{where}: the conversation says which version was kept and whose the other was", str(said) + str(texts(v)[-4:]))
    check(d.fetch(t, "this task's version") == DATE and d.fetch(t, "what the agent wrote") == alone,
          f"{where}: what was not kept can be had after finish and a clean-up of the history")
    kept = [x["kept"] for x in record_of(d.h, t, "task.version")]
    check(kept == ["the version from the task \u201cAutumn budget\u201d"], f"{where}: the choice is in the record", str(kept))


def a_spreadsheet(d):
    was, food = xlsx(["Rent", "100"], ["Food", "50"]), xlsx(["Rent", "100"], ["Food", "60"])
    folder, p = d.project({"budget.xlsx": was}, True)
    t = d.behind(p, [put("budget.xlsx", xlsx(["Rent", "120"], ["Food", "50"]))], [put("budget.xlsx", food)])
    v = d.update(t)
    prompt = v["turns"][-1]["prompt"]
    check("Budget, B1: was 100, now 120" in prompt and "Budget, B2: was 50, now 60" in prompt and v["turns"][-1]["state"] == "failed",
          "a spreadsheet: the agent is told each side's cells, and the person is asked about what it left alone", prompt)
    d.choose(t, {"budget.xlsx": "agent"})
    check(d.h.goes_in(t)[0] == 200 and (folder / "budget.xlsx").read_bytes() == food and d.fetch(t, "Autumn budget") is not None,
          "a spreadsheet: this task's version is kept, and the other can be had")


def a_picture(d):
    png = lambda n: b"\x89PNG\r\n\x1a\n\0" + n
    folder, p = d.project({"logo.png": png(b"0")}, False)
    t = d.behind(p, [put("logo.png", png(b"1"))], [put("logo.png", png(b"2"))])
    waits = lambda v: v["turns"][-1]["state"] == "failed" and d.h.finish(t)[0] == 409
    v = d.update(t)
    check(waits(v), "a picture: the person is asked", str(v["turns"][-1]))
    check(waits(d.update(t)), "a picture: the agent asked again and nothing new, it is still not settled")
    n = len(d.h.task(t)["turns"])
    d.h.prompt(t, "writenow else.txt else")
    v = d.h.wait(t, lambda v: idle(v) and len(v["turns"]) > n)
    asked = [e["data"].get("ask_versions") for e in v["events"] if e["kind"] == "note"]
    check(v["turns"][-1]["state"] == "done" and d.h.finish(t)[0] == 409 and ["logo.png"] in asked[-3:],
          "a picture: a turn about something else has done what it was asked, does not settle it, and the choice is still offered", str([v["turns"][-1], asked]))
    d.h.ok("POST", f"/api/tasks/{t}/discard")
    check(d.put_out() == [] and (folder / "logo.png").read_bytes() == png(b"1"), "a picture: discarded, nothing is left over", str(d.put_out()))


def one_removed_it(d, plain, first_removed, choice):
    """One removes a file the other changed. There is nothing to combine, so the person is asked at once."""
    what = f"{'plain folder' if plain else 'git project'}, {'the first' if first_removed else 'the second'} task removed the file"
    folder, p = d.project({"notes.txt": b"one\n", "a.txt": b"a\n"}, plain)
    change, gone = ["writenow notes.txt two"], ["bash rm notes.txt"]
    t = d.behind(p, *((gone, change) if first_removed else (change, gone)))
    n = len(d.h.task(t)["turns"])
    d.h.ok("POST", f"/api/tasks/{t}/update")
    # An update that is asked for while something of the task still ends comes after that, not with the answer.
    v = d.h.wait(t, lambda v: idle(v) and any(x.get("ask_versions") for x in notes(v)))
    status, said = d.h.finish(t)
    assert status != 409 or "versions" in said["api"], f"finish was refused for something else: {said} {texts(v)[-4:]}"
    shown = said["api"]["versions"][0] if status == 409 else {}
    check(len(v["turns"]) == n and idle(v) and any(x.get("ask_versions") == ["notes.txt"] for x in notes(v)) and status == 409 and not said["api"]["agent"]
          and shown["theirs"]["removed"] is first_removed and shown["ours"]["removed"] is not first_removed and shown["second"] is None,
          f"{what}: the person is asked, and no agent", str(said) + str(texts(v)[-2:]))
    check(shown["says"] == f"The task \u201cAutumn budget\u201d {'removed this file' if first_removed else 'changed this file too'}",
          f"{what}: the words say what the other task did", shown["says"])
    d.choose(t, {"notes.txt": choice})
    status, said = d.h.goes_in(t)
    there = (choice == "mine") is not first_removed
    at = folder / "notes.txt"
    check(status == 200 and at.exists() is there and (not there or at.read_text() == "two\n"), f"{what}: done as chosen", str(said))
    if not there:
        other = "this task's" if choice == "mine" else "Autumn budget"
        check(d.fetch(t, other) == b"two\n", f"{what}: the change that was not kept can be had")


def text_and_a_document(d):
    folder, p = d.project({"offer.docx": START, "both.txt": b"start\n"}, False)
    t = d.behind(p, [put("offer.docx", PRICE), "writenow both.txt first"],
                 [put("offer.docx", DATE), "writenow both.txt second", "onclash both.txt first and second"])
    v = d.update(t)
    turn = v["turns"][-1]
    check("these files have conflicts: both.txt.\n" in turn["prompt"] and "cannot be marked: offer.docx." in turn["prompt"] and turn["state"] == "failed",
          "text and a document: the agent is told of each in its own way, and the person is asked about the document", str(turn)[:900])
    status, said = d.choose(t, {"offer.docx": "both"})
    d.h.wait(t, idle)
    check(status == 200 and d.h.goes_in(t)[0] == 200 and (folder / "both.txt").read_text() == "first and second\n"
          and (folder / "offer.docx").read_bytes() == PRICE and (folder / BESIDE).read_bytes() == DATE, "text and a document: all of both sides is in", str(said)[:300])


def the_persons_own(d):
    """The person changed the document: then, and only then, it says so. In a plain folder they may choose at Finish."""
    folder, p = d.project({"offer.docx": START}, True)
    t = d.task(p, "Winter offer", [put("offer.docx", DATE)])
    (folder / "offer.docx").write_bytes(PRICE)
    status, said = d.h.finish(t)
    shown = said["api"]["versions"][0] if status == 409 else {}
    check(status == 409 and "you and the agent both changed offer.docx" in said["error"] and shown["you"] and said["api"]["agent"]
          and shown["theirs"]["changes"] == ["was \u201cPrice: 100\u201d, now \u201cPrice: 120\u201d"], "the person's own change is called theirs", str(said))
    status, said = d.h.goes_in(t, choices={"offer.docx": "agent"})
    v = d.h.wait(t, lambda v: IN_NOW in texts(v))
    check(status == 200 and (folder / "offer.docx").read_bytes() == DATE and d.fetch(t, "your version") == PRICE
          and any("You kept the agent's version of offer.docx. Your version was not kept" in x for x in texts(v)),
          "chosen at finish, the person's own version can be had back", str(said) + str(texts(v)[-3:]))
    check(said.get("changed", said.get("in_line")), "and it says that the task's work is in the folder", str(texts(v)[-3:]))


IN_NOW = "The task's work is in your folder now."


def kept_their_own(d):
    """The person keeps their own version at Finish. Where the task did nothing else, nothing came into the folder."""
    for more in ([], ["writenow list.txt new"]):
        folder, p = d.project({"offer.docx": START}, True)
        t = d.task(p, "Winter offer", [put("offer.docx", DATE), *more])
        (folder / "offer.docx").write_bytes(PRICE)
        status, said = d.h.goes_in(t, choices={"offer.docx": "mine"})
        nothing_in = lambda now: any("Nothing in your folder changed" in x for x in now)
        now = texts(d.h.wait(t, lambda v: IN_NOW in texts(v) or nothing_in(texts(v))))
        nothing = nothing_in(now)
        check(status == 200 and (folder / "offer.docx").read_bytes() == PRICE and (folder / "list.txt").exists() is bool(more)
              and said.get("changed", said.get("in_line") and bool(more)) is bool(more) and nothing is not bool(more) and (IN_NOW in now) is bool(more),
              f"their own version kept, {'the rest of the task is in the folder' if more else 'nothing of the task is'}, and it says so", f"{said} {now[-3:]}")


def no_room_for_the_agent(d):
    """The turn that is to combine the two waits in line: a choice made meanwhile would leave it nothing to go by."""
    folder, p = d.project({"offer.docx": START}, False)
    t = d.behind(p, [put("offer.docx", PRICE)], [put("offer.docx", DATE)])
    busy = d.h.new_task(p, "sleep 90", title="Busy", start=True)
    d.h.wait(busy, lambda v: v["task"]["state"] == "working")
    d.settings.write_text('[machine]\nturns = "1"\n')
    d.h.ok("POST", f"/api/tasks/{t}/update")
    v = d.h.task(t)
    last = [n for n in notes(v) if n.get("combine")][-1]
    check(v["task"]["line"] and "The task \u201cAutumn budget\u201d changed offer.docx too" in last["text"] and "when its turn comes" in last["text"] and not last["begun"],
          "with no room for the agent, the conversation says who changed the document and that the agent waits", str(last))
    status, said = d.choose(t, {"offer.docx": "both"})
    check(status == 409 and "take it out of the line first" in str(said), "while it waits in line nothing is settled behind its back", str(said))
    d.h.ok("POST", f"/api/tasks/{t}/line/out")
    status, said = d.choose(t, {"offer.docx": "both"})
    d.settings.write_text("")
    d.h.ok("POST", f"/api/tasks/{busy}/stop")
    check(status == 200 and d.h.goes_in(t)[0] == 200 and (folder / "offer.docx").read_bytes() == PRICE and (folder / BESIDE).read_bytes() == DATE,
          "taken out of the line, the person chooses, and both versions go in", str(said)[:300])


def a_restart(d):
    """Workroom is killed while the agent is at it: what it had written by then does not count, and nothing is lost."""
    folder, p = d.project({"offer.docx": START}, False)
    t = d.behind(p, [put("offer.docx", PRICE)], [put("offer.docx", DATE), "onversions " + put("offer.docx", BOTH), "onversions sleep 120"])
    d.h.ok("POST", f"/api/tasks/{t}/update")
    d.h.wait(t, lambda v: sum(e["kind"] == "tool_result" for e in v["events"]) >= 2)
    d.h.kill(); d.up(cut_waits=True)
    v = d.h.wait(t, idle)
    status, said = d.h.finish(t)
    check(status == 409 and said["api"].get("both_changed") == ["offer.docx"] and said["api"]["agent"] and (folder / "offer.docx").read_bytes() == PRICE,
          "after a restart in the middle the document is still not settled", str(said) + str(texts(v)[-3:]))
    status, said = d.choose(t, {"offer.docx": "both"})
    check(status == 200 and d.h.goes_in(t)[0] == 200 and (folder / "offer.docx").read_bytes() == PRICE and (folder / BESIDE).read_bytes() == DATE,
          "and both versions are there to choose from", str(said)[:300])
