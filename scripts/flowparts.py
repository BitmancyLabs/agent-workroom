"""The parts of the flow check, each found from its own file, crates/workroom/tests/flow_NAME.py. No list holds them, so two
changes that each add a part touch no line in common.

A part is a function at the top of such a file that nothing in the file uses: flow.py calls it. A file holds the part of
its own name, and may hold more. The line `# seconds: N` right above a part says how long it takes (side_by_side.py),
which gives its place in the order and its share.

The files are read as text, not imported: they import flowlib.py, which wants the program's path.
"""
import ast, functools
from side_by_side import SECONDS, UNLISTED

# flow.py runs these two itself, one after the other in one Workroom: the first walk.
FIRST_WALK = ("flow_walk.py", "flow_adding.py")


@functools.cache
def flow_parts(folder):
    """Each part with its file's name (without .py) and its seconds; and each file whose parts cannot be told, with why.
    Something in such a file would not run and nobody would hear of it, so whoever reads this must fail on one."""
    parts, lost = {}, {}
    for path in sorted(folder.glob("flow_*.py")):
        if path.name in FIRST_WALK:
            continue
        text = path.read_text(errors="replace")
        try:
            tree = ast.parse(text)
        except (SyntaxError, ValueError) as e:
            lost[path.name] = f"it cannot be read as Python: {e}"
            continue
        lines, used = text.split("\n"), {n.id for n in ast.walk(tree) if isinstance(n, ast.Name)}
        here = [f for f in tree.body if isinstance(f, ast.FunctionDef) and f.name not in used]
        said = {f.name: SECONDS.fullmatch(lines[f.lineno - 2]) for f in here}
        if path.stem[5:] not in said:
            lost[path.name] = f"no part {path.stem[5:]} in it: no function of that name at its top that the file itself does not use"
        elif len(SECONDS.findall(text)) != sum(map(bool, said.values())):
            lost[path.name] = "it has a line `# seconds: N` that is not right above a part"
        for name, seconds in said.items():
            if name in parts:
                lost[path.name] = f"its part {name} is in {parts[name][0]}.py too"
            else:
                parts[name] = (path.stem, int(seconds[1]) if seconds else UNLISTED)
    return parts, lost
