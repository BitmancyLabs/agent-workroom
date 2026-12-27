"""A folder in memory for the files of unit tests, where this computer has one with room.

The unit tests of `workroom` ask the disk 146,000 times to finish what they wrote, as the program does for its database and
its record. Each time costs next to nothing in memory and a few thousandths of a second on a disk, longer when others write
too: with 12 tests at a time all of them took 254 seconds on a disk and 101 in memory. What they prove is the same: none
of them cuts the power.
"""
import contextlib, os, shutil, tempfile

CRATE = "workroom"
MEMORY = "/dev/shm"
# They hold 200 MB at most at a time.
ROOM = 1 << 30


@contextlib.contextmanager
def folder(memory=MEMORY, room=ROOM):
    """A new folder in memory, gone afterwards; None where there is no room for one, or none can be made."""
    made = None
    try:
        free = os.statvfs(memory)
        if free.f_bavail * free.f_frsize >= room:
            made = tempfile.mkdtemp(prefix="workroom-tests-", dir=memory)
    except OSError:
        pass
    try:
        yield made
    finally:
        if made:
            shutil.rmtree(made, ignore_errors=True)


def env(given, memory):
    """The environment `given`, with a program's temporary files in `memory` where that is a folder."""
    return {**given, "TMPDIR": memory} if memory else dict(given)
