#!/usr/bin/python3
"""Runs `workroom` where a sandbox starts as ever, and one inside it hangs for good: the trial of Claude Code's commands
never comes to its end by itself.

  hanging_sandbox.py WORDS...     as `workroom WORDS...`; the program is named in FEW_NAMESPACES_OF, as for
                                  few_namespaces.py, whose way to start and stop it this uses

/usr/bin/bwrap is a script here, for this program alone. It starts a copy of the real one, which is in the folder
HANGING_SANDBOX_DIR. Inside a sandbox of Workroom's that folder is not shown, so there the script hangs, with a program
below it: `sleep HANGING_SANDBOX_MARK`, a number by which a test finds what is left."""
import os, shutil, sys, tempfile

from few_namespaces import PROGRAM, end_with_parent, run


def main():
    end_with_parent()
    # A folder for each run: another run may be starting the files of an earlier one.
    folder = tempfile.mkdtemp(dir=os.environ["HANGING_SANDBOX_DIR"])
    real, script = os.path.join(folder, "real"), os.path.join(folder, "bwrap")
    shutil.copy("/usr/bin/bwrap", real)
    with open(script, "w") as f:
        f.write(f"#!/bin/sh\n[ -x '{real}' ] && exec '{real}' \"$@\"\nsleep {float(os.environ['HANGING_SANDBOX_MARK'])} & wait\n")
    os.chmod(script, 0o755)
    run(["/usr/bin/bwrap", "--die-with-parent", "--dev-bind", "/", "/", "--ro-bind", script, "/usr/bin/bwrap", "--",
         PROGRAM, *sys.argv[1:]])


main()
