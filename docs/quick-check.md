# A project's quick check

A project can have a **quick check** beside its check: one command of yours that looks at what a task has changed so
far, for the agent to use while it works. The agent asks for it (Workroom's `run_check` tool with `quick`, or
`run-check --quick` in its shell) instead of putting a command together itself, and hears what the command prints.

It fits any work. A folder of letters can have a quick check that looks for words you never want in one; a folder of
tables, one that adds the sums up again; a program, one that runs the few tests that fit a change. Workroom knows nothing
of what your command looks for.

Set it in the project's settings, under Check, as Quick check. A project can have one with no other check.

## One made from your own sentences

You need not write a command. In the project's settings, under "A quick check in your own words", write what must always
be true of the work, one sentence to a line (12 at most):

> The words cheap and guarantee are never used
> Every page names the product the same way
> No link leads to a page that is not there
> Every table's total is the sum of its rows

Workroom never offers this by itself and never makes one unasked. When you press Make a quick check, an ordinary task
starts. Its agent writes the check into the project's own files, in a folder `quick-check/`, so you review and finish it
like any other work. `rules.py` there is the agent's: one small rule a sentence. `look.py` reads the files and is the same
in every project; Workroom wrote it, puts it there itself, and tries no other.

**From the button to the card with the examples you are asked nothing.** The agent has no reason to run a command, which
you would be asked to allow:

- before it starts, Workroom looks at the project's files with `look.py`, in a sandbox with no network and no sign-in, and
  gives the agent in short what they hold: the sheets, the first and last rows, the titles of the columns, the first lines
  of a text. With many files it tells of some from each folder, Word and Excel files first, and says how many it left out.
  A file that is odd or too long to tell of is left out alone;
- the agent writes `rules.py` with its file tools, and nothing else;
- Workroom tries it. When a rule does not work (a mistake that is not caught, an example that is refused, a fault in it),
  the agent is given what the trial said and mends its rules, three times in a row at most. After that you read in plain
  words what could not be made to work, and can say that sentence in other words. What you write begins a new count. After
  a Stop, or a turn that failed, the rules go back to the agent only when you say so.

What comes between loses nothing. When Workroom restarts during the trial, the trial is made again and goes on from there.
When you write to the agent during it, you are told how it came out, or the rules go back, once your own turn has ended;
and when that turn brought other rules, those are tried and the older ones are not mended.

In the card's place you read meanwhile what is waited for: also that the agent's account rests after its usage limit, and
until when. An agent that asks for a command all the same is not answered
for you: the request is shown as ever, the card's place says that it waits for you, and you can press Deny. In a
project whose agents ask before each edit, the edits of this one task go ahead: they are made in its own copy, and you
see them before you finish it. Where the rules let no agent change files, the button says so and nothing starts. On a
workflow of your own, the workflow says what follows a turn, so rules that do not work wait for you there.

**You see it work before you say yes.** After the agent's turn Workroom itself tries the check, in the check's sandbox,
and the task shows for each sentence:

- one file of yours that it lets through (or that none of your files keeps to the sentence yet), and one made-up mistake
  with what the check says about it. The mistake is made in memory; no file of yours is changed;
- what the check finds in your files as they are now, and where it cannot check them. That is for you to read, and no
  reason to change the rules: your files may really have it wrong;
- or that it is not checked, and why. A program cannot judge "sounds friendly": give a workflow a review step for that
  ([A check against a rubric](workflows.md#a-check-against-a-rubric-for-work-that-is-not-code)). Whether an outside link
  still works needs the internet, which a check does not have.

When a sentence was left out, a mistake is not caught or an example is refused, and mending did not help, the card says
so, and there is no yes to press. Beyond that trial nothing runs before your yes. Once the task is finished, the check is
the project's quick check, in the place of the one that was set; the Quick check box in the settings takes it away again,
and undoing the task in a plain folder brings back the one from before.

**A file can be too big for the trial.** It has about a minute and a half for all sentences. A workbook of 10,000 rows and
12 columns took about 3 seconds with 12 sentences. When a rule works longer on a big file than it is given, Workroom tries
it on a short part of the file. If it ends there, the file is too big: the card names it, and the agent is not sent to mend
anything. Put a smaller copy in the project, or tell the agent to try the check on another file. If it does not end there
either, the rule never ends, and that goes back to the agent.

**It does not wait for other tasks' builds.** Reading your files needs little memory (about 20 MB for a few files or for
5,000 small ones, 125 MB for a workbook of 10,000 rows and 12 columns), so the look at them, the trial and each later run
start as soon as 512 MB are free beside what is to [stay free](agents.md#heavy-commands-wait-for-each-other). They are
held to that. When your files or a rule take more, Workroom does the same once more as a big command, which waits for
room as a build does; the task says that it waits, and nothing is wrong with your check. `machine.command_memory`, when
you set it, holds here too.

**Your yes belongs to exactly the files you were shown.** Each time an agent asks for the check, Workroom compares the
files with those. When a later task changed a rule, when somebody changed one by hand, or when a check was made again and
finished without a yes, the check is not used. You read that the rules changed since you said yes, see the new ones tried
on the same card, and say yes again or not. A task that was open before the check came is told that its copy does not have
it yet, and that Update (Bring in my newest files, in a plain folder) brings it.

It reads plain text (`.txt`), Markdown (`.md`), CSV (`.csv`), Word (`.docx`) and Excel (`.xlsx`), with nothing installed
but the system's Python 3. In a Markdown and a Word file it also looks at the tables and at where the links lead, and in
an Excel file at the links of the cells. What it does not read it says, by file:

- another kind of file, such as a PDF, a picture, or an old `.doc` or `.xls`; one that is damaged or locked with a
  password. The other files are still looked at;
- a CSV file where it is not clear which mark parts the columns, or whose rows and titles do not fit each other;
- a table where it is not clear which line holds the titles of the columns. Lines above the table, as in an export from
  a bank or a shop, are no trouble when they have a number or a date in them or fill fewer cells than the titles;
- a table without a total that the check knows by its name, for a sentence about totals. The agent gives the check the
  names your files use; when a new one comes, tell an agent to add it, and say yes again;
- a table without the column a sentence is about (said once for all such files), a Word table with cells joined over several rows, and a table written
  as HTML in a Markdown file;
- an Excel file with formulas whose results are not saved in it, as programs write them. Sums of cells of the same sheet
  (`SUM(B2:B9)`, `B2+B3`) it adds up itself.

A file in which no sentence could be checked is named as not looked at. It does not look into comments, pictures or
charts, nor compare a saved result in Excel with its formula. It has no understanding of subtotals, or of several tables
below each other in one sheet.

What it finds reads as a note, with the line, the paragraph (Word) or the cell:

```
offer.md, line 3: says “guarantee”, a word you never want.
spring.xlsx, sheet March, cell B5: the total says 810, but its rows add up to 800.30.

I looked at 2 files.
Not checked here: “It sounds friendly” (a program cannot judge it).
```

It looks at the files the task changed. A rule for links also looks at the others when a file was removed.

## What it is not

A quick check is never the project's check: no task is said to have passed because of it, and it lets no work in. Unless
you choose otherwise (below), it does not run by itself after a turn, and Finish does not ask about it. The page shows it
in the conversation as a quick check: "it found nothing in what it looked at", never "passed". The record keeps each run
as `check.quick`.

## After each turn, with the check at Finish

A check that looks at everything can take many minutes, and what it said is out of date as soon as the agent changes the
next file. In a project that has both, choose **When it runs: At Finish, the quick check after each turn** in the settings
of the check (`check_when` is `finish`; in a plain folder the button is Keep the work):

- **After each turn that changed something**, Workroom runs the quick check on what the task has changed so far. What it
  finds goes back to the agent, as a failed check does and as many times in a row ("When the check fails"). Newer work,
  or the full check, ends one that still runs. While it waits, behind a run of the agent's that goes on after its turn or
  for room on the machine, the task says that it waits, and for what. While a file has two versions that are not
  combined yet, no check starts by itself after a turn, with this setting or with After each turn: the task says once
  that it waits until there is one version, as the quick check would find the marks of the two in the folder, and the
  full check would look at the commit from before and be needed again.
- **At Finish the full check runs**, once, on exactly the work you finish. When none has run on that work, Finish
  starts it and the task waits for it in the line of finished work; then it goes in by itself. The question before
  Finish says so. Work that changed after a full check needs another. A task that changes nothing needs none.
- **Work that clashes with newer work is combined first**, and checked once it is. With this setting its agent starts on
  that at once when you press Finish: nobody is asked again whether to combine the two. Only where you have to choose
  between two versions of a file does Workroom ask you. "After a clash is combined" says, as ever, whether you see
  the result before it goes in, where the item's workflow does not send it
  [back to its reader](workflows.md#combined-at-finish).
- **A task whose work copy cannot be read** keeps its place for five minutes, as that is often over soon. Then it leaves
  the line and says what could not be read.
- **When it fails there**, the agent gets what failed, and the task leaves the line. You press Finish again once the
  agent has put it right, and the check runs again. The tries of the two checks are counted each alone.
- **You look past it as before**: when the full check of this very work failed or could not run, and you press Finish
  knowing that, it goes in. A failure counts as known once the task has left the line and says why: pressing Finish
  again while it still stands there does not let it in. Nor does Finish when the check failed while its question was
  open: the page says so, and asks anew when you press it again.
- **You can ask for the full check at any time**, with Run the check on a task.
- **It builds on no other version of the work.** What a check builds is kept for the next one, so that it is quicker. With
  this setting the check never starts from what it built for another version of the task, which could hide what is wrong
  in this one. With After each turn and Only when asked it does go on from that: a file which an earlier version of the
  same task left in an ignored folder is still there for its next check. For a check that is to rest on nothing but the
  work you finish, choose At Finish. Another task's first check starts only from what was built of work that went into the project,
  with any setting. A check that had passed before you chose At Finish still counts for the version it ran on.

While a task goes through a workflow of your own, that says what comes next, and Workroom sends its agent nothing of
what either check found; the task says so. For the workflow to act on what the quick check finds, let a step wait for it
(`run_quick_check`, [workflows.md](workflows.md#the-quick-check-in-a-step)): it takes the run after the turn, and what was
found goes to the agent of the step that `found` leads to. Once the workflow is over, both go back to the agent as in every other task;
where its last step means it was stopped, only after you press Finish on it. A last step that names an outcome `failed`
has the workflow follow a check that fails at Finish instead ([workflows.md](workflows.md#the-projects-check-in-a-step)). With either of the two other choices of When
it runs, what a check finds in a task on a workflow of your own waits for you, but where it fails after you pressed
Finish and the step names `failed`.

Everywhere a task is shown, in the lists, to other agents and on the command line, words of their own say which of the two
it has had: "quick check found nothing; the full check runs when you press Finish". A step of a workflow that waits for
the check (`run_check`) has the full one run, and one that waits for the quick check (`run_quick_check`) never stands for it:
Finish still needs the full check.

When the quick check is taken away, also by undoing the task that made it from your own sentences, the full check stays
at Finish: no work goes in without it. Nothing runs after a turn then, and the settings and the project's page say so.
Choose After each turn there to have the check run then instead. Without a check command nothing is checked at Finish.

## What your command is given

It runs with bash from the top of a copy of the task's work as it is at that moment, saved or not, in the sandbox the
project's check runs in: no network, no sign-in, and what you let the check use. The copy is thrown away afterwards. It
may take as long as the check (`machine.command_minutes`, an hour unless you change it), and is ended as stuck when it
prints nothing for 10 minutes; a quick check is of use when it takes seconds.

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

The end of what the command prints is what the agent gets, and what you see in the conversation. When it found nothing and
names no failure, the agent gets only a short end, and more if it asks. Where your command says how many things it looked
at, that is passed on, and nothing is guessed. How it ends says the rest:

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
says `fits:` and which files), and runs them side by side. It says what it left out and why, a changed file it has no
rule for, and which tests that were there before the change edits, also those inside a Rust source file.

**A failure is one only when it comes twice.** The first is shown at once. When nothing else of the quick check runs any
more, what failed runs once more by itself (of the unit tests, only those that failed), for 45 seconds at most all
together. Failed again: it is found, with what the second run said and the command that runs that one test. Passed: it
is named as "failed once, passed by itself", a test to mend, and is no failure. A failure there was no time to look at
again stays one, and says so. A test that needs what its sandbox has not (certificate authorities, a systemd of the
person's, a browser) is named as not run, with why, and is no failure either.

**It is made to end in 90 seconds.** It takes the tests nearest to the change first (what the change itself writes, then
tests of the same name or with a line for that very file, then those for its folder) and stops picking when their time
is used up, by the `# seconds:` in their files. Of the unit tests of `workroom` all the quick ones run, nine in ten, and
of the slow ones those the change writes, those of the changed files and those of the files that use them
(`scripts/quick_check_units.py`), those nearest to the change before the others. Their files are in memory, where
`/dev/shm` has a gigabyte free and the computer two (`scripts/in_memory.py`): on a disk they take two and a half times
as long. 70 seconds after the programs are built (for the unit tests: after their own build, which ends later) it stops
what still runs, but for the test files the change itself writes, those that failed last time and the unit tests of
`workroom`: these have 240 seconds, as they need nearly the 70 on a computer with little else to do, and more beside an
update that is being built or another task's check. The unit tests of any other package stop at 70 whoever wrote them,
unless some of that package failed last time. All that was left out is named, of unit tests cut that way their package,
and for `workroom` how many of each module: the full check runs them. A change that writes long tests, a first build, a
busy computer, and the second runs (45 seconds at most) can take it past the 90.

It ends with 0 when nothing failed twice, with 1 when something did or does not build, and with 2 when nothing ran or
something it picked broke off (a program that could not be started, or that the system ended). When nothing ran only
because the sandbox lacks what those tests need, it ends with 0 and says that this tests nothing. Set it as `python3
scripts/quick_check.py`, with a check that may use sandboxes of its own and this machine's browsers. In a clone it can
be run by hand; it then looks at what changed since `main`, and `--pick` says what it would run. It builds in
`target/`, as every cargo command here does, which Workroom keeps between a task's runs; with `--build` it only fills that
folder, for a [build made ready](ready-build.md#this-repositorys-own).
