# A build made ready for new tasks

A project that has to be built before anything in it can be tried, such as a program, costs every new task the same wait:
its agent's first test run builds everything from nothing. Give Workroom the command that builds the project, and it keeps
one build ready. A new task's test runs then start from a copy of it and build only what the task changed.

Set it in the project's settings, under Check, as Build ahead for new tasks: `make build`, `npm run build`, whatever builds
yours. A project with nothing to build needs none, and notices nothing. It is of use where agents run tests of their own
(`run_check`), so in a project with a check or a [quick check](quick-check.md).

## What Workroom does with it

- It runs your command by itself, on the newest commit of the project's base branch and nothing else: not a task's
  work, nor what is not committed. It runs in the sandbox the project's check runs in, after the check's prepare step.
- It does so when that branch has moved, or the command has. One at a time for all projects, at the lowest priority, and
  behind every other command that waits for room on the machine ([agents.md](agents.md#heavy-commands-wait-for-each-other)).
  After five minutes it lets no more go first and keeps its place in the line: the tasks that start meanwhile would each
  build what it is to save them. The next one goes on from the one before, so it takes as long as what changed; after a
  file was removed or renamed it is made from nothing, but for what [Cargo](#what-cargo-built) built. Once it has begun it
  is a heavy command like any other, and may take 45 minutes at most.
- No task is at hand, so the folders that a check carries in from one, such as installed packages, are not there. A build
  that needs them has the check's prepare step install them.
- What it keeps is what the command leaves in folders at the top of the project that its ignore rules leave out
  (`target/`, `build/`, `out/`). A build that goes elsewhere has to be told to go there.
- A new build takes the place of the last once it is whole. One that failed, or was cut off, changes nothing: the
  settings say why and show what it printed, and it is tried again, from nothing, when the branch moves.
  Every part of the command counts, not only its last: one that may fail is written `PART || true`.
- A task gets its copy at its agent's first test run, and the conversation says so. The copy is the task's own: nothing
  done to it reaches the kept build or another task.
- A task can start from the build of the version it began from, but often not from the next one: that saw files the task
  does not have. So before a new build takes the place of the last, each task at work that has made no test run yet, and
  that the new one does not fit, is given the last one. At work means that its agent works, waits in line, or stopped less
  than an hour ago.
- Whether a build fits a task is looked at before anything is copied. Where it does not, the conversation says why, and
  the test run builds what it needs itself. When nothing of that could be kept, the next test run asks for the ready-made
  build again, and is told again.
- **The project's check never uses any of it.** It starts from the commit, as before.

## What it takes

Disk space: one build for each project that has the command (two while the next is made) with the files of the commit it
was made from, and a copy for each open task whose agent runs tests, which is what such a task kept before as well (a task
at work may get it before its first test run, as said above). The
build goes when you take the command away, and is made from nothing when you set it again; a task's copy goes when the
task is finished or discarded. With too little room on the disk no build is made and no copy is
taken; the settings, or the task's conversation, say so, and the tests build what they need themselves.

## If your build tool builds everything again

Workroom does two things so that a tool finds the copy good, and most tools need no more:

- Tools that go by the times of files: a file that is as the build saw it has the time it had then, and one the task
  changed has a later one than anything in the build. This is done in the run's own copy of the work, which is thrown
  away. What the project's ignore rules leave out there, such as packages the agent installed, is new to the build too.
- Tools that write whole paths into what they build: the build and the runs that start from it see the work at the same
  place, `/workroom/work`, whichever task it is.

A tool that also goes by something else, such as a file's number on the disk, builds again. And where no time can say what
changed, nothing of the copy is used: the test run builds everything, as a task's first one does without a ready-made
build, and the task goes on from that. The same holds for the next ready-made build. What [Cargo](#what-cargo-built) built
is an exception to the second and the third. So it is when

- a link is new, or leads elsewhere than it did when the build was made (one inside a folder of installed packages that
  stays in there is fine);
- a file that the build saw is gone, or was never there because the task began before it came and was not at work when
  that build was made;
- a makefile is new or has changed, also one that the ignore rules leave out, as `make` does not look at its own file;
- the task's own copy has something the ignore rules leave out that is older than the task and is no installed package; or
  a folder of the same name as one in the build that lacks something the build's has (one that holds nothing does not
  count, see below);
- the task's ignore rules do not leave out what the build made.

A folder at the top of the task's copy that the ignore rules leave out and that holds nothing, or only folders that hold
nothing, is nobody's work: a tool or a person made it in passing. It counts as if it were not there. The build, and what
the task's earlier test runs built, takes its place in the run's own copy of the work, and what a run builds in it is
kept for the next. The folder in the agent's own copy stays as it is. A folder with a file or a link in it, a link, and a
folder that the ignore rules do not leave out are the task's own. So is one with a great many folders in it (over a
thousand, or more than 16 one in another): Workroom does not look further.

A tool that looks for files once and keeps the list, such as CMake's `file(GLOB)`, does not see a file the task added, as
in any folder that was built in before: a new test may be left out until the tool is told to look again.

A file that your command itself writes anew, though it belongs to the project, counts as changed in every task.

An agent that builds by itself in its own work copy, in the same folders, has its test runs use that build and not the
copy. What those runs build in other folders is not kept then. Give your command a folder of its own (as this repository does) where you
want the copy to be used all the same.

## What Cargo built

Cargo, the build tool of Rust, writes down which files it built each thing from, and goes by no makefile. So where a file
is gone or a makefile is another one, which is often so when the project moved on between the build and the task, the
folders Cargo built in are used all the same, and the conversation says so. To be sure that nothing is tried that was built
from a file that is gone:

- only what Cargo itself puts in such a folder is used. Everything beside it goes, also the programs by their plain names
  (`target/debug/NAME`), which Cargo puts back where it still has their source;
- the build scripts of the project's own packages run again, in empty folders. So do those of packages from elsewhere
  that name a folder of the project, and all of them where the project's `.cargo/config.toml` gives them variables, or
  has changed, or where something lies beside what Cargo built that one of them may have put there;
- where a file is gone, all that was built from files in the project goes, and is built again. What stays is what comes
  from elsewhere, which is most of the work in most projects. Packages kept in the project (`cargo vendor`) are built
  again too, also when a file of one has changed: Cargo does not look at those.

It is the same when a task gets another makefile or loses a file later, or brings the base branch in.

What Cargo itself does not notice in a folder it built in before, it does not notice here: a macro or a build script that
reads a file which has changed, and does not say so. The project's check starts from nothing and finds it.

## What a task's own test runs built

Without a ready-made build too, a task's test runs go on from what the runs before them built, so that a small change
costs a small wait. A tool that goes by the times of files would then miss two things: a file the agent changed and put
back, which can have its old time again, and one it wrote while the run before was still going. So Workroom notes for each
run which files it was given, and gives a file that is another one than then a time after all that was built. This holds in
any project, also for the folders its ignore rules leave out. In one with 50,000 files and 100,000 more in installed
packages it takes a second or so a run, less than the copying of those files does. The run after an update of
Workroom from a version without this builds the project's own files once more.

Files written while a run went keep their order among each other, so what was installed or generated then is not taken for
older than what it was made from.

Where a link leads elsewhere than it did, or is new, nothing that was built before is used, as no time can say so, but
where all it leads to is in the work and new itself (a link to the latest logs, say). And so it is where a file changed or
went in a package that Cargo keeps in the project (`cargo vendor`), as Cargo does not look.

It does not go further than that. Another makefile, a file that is gone, a file with other text but the same length and the
same time, and what an agent built by itself in its own copy are as in any folder you build in again and again. The
project's check does not go on from any of this.

## This repository's own

`python3 scripts/quick_check.py --build`: all the programs and unit tests that this repository's quick check builds, in the
folder it builds in, `.quick-build/`.
