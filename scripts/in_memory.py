"""A folder in memory for the files of unit tests, where this computer has one with room.

The unit tests of `workroom` ask the disk 146,000 times to finish what they wrote, as the program does for its database and
its record. Each time costs next to nothing in memory and a few thousandths of a second on a disk, longer when others write
too: with 12 tests at a time all of them took 254 seconds on a disk and 101 in memory. What they prove is the same: none
of them cuts the power.
"""
import contextlib, fcntl, os, shutil, stat, tempfile

CRATE = "workroom"
MEMORY = "/dev/shm"
NAME = "workroom-tests-"
# They hold 200 MB at a time, and several times that when many fail. So much is to be free: of the folder's size, and, twice
# as much, of the computer's memory, which the folder's size says nothing about.
ROOM = 1 << 30


def free_memory():
    """How much memory this computer can still give, in bytes; 0 where nobody knows."""
    try:
        with open("/proc/meminfo") as said:
            return next((int(line.split()[1]) * 1024 for line in said if line.startswith("MemAvailable:")), 0)
    except OSError:
        return 0


def remove(path):
    """Remove a folder, also what a test shut (some make a folder that nobody may write in)."""
    for top, folders, _ in os.walk(path):
        for each in (os.path.join(top, name) for name in folders):
            with contextlib.suppress(OSError):
                if not os.path.islink(each):
                    os.chmod(each, 0o700)
    shutil.rmtree(path, ignore_errors=True)


def held(path, wait):
    """A handle that holds the folder `path` for as long as this program runs, however it ends; None where another holds it."""
    handle = os.open(path, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        fcntl.flock(handle, fcntl.LOCK_EX | (0 if wait else fcntl.LOCK_NB))
        return handle
    except OSError:
        os.close(handle)
        return None


def clear_left(memory):
    """Remove the folders of this user's that a run left when it was killed: nobody holds them."""
    for name in os.listdir(memory):
        path = os.path.join(memory, name)
        with contextlib.suppress(OSError):
            it = os.lstat(path)
            if name.startswith(NAME) and stat.S_ISDIR(it.st_mode) and it.st_uid == os.getuid() and (handle := held(path, wait=False)) is not None:
                remove(path)
                os.close(handle)


def make(memory):
    """A new folder and the handle that holds it, or neither where no folder can be held."""
    while True:
        made = tempfile.mkdtemp(prefix=NAME, dir=memory)
        # Another run may take it for one that was left, in the moment before it is held: gone before it is opened, or after.
        try:
            handle = held(made, wait=True)
        except FileNotFoundError:
            continue
        if handle is None:
            remove(made)
            return None, None
        if os.path.isdir(made):
            return made, handle
        os.close(handle)


@contextlib.contextmanager
def folder(memory=MEMORY, room=ROOM):
    """A new folder in memory, gone afterwards; None where there is no room for one, or none can be made."""
    made = handle = None
    with contextlib.suppress(OSError):
        clear_left(memory)
        free = os.statvfs(memory)
        if free.f_bavail * free.f_frsize >= room and free_memory() >= 2 * room:
            made, handle = make(memory)
    try:
        yield made
    finally:
        if made:
            remove(made)
            os.close(handle)


def env(given, memory):
    """The environment `given`, with a program's temporary files in `memory` where that is a folder."""
    return {**given, "TMPDIR": memory} if memory else dict(given)
