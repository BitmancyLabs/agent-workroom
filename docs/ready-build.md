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
- It does so when that branch has moved, or the command has, and not while this project's command after Finish runs (for
  30 minutes at most from when that run began, so a command that hangs cannot hold it back for good; another project's
  command does not hold it, and a build already running goes on to its end). One at a time for all projects, at the lowest priority, and
  behind every other command that waits for room on the machine ([agents.md](agents.md#heavy-commands-wait-for-each-other)).
  After five minutes it lets no more go first and keeps its place in the line: the tasks that start meanwhile would each
  build what it is to save them. The next one goes on from the one before, so it takes as long as what changed; after a
  file was removed or renamed it is made from nothing, but for what [Cargo](#what-cargo-built) built. Once it has begun it
  is a heavy command like any other, and may take as long as a check may (`machine.command_minutes`), six
  hours where that has no end: nobody watches it, and the next project's build waits for it.
- No task is at hand, so the folders that a check carries in from one, such as installed packages, are not there. A build
  that needs them has the check's prepare step install them.
- What it keeps is what the command leaves in folders at the top of the project that its ignore rules leave out
  (`target/`, `build/`, `out/`). A build that goes elsewhere has to be told to go there.
- A new build takes the place of the last once it is whole. One that failed, or was cut off, changes nothing: the
  settings say why and show what it printed, and it is tried again, from nothing, when the branch moves.
  Every part of the command counts, not only its last: one that may fail is written `PART || true`.
- A task's copy is made while its agent reads and writes, before its first test run
  ([below](#the-copy-is-made-before-it-is-needed)), and the conversation says so at that run. The copy is the task's own:
  nothing done to it reaches the kept build or another task.
- A task can start from the build of the version it began from, but often not from the next one: that saw files the task
  does not have. So before a new build takes the place of the last, each task at work that has made no test run yet, has
  no copy yet, and that the new one does not fit, is given the last one. At work means that its agent works, waits in line, or stopped less
  than an hour ago.
- Whether a build fits a task is decided at its first test run, with the files as they are then. Where it does not, the
  copy goes, the conversation says why, and that run builds what it needs itself. When nothing of that could be kept, the
  next test run asks for the ready-made build again, and is told again. Where it is plain before a run that the build
  cannot fit, no copy is begun.
- Of what the Rust compiler notes about a crate to go on from (`incremental/`), Cargo's folders hold the last two builds'
  notes. The compiler goes on from the newer and deletes the older at its next build, so the older ones are removed from
  a new build before it takes its place. Only what is surely such an older one goes: anything else stays.
- Beside the build Workroom keeps a list of every file in it, with a hash of its content, and each copy is held against
  that list while it is made. A kept build that is not as it was made (a fault of the disk, a file somebody deleted) is
  not used any more, and the conversation of the task that found it says so. That task's test run builds everything
  itself, and the next ready-made build is made from nothing. When that one is found damaged as well, no third is made
  from the same version of the project, as something else is wrong then: the conversation and the settings say so, and the
  next is made when the base branch moves or the command changes. One that was to take the damaged one's place and merely
  failed (no room on the disk, a command that was stopped) does not count for that: as the project has none then, it is
  made again from the same version an hour later, then after two hours, four, and so on up to a day, until it is there.
  The settings say when.
- **The project's check never uses any of it.** It starts from the commit, as before.

## The copy is made before it is needed

A copy of several gigabytes can take a minute or more, and an agent seldom runs a test in its first minutes. So when its
agent begins to work, Workroom begins the task's copy too:

- It is made at the lowest priority for processor and disk, with a rest after each piece, so that it slows nobody else's
  runs. The copies of several tasks are made one after another, never side by side. It takes no place in the line of
  [heavy commands](agents.md#heavy-commands-wait-for-each-other).
- A test run that comes before the copy is whole waits for the rest of it, which is made at ordinary priority from then
  on and does not wait for other copies. It does not begin a second one. The run asks for its place among the heavy
  commands only once the copy is there. After two seconds the conversation says that it waits, and the agent goes on.
- A run that is stopped while it waits, or whose turn ends, begins no copy. When a copy cannot be made, the conversation
  says why.
- A command that surely only reads (`ls`, `df`, `git log`) needs no build. It starts at once, without the copy and
  without a place in the line, and does not count as the task's first run. `sort`, `tac` and `jq` hold what they read in
  memory, so they still take a place. A command that names a folder of the build (`ls target`) is as any other until the
  task has its copy, and so is every command of which it cannot be told.
- Only a task that is likely to use it gets one ahead: its turn may change files, no test run of it has left a build to
  go on from or still goes on from the turn before, fewer than two of its turns ended well, and at least one in three of
  the project's last ten tasks made a test run (a command that only reads is none, nor is one that waited and was never
  run). In a project with fewer than three tasks to go by it is made. A task that is passed over loses nothing but the head start:
  its first run makes the copy.
- It goes when the turn ends without a test run, when the agent is stopped, and with the task. A copy that waits for a
  run that may never come would hold the disk for each open task; the next turn makes a new one while its agent reads.
  Once a run has taken the copy it stays as long as the task does.
- None is made ahead where less would then stay free on the disk than a quarter of what Workroom wants to keep free
  ([agents.md](agents.md#room-on-the-disk)), or less than 2 GB: with 80 GB wanted, 20 GB must stay free beside the copy.
  The first run copies then, as long as 2 GB stay free. Waiting for all of the wanted room would save none, as the first
  run makes the same copy a little later. For both, what other copies under way still have to write counts as taken, and
  the room is looked at again before each piece: a copy that would go below its limit ends, and what is there of it goes.
- While the agent works, clearing up for want of room leaves its copy alone, half made or whole.
- When a new ready-made build takes the place of the one that is being copied, the copy is still one whole build: the old
  one's files stay until they are copied.
- While a restart of Workroom waits, a test run begins no copy: it could not begin after it. The conversation says that
  the restart holds it back, and when that is called off the copy is made.
- After a restart of Workroom what was half copied is removed, and the turn that goes on begins a new copy.
- A test run with no sandbox cannot use the ready-made build, so no copy is made for it, ahead or at the run, nor when
  a new build takes the place of the last.

A copy has the files' content, times, permissions and links. Extended attributes are not copied.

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
nothing, is nobody's work: a tool or a person made it in passing. It counts as if it were not there, also when it is
decided whether a test run waits for its copy. The build, and what
the task's earlier test runs built, takes its place in the run's own copy of the work, and what a run builds in it is
kept for the next. The folder in the agent's own copy stays as it is. A folder with a file or a link in it, a link, and a
folder that the ignore rules do not leave out are the task's own. So is one with a great many folders in it (over a
thousand, or more than 16 one in another): Workroom does not look further.

A tool that looks for files once and keeps the list, such as CMake's `file(GLOB)`, does not see a file the task added, as
in any folder that was built in before: a new test may be left out until the tool is told to look again.

A file that your command itself writes anew, though it belongs to the project, counts as changed in every task.

An agent that builds by itself in its own work copy, in the same folders, has its test runs use that build and not the
copy. What those runs build in other folders is not kept then. Workroom tells the agent so: runs through `run_check` or
`run-check` start from the ready-made build, and builds in its own shell take that build's place. It is told where its
turn may change files in a sandbox and a ready-made build is there. A run that uses the task's own folder says so in the
conversation. Give your command a folder of its own where you want the copy to be used all the same, at the price
of a second build on the disk.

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

It is the same with a file that a run's own command changed or removed in the run's copy of the work, to see a test fail,
say: to the next run, which has the file as the agent has it, that file is new. So is each file that was newer than it, as
it may be made from one of those. Where Workroom can tell that the command wrote the same content again, only what was
built before that writing is built again (a makefile counts as another one all the same while the task goes on from the
ready-made build). What the ignore rules leave out is known by its time, its size and whether it may be run alone, so a
file put back with those is as it was. A link that the command changed is not noticed, nor an installed package that it
removed, as tools move those about.

Files written while a run went keep their order among each other, so what was installed or generated then is not taken for
older than what it was made from.

Where a link leads elsewhere than it did, or is new, nothing that was built before is used, as no time can say so, but
where all it leads to is in the work and new itself (a link to the latest logs, say). And so it is where a file changed or
went in a package that Cargo keeps in the project (`cargo vendor`), as Cargo does not look.

It does not go further than that. Another makefile, a file that is gone, a file with other text but the same length and the
same time, and what an agent built by itself in its own copy are as in any folder you build in again and again. The
project's check does not go on from any of this.

## This repository's own

`python3 scripts/quick_check.py --build`: all the programs and unit tests that this repository's quick check builds, in
`target/`. Every cargo command here builds in that folder with the same settings, so what one built the next finds: the
quick check, `cargo build --workspace` with and without `--tests`, and `cargo test --workspace`. Where one gave a setting
of its own (a `CARGO_PROFILE_...` variable, `RUSTFLAGS`), everything would be built, and kept, a second time. An agent
builds with `run_check` and not in its own shell, for the reason given above under
[If your build tool builds everything again](#if-your-build-tool-builds-everything-again).

Until December 2026 the quick check built in a folder of its own, `.quick-build/`. Where a task or a ready-made build still
has that one, the first quick check (or `--build`) with the newer script removes it and `target/debug`, which was built
with debug details, and builds once from nothing.
