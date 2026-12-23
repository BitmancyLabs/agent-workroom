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
  The next one goes on from the one before, so it takes as long as what changed. Once it has begun it is a heavy command
  like any other, and may take 45 minutes at most.
- What it keeps is what the command leaves in folders at the top of the project that its ignore rules leave out
  (`target/`, `build/`, `out/`). A build that goes elsewhere has to be told to go there.
- A new build takes the place of the last once it is whole. One that failed, or was cut off, changes nothing: the
  settings say why and show what it printed, and it is tried again when the branch moves.
- A task gets its copy at its agent's first test run, and the conversation says so. The copy is the task's own: nothing
  done to it reaches the kept build or another task.
- **The project's check never uses any of it.** It starts from the commit, as before.

## What it takes

Disk space: one build for each project that has the command (two while the next is made), and a copy for each open task
whose agent runs tests, which is what such a task kept before as well. The build goes when you take the command away; a
task's copy goes when the task is finished or discarded. With too little room on the disk no build is made and no copy is
taken; the settings, or the task's conversation, say so, and the tests build what they need themselves.

## If your build tool builds everything again

Workroom does two things so that a tool finds the copy good, and most tools need no more:

- Tools that go by the times of files: a file that is as the build saw it has the time it had then, and one the task
  changed has a later one than anything in the build. This is done in the run's own copy of the work, which is thrown
  away. What the project's ignore rules leave out there, such as the agent's own build, keeps its times.
- Tools that write whole paths into what they build: the build and the runs that start from it see the work at the same
  place, `/workroom/work`, whichever task it is.

A tool that also goes by something else, such as a file's number on the disk, builds again. So does everything in a task
with a new link, or one that leads elsewhere than it did when the build was made: the time of the file behind a link says
nothing of that, so nothing of the copy is used.

An agent that builds by itself in its own work copy, in the same folders, has its test runs use that build and not the
copy. What those runs build in other folders is not kept then. Give your command a folder of its own (as this repository does) where you
want the copy to be used all the same.

## This repository's own

`python3 scripts/quick_check.py --build`: all the programs and unit tests that this repository's quick check builds, in the
folder it builds in, `.quick-build/`.
