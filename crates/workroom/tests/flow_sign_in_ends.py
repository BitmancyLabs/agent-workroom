"""The flow check's `sign_in_ends` part, in a Workroom of its own: `flow.py WORKROOM --only sign_in_ends` runs it alone.
What the parts share is in flowlib.py."""
import datetime, signal, time
from flowlib import check, until, Workroom

DAY = 24 * 3600
iso = lambda ts: datetime.datetime.fromtimestamp(ts, datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.529Z")


# seconds: 5
def sign_in_ends(base, others):
    """The bell tells once of a sign-in that ends in two days, also after a restart, until the person has signed in again."""
    me, settings, clock = base / "ends-home", base / "ends-settings.toml", base / "ends-clock"
    logins = {"claude": me / ".claude", "b": me / "logins" / "b"}

    def signed_in(account, end):
        logins[account].mkdir(parents=True, exist_ok=True)
        (logins[account] / "sign-in-ends").write_text(iso(end))
        (logins[account] / ".credentials.json").write_text(f"made-up sign-in {end}\n")

    now = int(time.time())
    signed_in("claude", now + 2 * DAY); signed_in("b", now + 30 * DAY); clock.write_text("0")
    settings.write_text('[agent]\nkinds = "claude,b"\n[accounts.b]\nkind = "claude"\nlabel = "Second plan"\nlogin_dir = "~/logins/b"\n')
    h = Workroom(base / "h-ends", {"WORKROOM_CONFIG": str(settings), "WORKROOM_TEST_CLOCK_FILE": str(clock), "HOME": str(me)})
    h.env.pop("WORKROOM_AGENT_LOGIN_FILE"); h.start(); others.append(h)
    bell = lambda name: [n for n in h.ok("GET", "/api/notices?org=default")["notices"] if n["kind"] == "sign_in" and name in n["title"]]

    until(lambda: bell("Claude Code"), "the bell to tell of the sign-in")
    told = bell("Claude Code")
    check(len(told) == 1 and told[0]["open"] == "accounts" and not told[0]["read"],
          "an account whose sign-in ends in two days is told of once, by its name, and the entry opens Accounts", str(told))

    # The second account is asked after the first: once it is told of, the look after the restart has been at both.
    h.kill(signal.SIGTERM)
    signed_in("b", now + 2 * DAY)
    h.start()
    until(lambda: bell("Second plan"), "the look after the restart")
    check(bell("Claude Code") == told, "a restart tells nothing again", str(bell("Claude Code")))

    signed_in("claude", now + 30 * DAY)
    clock.write_text("3700")
    until(lambda: bell("Claude Code")[0]["read"], "the entry to count as read after the person signed in again")
    check(len(bell("Claude Code")) == 1 and [n["read"] for n in bell("Second plan")] == [False],
          "the new end is not told of yet, and the other account's entry stays unread", str(bell("")))
