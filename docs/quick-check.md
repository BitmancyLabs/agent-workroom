# A project's quick check

A project can have a **quick check** beside its check: one command of yours that looks at what a task has changed so
far, for the agent to use while it works. The agent asks for it (Workroom's `run_check` tool with `quick`, or
`run-check --quick` in its shell) instead of putting a command together itself, and hears what the command prints.

It fits any work. A folder of letters can have a quick check that looks for words you never want in one; a folder of
tables, one that adds the sums up again; a program, one that runs the few tests that fit a change. Workroom knows nothing
of what your command looks for.

Set it in the project's settings, under Check, as Quick check. A project can have one with no other check.

## What it is not

A quick check is never the project's check. It does not run by itself after a turn, a task is not ready because of it,
and Finish does not ask about it. The page shows it in the conversation as a quick check: "it found nothing in what it
looked at", never "passed". The record keeps each run as `check.quick`.

## What your command is given

It runs with bash from the top of a copy of the task's work as it is at that moment, saved or not, in the sandbox the
project's check runs in: no network, no sign-in, and what you let the check use. The copy is thrown away afterwards. It
may take 9 minutes; a quick check is of use when it takes seconds.

| Variable | What it names |
| --- | --- |
| `WORKROOM_CHANGED_FILES` | A file that lists the files the task has added or changed since it began and that are there now |
| `WORKROOM_REMOVED_FILES` | A file that lists those that were there and are not any more. A renamed file is here by its old name, and in the first by its new one |
| `WORKROOM_KEPT_DIR` | A folder of the task's own quick checks. What the command leaves there is there the next time, and it is removed with the task's other copies. The agent cannot open it, so print what it should know |
| `WORKROOM_BASE_COMMIT` | The commit the task's work is compared with, for `git` |

In the two lists each name is from the top of the work, and is ended by a zero byte, the one byte a file's name cannot
hold. Spaces and letters of any language are then safe, as long as the command reads them so: with `read -r -d ''` as
below, or `xargs -0`. A file that became a folder of the same name is in the second list, and what the folder holds in the
first. A link is listed as itself, and what it leads to is not.

Not in the lists:

- what the project ignores, and folders a build leaves;
- a file whose name is not text, or holds a line break or another control character: such a file goes into no sandbox and
  comes back from none, so it is no part of a task's work;
- an empty file that nobody may write under one of these names at the top: `.claude/`, `.idea/`, `.vscode/`, `.mcp.json`,
  `.gitconfig`, `.gitmodules`, `.ripgreprc`, `.bashrc`, `.bash_profile`, `.profile`, `.zshrc`, `.zprofile`. An agent
  program puts such files there itself while it runs a command. Any other new file under these names is listed;
- what is in another git repository inside the work.

The command runs files of the agent's own copy of the work, its scripts and its tests, and all of them can write
`WORKROOM_KEPT_DIR`. What is kept there saves time; it is no proof of anything.

## What Workroom makes of it

What the command prints is what the agent gets at its end, and what you see in the conversation as it comes. Workroom
does not read it: when your command says how many things it looked at, that is passed on, and nothing is guessed.
How it ends says the rest:

- `0`: it found nothing in what it looked at
- `126` or `127` (a program that is not there or could not be started), and `129` to `159` (how a shell says that a signal
  ended the program; `137` is the system's own, when memory runs out): it could not run to its end. So did one that ran
  out of time, or that was ended because the agent's turn was stopped
- any other number: it found something

Every part of the command counts, not only the last: `sh look.sh | tail -5` found something when `look.sh` ended with 1,
though `tail` ended with 0, and the page names that part. `grep` that finds no line and `diff` that finds a difference
end with 1 and are no such part, unless they are the command's own end. Write `PART || true` for one that may fail.
Where Workroom cannot know how a part ended (a program left in the background, say), it says that it is not known
whether the command looked at everything ([architecture.md](architecture.md) has the whole list).

## An example

A folder of texts, and a word that should be in none of them. Save this as `look-for-words.sh` in the folder, and set
`bash look-for-words.sh` as the quick check:

```bash
bad=0
looked=0
while IFS= read -r -d '' file; do
  looked=$((looked + 1))
  grep -Hn "guarantee" -- "$file" && bad=1
done < "$WORKROOM_CHANGED_FILES"
echo "looked at $looked changed files"
exit $bad
```

The agent then hears `spring letter.txt:3:we guarantee it`: which file, and which line.

## This repository's own

`scripts/quick_check.py` is the quick check of Workroom's own repository. It builds once, picks the tests that fit the
changed files (`scripts/quick_check_rules.py`; a file and a test of the same name need no line there, nor does a test whose own file
says `fits:` and which files), and runs them
side by side: what failed last time first, then the quickest. It says what it left out and why, each failure as it
happens and the command that runs that one test again, a changed file it has no rule for, and which tests that were there
before the change edits, also those inside a Rust source file. Each test it picked ends as fine, failed or not run; when
one did not run, it is named with why and the script ends with 2. Set it as `python3
scripts/quick_check.py`, with a check that may use sandboxes of its own and this machine's browsers. In a clone it can
be run by hand; it then looks at what changed since `main`, and `--pick` says what it would run. In a task it builds in
`.quick-build/` at the top of the work, which Workroom keeps between the task's runs; with `--build` it only fills that
folder, for a [build made ready](ready-build.md).
