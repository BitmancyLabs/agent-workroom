#!/usr/bin/python3
"""Runs `workroom` on a computer that can make no sandbox: what /usr/bin/bwrap is, for this program alone, cannot be run.

  no_bubblewrap.py WORDS...       as `workroom WORDS...`; the program is named in FEW_NAMESPACES_OF, as for
                                  few_namespaces.py, whose way to start and stop it this uses

What it warns of at the start goes to the file NO_BUBBLEWRAP_SAYS, for whoever waits for the line with its page."""
import os, sys

from few_namespaces import PROGRAM, end_with_parent, run


def main():
    end_with_parent()
    with open(os.environ["NO_BUBBLEWRAP_SAYS"], "a") as said:
        os.dup2(said.fileno(), 2)
    run(["/usr/bin/bwrap", "--die-with-parent", "--dev-bind", "/", "/", "--ro-bind", "/dev/null", "/usr/bin/bwrap", "--",
         PROGRAM, *sys.argv[1:]])


main()
