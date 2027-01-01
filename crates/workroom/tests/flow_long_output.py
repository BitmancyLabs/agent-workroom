"""The flow check's `long_output` part: what is kept of a check that prints much. `flow.py WORKROOM --only long_output` runs
it alone."""
# fits: crates/workroom/src/engine/check.rs crates/workroom/src/engine/letters.rs crates/workroom/src/engine/check_fix.rs
import json, re
from flowlib import check, until
from flow_heavy_commands import bench


# seconds: 15
def long_output(base, others):
    """The end of a check's long output says how much came before it, all of it, and its letters are as they were printed,
    wherever a read of it ended."""
    w = bench(base, others, "long-output")
    h, p = w.h, w.p

    def printed(title, python):
        """What is kept of the output of a check that runs this program."""
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": f"python3 -c {json.dumps(python)}", "fix_rounds": 0})
        t = w.written(title)
        until(lambda: w.state(t) not in (None, "", "running"), f"the check of {title}")
        return h.task(t)["check"]["output"]

    out = printed("Long", "for i in range(100000): print('%09d' % i)")
    said = re.match(r"… \((\d+) bytes before this not shown\)\n", out)
    shown = out[said.end():] if said else out
    check(said and int(said[1]) + len(shown) == 1_000_000 and shown.endswith("000099999\n") and out.count("not shown") == 1,
          "what is left out of a long output is counted whole, and said once", json.dumps([out[:60], len(shown)]))
    # Each letter takes two bytes, and one byte before them puts every read's end in the middle of one.
    out = printed("Umlauts", "print('a' + chr(228) * 9000)")
    check("\ufffd" not in out and out.count("ä") == 9000, "letters of two bytes are kept whole", json.dumps([out.count("\ufffd"), len(out)]))
