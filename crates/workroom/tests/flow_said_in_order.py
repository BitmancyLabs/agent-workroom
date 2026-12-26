"""The flow check's `said_in_order` part, in a Workroom of its own: `flow.py WORKROOM --only said_in_order` runs it alone.
What the parts share is in flowlib.py, and what this shares with the other checks of a workflow's command is in
flow_command_waits.py."""
import json
from flowlib import check, idle, rested, says, step_yaml
from flow_command_waits import bench

WROTE = "The person wrote:\n\n"
BLUE, GREEN, GREY, PINK = "make it blue", "green after all", "or rather grey", "pink then"
FILE = "words of the file"


# fits: crates/workroom/src/engine/actions/command_wait.rs crates/workroom/src/engine/actions/outcomes.rs crates/workroom/src/engine/actions/mod.rs crates/workroom/src/engine/workflows.rs
# seconds: 45
def said_in_order(base, others):
    """Everything a person said that no agent was told yet (messages, an outcome's words, the note of a move or of running
    a step again) reaches the next agent once, in the order it was said, with what was attached; the one after it is told
    none of it."""
    w = bench(base, others, "so")
    h, flow, new, hold, let_go, stands, piece = w.h, w.flow, w.new, w.hold, w.let_go, w.stands, w.piece
    test, on = ['run_command: { run: ["echo", "tested"], timeout: 60 }', "start_agent"], {"failed": "bad", "on": "next"}
    flow("order",
         step_yaml("inbox", "Inbox", "waiting", on={"comment": ["move_to: go"]}, outcomes={"changes": "talk"}),
         step_yaml("talk", "Talks", "active", on={"enter": test, "comment": test}, outcomes=on),
         # A message to this one takes the command's place, and starts the agent itself.
         step_yaml("go", "Works", "active", on={"enter": test}, outcomes=on),
         step_yaml("next", "Next", "active", on={"enter": ["start_agent"]}),
         step_yaml("rest", "Rests", "waiting"), step_yaml("shelf", "Shelf", "waiting"), w.bad, w.end)
    flow("room", step_yaml("inbox", "Inbox", "waiting", on={"comment": ["move_to: sort"]}),
         # The move a message sets off goes into a full step; the workflow's next one waits for room.
         step_yaml("sort", "Sorting", "active", on={"enter": ["move_to: desk"]}),
         step_yaml("desk", "Desk", "active", max_items=1, on={"enter": ["start_agent"]}),
         step_yaml("next", "Next", "active", on={"enter": ["start_agent"]}), step_yaml("rest", "Rests", "waiting"), w.end)

    def write(t, text, *files):
        h.prompt(t, f"{text}\ntold", attachments=[{"name": n, "text": x} for n, x in files])

    def ran(title, workflow="order"):
        """An item an agent worked on before, at rest."""
        t = new(title, workflow, "say hello", go="next")
        h.wait(t, lambda v: idle(v) and v["turns"] and rested(v))
        h.move(t, "inbox")
        return t

    def blue(title, *files):
        """One whose command waits with a message."""
        t = ran(title)
        h.move(t, "talk"); stands(t)
        write(t, BLUE, *files); stands(t)
        return t

    def again(t, note, step="talk"):
        h.move(t, step, again=True, message=note)
        stands(t)

    stop = lambda t: h.ok("POST", f"/api/tasks/{t}/stop")
    reran = lambda note, step="Talks": f'The person ran the step "{step}" again: {note}'

    def told(t, turns):
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) >= turns and rested(v), secs=60)
        heard = [x for x in says(v) if x.startswith("told: ")]
        return len(v["turns"]), heard[-1].replace(" | ", "\n") if heard else ""

    def once(t, what, *parts, file=False):
        """The next agent is told `parts` once each, in this order, and the one after it none of them."""
        n, last = told(t, 2)
        at = [last.find(x) for x in parts]
        words = [x.split("\n")[-1].split(": ")[-1] for x in parts] + [FILE] * file
        check(n == 2 and -1 not in at and at == sorted(at) and all(last.count(x) == 1 for x in words), what, json.dumps([n, at, last]))
        check(WROTE + WROTE not in last and WROTE + "\n" not in last and not last.endswith(WROTE.strip()), f"{what}: no heading stands empty or twice", last)
        h.move(t, "rest")
        write(t, "thanks")
        n, last = told(t, 3)
        check(n == 3 and "thanks" in last and not any(x in last for x in words), f"{what}: the agent after it is not told it again", last)

    def no_stop():
        holder = hold()
        rerun, moved, further, four = blue("Run again"), blue("Moved"), blue("A further message", ("list.txt", FILE)), blue("Four")
        again(rerun, GREEN)
        h.move(moved, "next", message=GREEN)
        again(further, GREEN)
        write(further, GREY); stands(further)
        again(four, GREEN)
        write(four, GREY); stands(four)
        again(four, PINK)
        let_go(holder)
        once(rerun, "a message, then the step run again with a note", WROTE + BLUE, reran(GREEN))
        once(moved, "a message, then a move with a note", WROTE + BLUE, f'The person moved the item from "Talks" to "Next": {GREEN}')
        once(further, "a message with a file, a note and a further message", WROTE + BLUE, reran(GREEN), WROTE + GREY, file=True)
        once(four, "a message, a note, a message and a note", WROTE + BLUE, reran(GREEN), WROTE + GREY, reran(PINK))
    piece("in order without a stop", no_stop)

    def with_stop():
        holder = hold()
        three = ran("Three and a stop")
        h.ok("POST", f"/api/tasks/{three}/outcome", {"word": "changes", "message": GREY}); stands(three)
        write(three, BLUE); stands(three)
        again(three, GREEN)
        stop(three)
        # The message goes on to a step that takes none itself.
        later = ran("A further message after a stop")
        write(later, BLUE); stands(later)
        stop(later)
        again(later, GREEN, "go")
        write(later, GREY)
        let_go(holder)
        h.move(three, "next")
        once(three, "an outcome's words, a message, a note and a stop", f"The person chose changes: {GREY}", WROTE + BLUE, reran(GREEN))
        once(later, "a message, a stop, a note and a further message", BLUE, reran(GREEN, "Works"), GREY)
    piece("in order with a stop", with_stop)

    def no_agent():
        holder = hold()
        t = blue("To steps with no agent", ("list.txt", FILE))
        h.move(t, "rest", message=GREEN)
        h.move(t, "shelf", message=PINK)
        h.move(t, "next")
        let_go(holder)
        once(t, "a message with a file and two notes on the way through steps that start no agent",
             WROTE + BLUE, f'to "Rests": {GREEN}', f'to "Shelf": {PINK}', file=True)
    piece("in order through steps with no agent", no_agent)

    def room():
        first, t = ran("Has the place", "room"), ran("Waits for room", "room")
        h.move(first, "desk")
        h.wait(first, lambda v: idle(v) and len(v["turns"]) == 2 and rested(v))
        write(t, BLUE)
        h.wait(t, lambda v: rested(v) and v["task"]["line"])
        h.move(t, "desk", message=GREEN)
        once(t, "a message that waited for room, then a move with a note", WROTE + BLUE, f'to "Desk": {GREEN}')
    piece("in order after a wait for room", room)
