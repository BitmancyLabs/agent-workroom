"""The flow check's `news` part, in a Workroom of its own: `flow.py WORKROOM --only news` runs it alone.
What the parts share is in flowlib.py."""
import json
import pathlib
import signal
import sqlite3
from flowlib import check, new_repo, Workroom

FOLDER = pathlib.Path(__file__).resolve().parent.parent / "src" / "news"
# Each entry is a file whose name is its id, at the top or in its version's folder; newest first is by the date and
# time each says, then by id.
NEWS = sorted(({"highlight": False, **json.loads(p.read_text(encoding="utf-8")), "id": p.stem,
                "version": "" if p.parent == FOLDER else p.parent.name}
               for p in FOLDER.rglob("*.json") if p.name != "release.json"),
              key=lambda e: (e["date"], e["time"], e["id"]), reverse=True)
VERSIONS = sorted((json.loads(p.read_text(encoding="utf-8")) for p in FOLDER.glob("*/release.json")),
                  key=lambda r: [int(n) for n in r["version"].split(".")], reverse=True)


def news(base, others):
    """What's new: a new install tells nothing (all of it is new to the person); after an update the first start tells
    what is new since the last one with one notice behind the bell, which opens the What's new window; a start with
    nothing new tells nothing; and GET /api/news lists every entry, newest first, with the versions and which entries
    the person has not seen (what an unread notice tells of)."""
    home, repo = base / "h-news", new_repo(base / "repo-news")
    h = Workroom(home)
    h.start(); others.append(h)

    def news_notices():
        return [n for n in h.ok("GET", "/api/notices")["notices"] if n["kind"] == "news"]

    def restart(forget=()):
        """Stop, forget that some entries were told (as an older Workroom that never had them would), start again."""
        h.kill(signal.SIGTERM)
        con = sqlite3.connect(home / "workroom.db")
        for i in forget:
            con.execute("DELETE FROM news_told WHERE id = ?", (i,))
        con.commit(); con.close()
        h.start()

    def unseen():
        return [e["id"] for e in h.ok("GET", "/api/news")["entries"] if e["unseen"]]

    view = h.ok("GET", "/api/news")
    got = view["entries"]
    check(got == [{**e, "unseen": False} for e in NEWS],
          "each entry has what its file says, its kind, whether it is a highlight and its version; a new install has seen all", str(got)[:300])
    check(view["versions"] == [{k: r[k] for k in ("version", "date", "time")} for r in VERSIONS],
          "GET /api/news lists the versions with their date and time, newest first", str(view["versions"])[:300])
    check([e["id"] for e in got] == [e["id"] for e in NEWS] and all(e["title"] and e["body"] and e["date"] for e in got)
          and [e["date"] for e in got] == sorted((e["date"] for e in got), reverse=True),
          "GET /api/news lists every entry of the program's list, each with a date, a title and words, newest first", str(got)[:300])
    check(news_notices() == [], "a new install tells nothing as news: what is there is all new to the person")

    # An install in use: something made, then an update brings one entry it has not told.
    h.ok("POST", "/api/projects", {"path": str(repo)})
    h.ok("POST", "/api/chats", {"prompt": "say hello"})
    restart(forget=[NEWS[0]["id"]])
    told = news_notices()
    check(len(told) == 1 and told[0]["title"] == f"What's new: {NEWS[0]['title']}" and told[0]["body"] == NEWS[0]["body"]
          and told[0]["open"] == "news" and told[0]["read"] is False and told[0]["key"] == f"news-{NEWS[0]['id']}",
          "after an update, the first start tells the one new entry with one unread notice that opens What's new", str(told))

    restart()
    check(len(news_notices()) == 1, "a start with nothing new tells nothing more", str(news_notices()))
    check(unseen() == [NEWS[0]["id"]], "the entry its unread notice tells of is not seen yet, after another start too", str(unseen()))

    # Several entries since the last look are one notice that names them all, not one each.
    h.ok("POST", "/api/notices/read", {"all": True})
    check(unseen() == [], "once its notice is read, the entry is seen", str(unseen()))
    restart(forget=[e["id"] for e in NEWS[:2]])
    check(unseen() == [e["id"] for e in NEWS[:2]], "each entry a notice of several tells of is not seen yet", str(unseen()))
    told = news_notices()
    check(len(told) == 2 and told[0]["title"] == "What's new: 2 changes since you last looked"
          and told[0]["body"] == " · ".join(e["title"] for e in NEWS[:2]) and told[0]["read"] is False and told[1]["read"] is True,
          "several new entries are one notice that names each, newest first", str(told))

    # An install from before the list (nothing told, items there) hears of all of it once.
    restart(forget=[e["id"] for e in NEWS])
    told = news_notices()
    check(len(told) == 3 and told[0]["title"] == f"What's new: {len(NEWS)} changes since you last looked",
          "an install from before the list hears of every entry once", str(told[:1]))
    restart()
    check(len(news_notices()) == 3, "and is not told again at the next start")
    h.ok("POST", "/api/notices/clear", {"all": True})
    check(unseen() == [], "a notice cleared without being read leaves nothing unseen: the bell has nothing of it either", str(unseen())[:300])

    # An install from before the list that made no item yet, but was set up (a project, an organization of its own):
    # it is not a new install, and hears of every entry once too.
    for name, what, setup in (("project", "a project", lambda u: u.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-news-used"))})),
                              ("organization", "an organization", lambda u: u.ok("POST", "/api/orgs", {"name": "Newsroom"}))):
        uhome = base / f"h-news-{name}"
        u = Workroom(uhome, extra_env={"WORKROOM_CONFIG": str(base / f"news-{name}" / "settings.toml")})
        u.start(); others.append(u)
        setup(u)
        check(u.ok("GET", "/api/state")["tasks"] == [], f"the install with {what} has made no item")
        u.kill(signal.SIGTERM)
        con = sqlite3.connect(uhome / "workroom.db")
        con.execute("DELETE FROM news_told")
        con.commit(); con.close()
        u.start()
        told = [n for n in u.ok("GET", "/api/notices")["notices"] if n["kind"] == "news"]
        check(len(told) == 1 and told[0]["title"] == f"What's new: {len(NEWS)} changes since you last looked",
              f"an install from before the list with {what} and no item hears of every entry once", str(told[:1]))
