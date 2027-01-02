# How it fits together

Workroom runs coding agents on your own machine and leaves the decisions to you. An agent works in a sandbox on a
copy of your files. What it wrote comes back through one checked path, and you read the diff before it is merged.

## The path of a task

0. Once, before any agent starts: `workroom doctor` has found what the sandbox needs on this machine, and you have
   accepted "Before you start", which says what an agent can reach. Both are in [first-run.md](first-run.md).
1. You describe a task for one of your projects: a git repository of yours, or a plain folder whose history Workroom
   keeps itself (below). It gets a branch and a git worktree.
   The worktree starts from the base branch as your repository has it, which may be older than its remote. So once
   the worktree is made, and again when Update from the base runs, Workroom fetches the one remote branch the base
   follows (its upstream, else `origin`'s branch of the same name) on a thread of its own, with your own git sign-in,
   no hook, no question and a 10-second limit (`engine/base_remote.rs`, `worktree::fetch_upstream`). When the base
   is behind it, the task says so in its conversation (`task.base_behind`). It says nothing when all that is online is
   here already, as other commits: whether bringing it in would change a file is worked out beside the project
   (`worktree::online_brings`). A change that was here and was later changed, or partly removed, on the same lines
   counts as here. The number it gives is that of the changes that are new here, and there is none where that cannot be
   told, or would take long to tell (many commits, or many files that both sides changed). The fetch writes only
   that branch's remote-tracking ref (`refs/remotes/...`): no tag, no other branch, never one of your branches, and nothing is
   merged or reset by the look. The note has an Update button: pressed, Workroom fetches again and moves the base
   forward to the remote branch as a fast-forward (`worktree::fast_forward`, as `git pull --ff-only`): refused
   while a rebase or bisect is on it, or where a change not committed would be overwritten; moved in the worktree that
   has it checked out with `git merge --ff-only` and no hook, else as the branch only, from the commit just read
   (`project.base_update`). Where the base has commits of its own the remote lacks (work finished into it here, not
   pushed yet), the remote branch is merged into it instead, in the project folder, with a merge commit under the
   person's name and no hook (`worktree::bring_up_to_date`, as `git pull --no-rebase`; `project.base_merge`): its own
   commits stay. Two cases need no merge, or cannot have one. When the remote branch holds the change of the base's own
   commits already, as after a pull request that was squashed (`worktree::landed`, told by the changes themselves, as
   `git cherry` does), the base moves to the remote branch, with `base.check_remote = "update"` by itself too. When both
   changed the same lines, the merge is taken back and the refusal names the finished work and the files
   (`api.clash`); the person can then choose the remote branch as it is (`set_aside` in the request, naming the commit
   they were shown). Both ways the base's own commits are put on a branch `kept/BASE-COMMIT` before it moves, and a
   change not committed is never written over (`worktree::set_aside`, `git reset --keep`; `project.base_replace`). A
   task that started from the base as it was then gets the difference between the old base and the new one, and its
   Finish brings its own change alone (`worktree::merge_base_in`, `worktree::own_change`), so work that was set aside
   does not come back through it. There is a third way where a finished task's work is among what clashes: its agent
   combines the two (`combine` in the request, naming that task; `api.clash.combine`; `engine/finish_online.rs`). The
   task that changed one of those files last is taken up again from the project as it is, the version online is merged
   into its copy (`worktree::merge_online_in`), and its agent is asked about the files that clash, as at an update. The
   project stays as it is until the person looks at the result and presses Finish. That Finish makes a merge commit
   with the version online as its other parent (`worktree::merge`, `worktree::online_in`), so the project has the newest
   version then too, and sending it there works again. The same is offered by itself in a finished task whose project
   has a command after Finish: when that command ended, Workroom looks once whether what is online clashes with the work
   by now (`Engine::look_online_after`). None of it is there for a project that follows nothing online, and nothing is
   fetched where the look is turned off. `crates/workroom/tests/flow_online_clash.py` walks it. After an update of the
   project the task is updated from it: at once when its
   work is at rest, else when its turn ends. Update from the base asked for while a turn runs waits the same way
   (`tasks.update_after`, `task.update_waits`, `engine/update_waits.rs`): it is made where a waiting message would go,
   before that message, and after a restart of Workroom. The task's agent can ask for it as well, with Workroom's
   `bring_in_newest` tool, when the person asks it to finish and the base has moved on; it brings the base into the
   task and nothing into the project. In a workflow's step, what follows that turn waits in the item's row until the
   update is made and combined (`engine/actions/after_update.rs`). Finish on a task whose base has newer work on the same files changes nothing
   and says so with the files (`api.combine`): the page asks there, and one press updates the task, where the agent
   combines the two. Update asked for again while the two are not combined asks the agent again.
   A file that cannot carry both sides in its text (a document, a spreadsheet, a picture, or a file one side removed)
   is never taken as combined because it has no marks (`worktree/src/clash.rs`, `engine/versions.rs`): it stays open in
   the task's worktree, and no commit and no Finish goes past it, until it is settled. The agent is shown the task's
   version, the other one and the one both started from, read-only at `/opt/ref/both-versions`, from a folder beside
   Workroom's data folder that is there only while the file is open; its prompt says what each side changed in a
   `.docx` or `.xlsx`. The agent settles a file by changing it; a document or spreadsheet must also open and hold
   something new from each side. What it did not settle the person settles, with the choice a plain folder's Finish
   has too: one version, the other, or both, the second saved beside the first under a name that says whose it is
   (`task.version`). The words name the other task where the history says which one it was, "you" only for the person's
   own change, else "a newer version". A version that was not kept, or that the agent combined, stays in the project's
   history store and is fetched from the line of the conversation that names it, with no time limit.
   Where one side removed a file, or gave a part of it away, Workroom looks for the lost text in the files that came or
   changed on that side (`engine/moved.rs`: lines of a text, paragraphs of a `.docx`, rows of an `.xlsx`). It counts as
   found when at least half of it, by letters, stands in them. Then the agent is told what the other side changed and
   where the text is now, and is asked to bring the change over: the file counts as settled when each added passage is
   new in one of those files, as often as the change has it or with all its new words together in one passage, each
   removed one is gone from them, and a line that was moved deeper stands as deep there. A change that also puts the text
   in another order is asked about. The conversation says which file it went to, and the changed version can still be
   fetched. If it is not brought over, or the text was not found, the person is asked, sees what would be lost, and can
   have the agent look in the whole project (`{"look": true}` on Update).
   A text the agent combined in a turn that ended well, with no line of the marks left in it, is settled at the end of
   that turn also where the update has to wait for another file, so the person's choice ends the update with no further
   turn. A text that holds even one such line, that the agent did not touch, or that it was at when its turn was cut
   goes to the agent after the choice. A file the project removed and the agent removed too, in a turn that ended well,
   is settled without a question, and the conversation says so; a file that is only not there is asked about.
   `crates/workroom/tests/flow_documents.py` and `flow_combined_once.py` hold all of this.
   While files with two versions are not combined, in the task's copy or in its copy of another project, **every turn
   whose agent may write is told of them as it begins**, before what the turn is for (`engine/combining.rs`, called from
   `engine/turn/begin.rs`): which files, where each version can be read, and to make one of both. Only the git folder of
   the copy says whether that is so (`worktree::merging`, which starts no git program), so nothing is carried from one
   waiting turn to the next. A turn that a message started, a person's or another agent's, is told in two
   sentences that it need not. An agent that only reads or tries, and a command of the agent's own (`/compact`), are
   told nothing. Workroom's own request to combine waits ahead of a step's start; that start takes its place where it
   could begin now and is told, so one turn does both, and the write that begins the turn ends the request
   (`Engine::start_instead`). Otherwise the request goes first, alone; and without a turn where the two are one by then.
   Which turn may end a combining is kept with the turn, and not read from its files (`turns.told_combine`). One that
   Workroom asked to combine, or that was asked so ahead of its step's part, settles every file with no marks left, also
   one it left alone as right, and also when it was cut and goes on; one that a message started settles only the files it
   changed itself; one that was told nothing settles none (`stays_open`, `may_conclude`). While a file is open no
   commit is made there, what the turn wrote stays in the task's copy, and the turn ends as failed and names the files.
   One that a message started ends as done, and a note names them; but nothing that the step says follows a turn is
   carried out, as a next step would find the work without what is in no commit yet (`flow_turn_end`): the item stays,
   says why, and keeps no outcome for later. All of this holds in the task's copies of other projects too, also for a
   file with no marks left, whose versions the agent is not given there. Nothing that is saved outside a turn's end
   goes past such a file (`commit_rest`). Where such a file has no marks left its versions are put at
   `/opt/ref/both-versions` too, as a document's are, for the agent to compare it with (`unsure_versions`;
   not for the copies of other projects). A document that a turn which was not told may have written counts as made of
   both only where a turn that was told changed it itself.
   `crates/workroom/tests/flow_told_on_the_way.py` and `flow_told_to_combine.py` hold this.
   A project may name files that a command writes, and that command (`projects.made_files`, `projects.made_command`;
   `engine/made.rs`, `worktree/src/made.rs`): a built page, a lock file. Only the person sets them, on the page
   (`project.made_files`); no workflow action or agent tool does. Where a task and the base both changed any of them,
   clash or not, Update and Finish combine the two in a worktree of their own under Workroom's data folder (`made/`),
   the named files as the base has them, and run the command there: on a copy of those files, in a sandbox like the
   check's (no network, no sign-in), after the project's setup if it has one. Of what it changed only the named files
   are taken; the rest is left out and the conversation says which. The task's branch, or the base, then moves in one
   step (`task.made_files`), so a command that fails, a Stop or a restart in the middle leaves both as they were.
   Finish still needs the commit the person read, and what goes in beside it is only what the command wrote. When
   other files clash too, the agent is asked about those alone, and the command runs on what it combined when its turn
   is done (`tasks.made_due`, kept over a restart). When the command fails, it goes on as in a project that names no
   such files, and the conversation says why. `crates/workroom/tests/flow_made_files.py` holds all of this.
   `base.check_remote = "update"` does that by itself before a task's worktree is made and before Update
   from the base merges, and says why where it cannot. A fetch that fails is a quiet record entry
   (`task.base_fetch_failed`) and holds up nothing. A repository whose base follows no remote does nothing;
   `base.check_remote = "off"` turns the look off.
2. The worktree's files are copied into an empty work copy, without git metadata. Where the file system can
   (Btrfs, XFS), a file's blocks are cloned copy-on-write instead of read and written: still a file of its own, which
   an edit on either side does not reach; elsewhere the bytes are copied.
   Tasks are copied side by side; what is about the same task (another start, Finish, Discard, a move) and a restart
   from the page wait until its turn has started (`engine/starting.rs`, `flow_starts.py`).
   Before the copy, a turn takes its place on its account and on the machine, where the person set a limit; one there
   is no room for waits in line, in the database, and starts by itself later (`engine/turn_line.rs`,
   `flow_turn_line.py`; [agents.md](agents.md#how-many-turns-run-at-once)). In that line also waits every turn of an agent the person paused
   (`engine/agent_pause.rs`): it is asked for here, before anything is copied, and again as the turn is written, so none
   slips through in between. Only the page's requests pause an agent or start it again (`engine/agent_stop.rs`), no tool of
   an agent's; what a pause stopped beside a turn that waits already is kept in `turn_behind` ([agents.md](agents.md#pause-an-agent),
   `flow_agent_pause.py`). A cut turn whose start from the line is refused stays there and is tried again every
   10 minutes, six times (`engine/line_again.rs`, `flow_line_again.py`); a refusal for "Before you start" uses no try,
   and at the sixth refusal of a step's turn the person's words go back to the item. A task that is to start after others does
   not come here before they are finished: until then it has no session and no copy (`engine/starts_after.rs`,
   `flow_starts_after.py`; [links.md](links.md#starting-after-other-tasks)).
   Once a turn's work is committed, the files it changed are held against those of the project's other open tasks, and
   what two of them share is said once to the person and to each agent (`engine/same_files.rs`, `flow_same_files.py`;
   [links.md](links.md#tasks-that-change-the-same-file)).
   How many of a task's files clash with the newest version of its project is worked out when its page asks for it, file
   by file and with nothing written anywhere (`worktree::Sides::beside`, `engine/clash_count.rs`, `flow_clash_count.py`;
   [links.md](links.md#files-that-clash-with-the-newest-version)).
   Git in the sandbox reads a view of the repository instead (`worktree::view`, `engine/git_view.rs`): a git folder
   of Workroom's own, outside every folder the sandbox can write, with no objects of its own (it reads the
   repository's object folder), the repository's branches, remote-tracking branches and tags, the task's branch at
   the commit the work copy holds, an index of that commit, and settings written by Workroom alone (the work tree is
   the work copy; no hook, monitor or other program; none of the repository's own settings, so not its remotes or a
   sign-in written in one). The sandbox is shown the view and the object folder read-only at their own paths, and
   a `.git` file at the top of the work copy names the view (written again before each turn, replacing whatever the
   agent left at that name, and never taken back), so `git status`, `diff`, `log`, `ls-files` and `blame` work there and a `git add`,
   `commit` or `config` fails with "Read-only file system". The view leaves out of `git status` the empty files the
   agent program's command sandbox puts over `.bashrc`, `.gitconfig`, `.mcp.json`, `.claude/` and the like at the top
   of the work copy while a command runs (only files git does not track). Claude Code also leaves an empty `.claude/`
   in the folder its next command starts in, so Workroom has it start every command at the top of the work copy
   (`CLAUDE_BASH_MAINTAIN_PROJECT_WORKING_DIR`, `agent/src/kinds.rs`; `flow_shell_folder.py`): below the top the
   agent and its commands see only the project's own folders. The view is brought to the task's commit before each
   turn, in place. Nothing names it in the sandbox's environment, so a project's own test that makes a repository
   elsewhere (`git init` in /tmp) works as on any computer. A check gets the same view of the commit it checks, named
   the same way. A quick chat gets none: its repository holds every other chat, and its `.git` file names a place that
   is not there. The view shows the repository's
   whole history, as `git log` in the project folder would; "Before you start" says so. A test in
   `crates/workroom/tests/flow_git_view.py` holds it. It leaves out one thing: the branches of attempts at one piece of
   work that the person has not chosen from yet, and remote-tracking branches of those names, but for the task's own
   (`branches_apart` in `engine/attempts.rs`, `flow_tries.py`). Where these cannot be read, there is no view, and the
   task's record says why (a check run in the project's own folder is about no task, and leaves no entry).
3. The agent program starts in the sandbox. It sees the work copy and not the worktree or your home folder. It is
   Claude Code, driven through its own command-line stream, or another program that speaks the Agent Client Protocol
   itself, such as Antigravity CLI, Copilot CLI or Hermes Agent ([agents.md](agents.md)). Claude Code's wall
   (`agent/src/wall.rs`: managed settings, and a hook asked before every tool call) keeps its file tools from its
   sign-in and keeps them from writing its own settings folder, so an agent cannot change its own rules. The one file
   they may write there is plan mode's plan: `plans/NAME.md` in the session's folder, a plain file with one name, from
   which the program reads nothing but the plan it shows the person.
   The agent's own folder (its home folder, or Claude Code's `CLAUDE_CONFIG_DIR`) is a folder of the session's that
   the sandbox shows writable. What Workroom does there between turns (removing settings files the agent wrote for
   itself, putting back the link to its sign-in, making Hermes' state folder) is done by handle, one name at a time:
   a link the agent left in place of a folder is removed, never followed (`engine/session.rs`, `login_folder`), so
   nothing outside that folder is removed or changed by it. A test in `crates/workroom/tests/flow_hermes_flow.py`
   holds it.
   A file the person attaches to a message that is neither text nor a picture (a PDF, a spreadsheet) is written by
   Workroom into the work copy, as `.workroom/attachments/NAME`, when the message's turn begins, and the message says
   that path. The same rule holds: each folder on the way is opened by handle without following a link, and the file
   is made new, never written through a link or over another file, so a link the agent left there makes the save fail
   and writes nothing elsewhere (`engine/composer.rs`, `save_docs_but`; a unit test holds it). Its name keeps only its
   last part. Nothing is converted or opened on the host. The folder holds an ignore file of its own, so the file is in
   no commit; Workroom puts that ignore file back before each commit, as an agent can take it out (`kept_out_of_commits`).
   Workroom keeps each attached file, a picture or a text file too, in its database (`item_files`) until the item ends,
   and before each turn puts back by the same rule what the turn's copy lacks (`engine/composer/item_files.rs`). It
   looks files up by the item whose turn it is, and no sandbox is shown the database, so no other item's agent gets
   them. They are taken away in the database step that ends the item; a daily backup from before still holds them.
4. Its network is one socket. A proxy on the other side passes connections to listed places and refuses the rest:
   the list of the agent the task runs, which is also what the agent is told it can reach.
   **Only the agent program itself gets to those places** (`crates/proxy/src/opener.rs`), so that a command cannot send
   files to somebody else's account there: the very process Workroom started, not one that runs the same file. The proxy
   tells from outside the sandbox, by what the kernel says. Before the agent program begins, the script that starts the
   sandbox's bridge says on the socket which processes the bridge is; nothing else runs in there yet. Each connection to a
   listed place must then come from a process that bridge made for it, and the socket at its other end must be open in
   the agent program and in no other process, and not be one a command would inherit. Processes are known by number and
   start time. It is looked at when the connection is asked for and again when its first bytes are here, before any is
   sent on. What cannot be told is refused, after at most two seconds of looking again while a program is just being
   started. A program whose open files are closed to others, as the helper Claude Code starts each command with, ends in
   that refusal too, unless it is in another network than the agent program and comes from something started before the
   connection was opened. What is left open there: the agent program itself could hand such a program its connection. Places in `agent.commands_egress` (none by default), and the one place of an account on a model server of
   your own or with an API key, are open to every program of the sandbox; Workroom's own tools (`/.workroom/`) are too.
   A program that turns out to be only a launcher of the real one is said by name (`engine/launchers.rs`), and a turn of
   Copilot's is refused when a file of the project would have it connect to such a place (`engine/own_lists.rs`).
   What this does not hold: it says which program connects, not who had it connect. A command that gets the agent program
   to make a request (a server it runs on `localhost`; its memory, where `kernel.yama.ptrace_scope` is 0) is not seen,
   nor is your own sign-in used in a public place. One such door is now narrowed: a Node program opens a debugger on
   `127.0.0.1:9229` when it is sent `SIGUSR1`, which any command sharing its loopback could send, and could then drive
   the agent out with its sign-in (Copilot CLI opens it; Claude Code ends at the signal instead). So for an agent with a
   way out, Workroom binds that port inside the sandbox before the agent begins (`workroom hold-ports`, which runs
   `fence::sys::hold_port` and then becomes the agent): the inspector is refused the port, so a command that merely sends
   the signal cannot open it. The hold rests on the agent not passing the held socket on to the programs it runs — the
   socket is inheritable, since it must survive the one step into the agent, so a program that still held it could
   release the port; the agents tried do not pass it on: Node, when it starts, marks the files it inherited
   close-on-exec, the held socket among them, so what it runs does not get it (seen on Node 22 and Copilot 1.0.129). A
   Node program that replaces its image with `execve` drops the hold.
   Holding the socket in a process wholly outside the agent would remove that dependency, and is a follow-up. It is held
   for every agent with egress, harmless where the program is not Node or ends at
   the signal. [agents.md](agents.md#who-gets-to-the-network) has the whole list. Tests hold it:
   `crates/fence/tests/opener.rs` in the real sandbox (a connection handed on or inherited, the relay's socket used
   straight, a second copy of the program, a command that hides itself in a network of its own, many at once, a program
   that ends before its first byte; the same tries get out where the place is open, so the tests see a leak) and
   `crates/workroom/tests/flow_own_login.py` with whole turns — where a whole turn of an agent with egress also finds
   the debugger port already held. The hold itself has `crates/workroom/tests/hold_ports.rs` against the real
   subcommand, and `fence::sys` and `fence::bwrap` units.
   The other door named above — a command an agent runs in a sandbox reading the agent's sign-in out of the agent
   program's memory, where `kernel.yama.ptrace_scope` is 0 (or the kernel has no such setting at all) — is not closed
   here, but it is named to the person. In a sandbox it is a gap only for an agent other than Claude Code: Claude Code
   runs each command in a process namespace of its own, so a command of its cannot reach the agent's memory, while
   another agent runs its commands beside itself. (Without a sandbox any agent already runs with the person's full
   access, sign-in files included, so this setting is not what guards it there.) So where an agent other than Claude
   Code may run and the kernel does not restrict it, `workroom doctor` and the setup page warn, naming the agents and,
   where the kernel has the setting, the one line that closes it for every sandboxed agent on this computer
   (`sudo sysctl kernel.yama.ptrace_scope=1`); Workroom does not change the host setting itself. Closing it from inside
   the sandbox — a preload that sets the agent process non-dumpable — is in development: it has to leave the agent's own
   egress working (the proxy reads the agent's open sockets through `/proc`) and be confirmed live before it ships, so
   for now the warning is the whole of it.
   An agent chosen for one task (`agent.kinds`) gets its own list, never the
   project's list for another agent. A listed name is never joined to an address of this machine, a link-local one
   (where a cloud answers metadata requests) or a multicast one, whatever DNS says the name is: only an address
   written in the list reaches those, and `localhost` (or a name under it) reaches loopback alone. A list that names
   this page's own port is refused when the session would start (409), as a model server on it is (below). Both have a test (`crates/proxy`, `crates/workroom/tests/flow_local_models.py`).
   A task chosen to run as an account, a second login of the same program
   ([agents.md](agents.md#accounts)), is shown that account's sign-in file and no other. A task that runs as a
   local-model account ([agents.md](agents.md#local-models)) reaches the person's own model server and no other
   place, and is shown no sign-in; a password that server asks for is added by the proxy, as a key is. A task that runs as an account with an API key
   ([agents.md](agents.md#api-keys)) reaches the one place the key is for, through the proxy, which adds the key
   outside the sandbox; the sandbox holds a placeholder.
5. The page shows what the agent says, and you answer what it asks. A request to use a tool is decided by one gate
   (`engine/gate.rs`), whether Claude Code's stream or an ACP agent asks it: a request that names the sign-in is
   refused first, then one the settings as they are now cannot be read for, an edit in plan mode and a change in a turn
   that may only read; the rules and your grants decide the rest, and what they leave is asked of you. Each decision
   is written to the record the same way for both (`permission.rule`, `permission.ask`). Tests in `engine/gate.rs` and
   `crates/workroom/tests/flow_acp_flow.py` hold that both protocols are refused and recorded alike.
   A file tool's request (Claude Code's `Read`, `Write`, `Edit`, `MultiEdit`, `NotebookEdit`; an ACP agent's `read`,
   `edit`, `delete`, `move`) is looked at for the sign-in by the paths it reads or changes (its places, a diff's path,
   the path fields of its input) and its title, not by the text it would write: an edit of a file that only mentions
   a sign-in's name is not refused. Each path is looked at as written, tidied by its text (`.`, `..`, doubled `/`), as
   a `file://` address's path, and with the links on the way followed by name from the work copy (which the sandbox
   shows at its own path, so a link the agent made there leads here where it leads there); a path through `/proc` or
   with too many links is refused, since where it leads cannot be told. A command, a search, a fetch, any other tool,
   and a file tool whose paths cannot be found are looked at by their whole text, as before. This is a guard by name
   at the moment of the request, not a boundary: a command can reach the file without naming it, and a link can be
   changed after the check. What keeps Claude Code's tools from the sign-in is the wall (step 3); what keeps any
   agent's is that its sign-in is shown only as long as its program needs it (`agents.md`). Tests in
   `agent/src/guards.rs`, `engine/gate.rs` and `flow_acp_flow.py` hold both ways: the edit that only mentions a name
   goes to the rules, and a path at the sign-in, however written or linked, is refused.
   ACP version 1's answer to a request carries no words, and Antigravity CLI ends its turn without a reply on any
   refusal, cancelling the calls it sent with it. When the adapter announces `"_meta": {"steering": {"supported": true}}`
   at `initialize` (for example pi-acp 0.0.36 or later), Workroom queues the person's refusal words first, sends them
   into the running turn via `_session/steering` (where the conversation has a name), and waits up to two seconds
   without holding a lock before writing the refusal. Only `"outcome": "injected"` takes the words out of the line and
   shows them as a message that went into the turn; any other answer, an error, or no answer before the turn ends
   leaves them waiting. When words wait after a turn, refusal notes of the same turn are joined into one message for
   each person who said no, in the order said, leaving messages the person wrote in between where they stand.
   Messages typed while an ACP agent works, "Send now", and messages from other agents still wait. When an ACP agent
   ends a turn without a word after a rule refused one of its requests, the turn is not a failure: the conversation
   says what was refused and why, and Workroom tells the agent the same in a turn it starts for it at once (by
   `workroom` in the record), so it can go on.
   Once in a row: an agent that stops on a refusal again fails the turn with words that name the refusal, and a message
   of yours that waits goes to it instead of Workroom's.
6. The work copy is read back into the worktree, and the program commits it on the task's branch, leaving out build
   output such as `__pycache__` that the project does not track. A new link comes back only where its text shows it
   stays put (`fence`, `copy.rs`): inside the work copy, or into `/usr` or a tool folder, which every sandbox shows at
   the same place. So a Python `.venv` or a `node_modules/.bin` the agent made is whole when a later sandbox is handed
   the worktree; a link that leads anywhere else stays out and is named. If you gave the project a check command (`make test`,
   a linter, anything that ends with 0 when the work is fine), the program runs it on that commit, in a sandbox of its
   own with no network and no sign-in, and shows you the result (or only when you ask, or when you finish the task, if the project says so). The
   check gets the commit's files, not the worktree: nothing the agent or a tool left there and did not commit, and
   none of the agent's build output. Only the build output of the task's earlier checks is kept beside them, so a
   build need not start from nothing each time; where the check runs at Finish it is that of checks of the same commit
   alone. A task's first check starts from the build output of the check copy of a merged task, the last one whose check
   copy was made for the very commit that went in and for no other (`check::Holds`, `keep_as_seed`; kept at that merge,
   given as second names of its files, never written through). So whatever made it is code that went into the
   project: not what an earlier commit of a task built and a later one took back, nor what a check built with
   folders carried in from a worktree. When a keep is undone, that copy goes, and no task's copy from before it is passed on
   or gone on from at Finish (`built_counts_no_more`); a task that has the undone work in its own commits builds it again.
   Where there is none, it starts from nothing. Build output that has grown past
   what a sandbox is handed (`machine.copy_size`; when nothing is set, the project's own size and 4 GiB) is removed, with the project's, and the check runs once more on
   the commit alone, saying so in its first line. What the check carries in from a worktree is never passed on. A prepare step that fails, or a program that is not there, means the check could
   not run: that is not a failure.
   A task's own copy grows the same way, by its agent's builds. When it is past what a sandbox is handed, or a turn
   leaves more than can be taken back, the program makes it smaller in steps and stops as soon as it fits
   (`engine/big_copy.rs`), whatever started the turn. First it deletes caches that only make the next build quicker:
   cargo's `incremental` folders and the Python tools' caches. Then it moves whole build folders out of the copy, the
   biggest first, looking again after each. They are kept in `set-aside/` of the data folder for one day, or until the
   task ends if that is sooner, and the conversation has a button that puts each back
   (`POST /api/tasks/N/put-back`), unless the copy would be too big again or something is at that place. When the disk
   is short of room (less than 2 GiB would be left after another build of that size) no whole folder goes by itself.
   What may go is only what git ignores whole and a known tool made and makes again with no network, as the files in
   it show (`worktree/src/made_again.rs`): cargo's folder for each profile, Maven's `target`, Gradle's `build` and
   Next.js's `.next`, each only when nothing else lies in it. A `CACHEDIR.TAG` alone proves nothing: model caches and
   cargo's downloads have one too. Downloads, a build folder with downloads in it, .NET's `bin`, the folders of other
   tools and what the check carries in never go by themselves. When that is not enough, the conversation says
   what is too big and what helps, in words for someone who knows nothing of git or builds (the rest is under
   Details), with a button for each big part git leaves out or this task made, and the person decides. The project's
   own files are never offered: the person is told to move them out of the project's folder, since every task starts
   from a copy of it, or to add a smaller folder. A Start pressed again after one that was refused begins from the
   project as it is by then (`worktree::start_over_at_base`), so that moving them helps. In the middle of a
   turn nothing is cleared: an agent whose `run_check` is refused for the size of its work copy is told which build
   folders are big, and deletes them itself.
   What Workroom keeps for a task's runs in its data folder (what they built, the copy its check runs on, what the quick
   check keeps, the folder of a run that was cut off) goes by itself when the disk is short of room, the stillest task's
   first, and after some days without anything in the task (`engine/disk_room.rs`,
   [agents.md](agents.md#room-on-the-disk)). The file begins with the closed list of those folders; nothing else is ever
   removed by it. A task is looked at again under the gate its turns start through, and a folder is moved aside under the
   lock that says whether a run uses it, never through a link; its files are deleted after.
   The commands you write for a project (the check, its prepare step, the setup, the command that writes its made files and the command after Finish) and an
   agent's `run_check` are run by bash (`/usr/bin/bash`, else `/bin/bash`) when the machine has it, and by `/bin/sh`
   when it has not (`engine/shell.rs`). So `set -o pipefail` and `[[ ... ]]` work wherever bash is there. A failure
   inside `$(...)` still stops a command under `set -e`, as with sh (bash before 4.4 cannot do that, and goes on).
   The command after Finish, and what it starts, is not given `BASH_ENV`, `SHELLOPTS` or `BASHOPTS` from your
   environment. A line written for dash, the sh of Debian and Ubuntu, does something else in these places:
   - `{a,b}` becomes `a b`; quote it to keep it as written.
   - `echo "a\tb"` prints the `\t` as written; `printf` prints a tab with either shell.
   - `cmd &> file` sends both outputs to the file; sh runs `cmd` in the background and empties the file.
   - `$'...'` is a string with escapes; sh keeps the `$`.
   - `UID` cannot be set; write `env UID=1000 cmd`.
   - After `. FILE` for a file that is not there, or a `set` option bash does not know, the command goes on unless
     `set -e` is on; sh stops.
   - With `set -u`, an unset variable ends the command with 127; sh ends it with 2. A check then says it failed, and
     at which variable.

   For sh itself, write `sh -c '...'`, or put the lines in a script and run `sh SCRIPT`.
   **Every part of such a command counts**, each program of a pipe and each command of a row, not only the last, whose
   end is all that a shell gives (`engine/parts/`). The command runs exactly as written: `pipefail` and `errexit` stay
   off. Bash is asked, by a `DEBUG` trap in front of the command, to say before each command how the one before it
   ended, and by an `ERR` trap what failed with nothing to handle it (a loop whose file is not there), on descriptor
   219, which leads into the run's error output; Workroom takes those lines out again before anybody reads it (after
   Finish they go to a file of the run's own folder). They change no boundary: a sandbox is given nothing more, and a
   program that writes such lines itself can only make its own run look better or worse, which it can do with its end
   and its output already. It cannot fill Workroom's memory with them: at most 120,000 lines and 16 MB are kept of a
   run, and one that wrote more is not known. All shells of a run share one budget of 30,000 commands, which bash takes
   from descriptor 218; past it no command is named any more, and only what the `ERR` trap sees is known. These ends are no failures: what `||`, an `if`, `while` or `until`, or `!`
   handles; one the next command looks at (`[ $? -eq 1 ]`, or a kept `rc=$?` that is used); 1 from a program that
   answers with it (`grep`, `diff`, `cmp`, `test`, `which`, `pgrep`), also where something else hands that end on: a
   variable set to `$(...)`, a function (`return $?`), `wait` for that job, an `eval` of one command, or a pipe under
   `pipefail`; and a broken pipe (141) before a program that had read enough (`head`). An end of 2 or more that is handed
   on is a failure, as it is for `grep` itself, and where the program behind an end of 1 cannot be told, it is not known.
   What nothing here can tell is said and counted as neither: a program before `head`, `grep -q` or `sed q` that ended with
   another error, which may have come of the broken pipe; what `sh -c '... | ...'` runs inside, since only its own end
   is seen; a program put in the background that no `wait NUMBER` asks for; a command that looks at the shell itself
   (`trap -p`, `$-`, `set -v`), which is not followed so that it sees what it would see; more than 30,000 commands in
   one run, where it has a pipe, a `&&` or a program in the background; several commands that `eval` makes; a program
   started with `coproc`; what the command's own `trap` runs, when a part of that fails or stands in a pipe; a machine
   with no bash. A script or a Makefile is one part, whatever it runs. A followed command could notice that descriptors
   218 and 219 are open and that a shell array `_workroom` is there; bash says a line such as `Killed` where a signal
   ended the last program; and each command costs about 0.1 ms more, which only a loop of thousands shows.
   What this makes of a run (`engine/verdict.rs`):

   | Command | A part failed, its end 0 | It cannot be known |
   |---|---|---|
   | the project's check | failed, with what is new and `PART \|\| true` as the way to allow it | neither: the task is not ready, and waits for you |
   | an agent's `run_check` | failed | neither |
   | the quick check | it found something | neither |
   | the check's prepare step | the check could not run | the check goes on, with a line that says so |
   | the setup, and what writes made files | it did not end well | it goes on, and says so |
   | the command after Finish | failed | neither |
   | a workflow's `bash -c` | `failed` | `ok`, and the item says what is not known |

   For the first two the output is read as well, for a failed test or an error that it names, and for words that say no
   test ran (`running 0 tests` alone, `no tests ran`, a test file that is not there). A count of none (`FAIL: 0`,
   `ERROR: none`) and a test marked `# TODO` name no failure. The project's own check goes by how its parts ended, since
   a test that passes may log an error on purpose and the agent cannot change the command: when every part was judged
   and ended well it has passed, and what its output names is told beside that. The agent's run of the same check gets
   the same mark. A command that an agent put together itself is then not known to have passed. Where the project's check
   is not known to have passed, the page says what you can do: finish anyway, or put its lines into a script. A check
   that ended with 0 and failed by a part before its end is sent to the agent too, which can fix that part; it is told
   that the command is yours to change. Tests are spoken of only where the output holds a test program's words. The output of the others is never read.
   The check runs on a task's work only, never on a branch of your own, and nothing is merged because of its result.
   A project may have it hold work back: with the check at Finish (below), work goes in only once a check of that very
   commit has ended and you know what it said. In the other projects nothing is refused because of it, but for a check
   that still runs when you press Finish and then fails: the task leaves the line, and you decide, or its own
   workflow does where the step it is in names an outcome `failed`.
   No check follows a turn of a task with no change of its own (it would be a check of the base), nor a turn that an
   update from the base follows at once: the check is then of what the update made.
   A check that fails after a turn goes back to the agent (`engine/check_fix.rs` and `engine/check_fix/`): Workroom
   names the tests it failed on, read from the words test programs print (cargo, pytest, Go, Jest and Vitest, TAP,
   RSpec, or a compiler's errors), and starts a turn of its own (by `workroom` in the record) that sends the agent
   the command, those tests and the end of the output, so it fixes the work and the check runs again on its next
   commit. It does so up to the
   project's number of times in a row (2 when it says nothing, 0 never); a message of yours starts the count again,
   and a failed check that was not sent has a button that sends it as your message. Where the task's workflow waits for
   the check in its step (`run_check`), Workroom sends nothing: the workflow decides
   ([workflows.md](workflows.md#the-projects-check-in-a-step)). The agent is told that the check
   is how the project's work is verified, and not to ask you to run tests or checks.
   The agent can run the check, or one command of its own (only the tests that failed, say), itself with Workroom's
   `run_check` tool: on its work copy as it is then, committed or not, in the check's sandbox with what you let the
   check use (a command of its own is refused where your rules let agents run no commands, and is asked about like its
   other commands where its work has no sandbox: `Engine::may_run`), for as long as the check itself may run, and no longer than 10 minutes with nothing written (it is stuck
   then; time it is paused in for want of memory does not count: `check::Limits`). Its work copy is not changed, and the
   folders a run builds that the project ignores (`target/`) are kept for its next run, at the same place
   (`check::built_out`), so a build with nothing new is quick. A folder of its work copy that the project ignores and that
   holds nothing does not stand in the way of that (`check::nobodys`).
   A run goes on by itself (`engine/check_line.rs`): the call that asked for it comes back once the work copy was read
   and 3 more seconds passed, with the result or with the run's number, and the agent gets the result with `wait_for`.
   The result has the end of the output: at most the last 12,000 bytes, and only the last 2,000 when the run passed, names
   no failure and did more than read (`check_fix/words.rs`, `short_answer`), as what an agent is told stays in its conversation. With
   `"output": "long"` in the call it has the 12,000 then too; `run-check`, below, always asks so.
   A wait for a run also comes back when another run that the agent asked for in the same turn has ended without passing
   and no answer has told it so yet, and names that run: Claude Code gives the answers of a step only when the last is back.
   Runs of one task use the same folders, so they go one after the other; one asked for while another goes waits in
   line, and the agent is told so at once, and behind which. A run that still waits when the turn ends is not made; one
   that goes ends by itself, and the next turn can still ask for its result. When a person stops the agent, or finishes or
   discards the task, it is ended too.
   A run lives in the running program, so a stop of Workroom (a restart, an update, a crash) ends those that go and
   those that wait. The next start closes each of them in the conversation (`engine/cut_runs.rs`): the page says that
   the restart ended the check, the turn that goes on is told at its start which of its runs ended so, and `wait_for`
   answers the same for each. None of them is run again by itself: the agent asks again for what it still needs.
   The first start of a Workroom that has this (an update that brings it) also closes what earlier programs left
   open, among its newest 50,000 events: without a time, and without telling a turn, since nobody knows which stop ended them.
   Just before its sandbox starts, a run takes a place on the machine (`Lines::place`), and so do the project's check,
   its setup, the command that writes its made files and a workflow's command: with too little memory free for one more they wait, oldest first, before their
   time begins; a setup that took little the last times (`engine/command_memory.rs`), and Workroom's own
   reader for a check in the person's own words, held to what it was measured to need, wait for little (`flow_heavy_commands.py`; [agents.md](agents.md#heavy-commands-wait-for-each-other)).
   An agent program that takes no remote tools (Pi through its ACP adapter, say) runs the same from its shell:
   `run-check [--quick | COMMAND]` (`run_check_cli.rs`) is this program shown read-only in the sandbox under that name, first on
   the PATH, and asks the same tool on Workroom's own path through the sandbox's relay socket; it ends with 0 when the
   run passed, 1 when it failed, 2 when it could not run and 3 when it is not known to have passed. Claude Code's sandbox does not get it: it has the tool. The conversation and the record (`check.tried`) say each run. What a failed check sends the agent is short: the tests
   named, the errors, the last 30 lines (of a check in CI, what its first failed job said, below); and the
   lines that said a failure are kept from all of a long output, where only its end is kept otherwise.
   A project can also have a quick check (`engine/quick_check.rs`, [quick-check.md](quick-check.md)), with a check or
   without one: a command of yours that the agent asks `run_check` for, on the files its task has changed. It runs in the
   check's sandbox with two folders more: the lists of those files, read-only, which Workroom writes from git's view of
   the work, and one folder of the task's own that the command can write and that is kept until the task's copies go.
   That folder is the only thing outside the copy of the work such a run can write, and no other sandbox shows it, the
   agent's own neither: a socket made in it could be reached even where the folder is read-only, and would join two
   sandboxes that are apart. The command runs files of the agent's own work copy, and those can write the folder, so what
   is kept there is no proof of anything. It stands in the line of the agent's runs like any
   other, but ends with the turn, however that ends. A folder that is left by a task that is merged,
   discarded or gone is removed at the look after a start (`workroom.tidy`). How it ended is read from the exit codes
   of its parts alone, never from its words: an end by a signal, such as the system's when memory runs out, is "could not run", not "found something". It writes nothing to the table of checks, so no task is ready, or refused,
   because of it; the record has each run as `check.quick`.
   A project with both can have its quick check after each turn and its check at Finish (`check_when` is `finish`,
   `engine/quick_after.rs`). The program then runs the quick check itself, in the same line and sandbox, and keeps how it
   ended in a table of its own (`quick_checks`): whatever asks whether the check passed reads `checks`, and finds nothing
   there. A step of a workflow can wait for that run (`run_quick_check`, `engine/actions/quick_step.rs`), or start one where
   there is none for the work: its answer is read from `quick_checks` alone, so wherever the step leads, Finish still asks
   for the check. When the quick check is taken away, or goes with the task that made it, the check stays at Finish and nothing
   runs after a turn.
   A person who writes no command can ask for one from their own sentences (`engine/own_words.rs`). The agent of an
   ordinary task writes it into the project's files. So that it has no reason to run a command, the program first puts
   the file that reads yours into the task's copy, following no link, and runs it there in a sandbox like the setup's
   (no network, no sign-in); what it says of your files goes into the agent's message (`check.described`,
   `flow_own_words_alone.py`). No rule on commands is loosened for it. After the agent's turn the program tries the
   check on the task's commit, in the same sandbox with the same folders (`check.shown`): on an example the check must
   let through and a made-up mistake it must catch. It is tried only when the file that reads yours and reports,
   `quick-check/look.py`, is byte for byte the program's own. That keeps an agent's mistakes from looking like a check
   that works. It is no proof against an agent that means to deceive: the rules beside it are the agent's code, run in
   the same Python, and could print a result of their own, so you review them as other work. Rules that do not work go
   back to the agent, at most three times in a row; what is owed after a trial is kept in the database, so a restart does
   not lose it (`flow_own_words_between.py`). Only you can say yes (`project.own_words_yes`), to the git tree
   that was tried, and the project's quick check is set only once a commit of the project holds that tree. Each time an
   agent asks for the check, its files in the sandbox's copy of the work must be that tree, byte for byte but for the
   line ends git writes itself (CR LF for LF), with no file more, or nothing runs, and the agent and you are told why;
   rules that changed since are tried and shown to you again (`flow_own_words.py`).
   A project can have a build made ready for its new tasks (`engine/ready.rs`, [ready-build.md](ready-build.md)). The
   program runs a command of yours on the files of the base branch's newest commit, in the check's sandbox with nothing
   more shown to it, and keeps what it built in a folder of its own that no sandbox shows. It never takes anything from a
   folder an agent's run wrote in, or one task could hand its build to the next. A task's first `run_check` gets a copy:
   new files, put into the run's own copy of the work, where what the task's earlier runs built was put already. The copy
   may be made before that run, while the agent reads (`engine/ahead.rs`): in the same folder of Workroom's that no
   sandbox shows, never as links to the kept build's files, held against a list of hashes from when the build was made,
   and taken by the run only once it is whole (`flow_ready_ahead.py`). So the
   check's sandbox is handed that one thing it was not before, and a write there reaches neither the kept build nor
   another task. Runs that start from such a build, and the build itself, find that same copy of the work under another
   name, `/workroom/work` (`fence`, `--work-same-place`), since tools write whole paths into what they build; it shows
   nothing more, and the fence refuses a read-only folder shown on, in or above that place. The project's own check does
   neither. A build that failed or was cut off is never used, nor is one for files with a link that is new
   or leads elsewhere, or that lack one the build saw, but for what Cargo
   made of it (`engine/cargos.rs`), as Cargo notes itself what it built from which file; where a link leads is never looked up, or the sandbox could learn what this machine has. A
   file counts as the one the build saw only when its content is the same and the agent has not written it since its
   first turn, or its tests would try what was built before a change (`flow_ready_build.py`, the tests in
   `engine/ready/settle.rs`). In a task with no ready-made build the runs that go on from each other are given their files by the
   same list, so a file put back with its old time, or written while the run before went, is new to the next.
   A project can have its check run in its own CI on GitHub instead (`engine/check_ci.rs` and `engine/check_ci/`, `check_ci`), when you turn
   it on: Workroom makes a commit of the task commit's files by your git identity, pushes it as you, with your git
   hooks, to `workroom-check/tN` on the project's GitHub remote (made new each time, deleted once read), waits
   for that commit's checks and check suites (`gh api` on the repository the push went to), and
   reads a failed GitHub Actions job's log for what failed. Handed over of it are the lines that said something
   failed, the first of them with a few lines around (8 before and 5 after, so a deep traceback lacks its outer
   frames), then the last 25 lines up to the end of the step that failed (the log's last
   `##[error]Process completed with exit code N.`), not the clean-up after it. A log with no such line gives its own
   last 25 lines instead. The agent is sent this of the job that failed first only (the last is often one that
   just says that another failed), at most 4500 bytes: where it is longer,
   its middle is left out. The commit is as public as the repository. In CI the
   agent's code runs outside the sandbox, with the network and whatever the CI gives a push to the branch, so the
   setting says to give those branches no secret, and a commit that changes `.github/` is not pushed. A failed run is
   the check's failure, kept, shown and sent back as a local one is; a run the code cannot have caused to end so
   (cancelled, waiting for approval, not started, out of time) is an error, for you. So is a job that only reports
   whether the others passed and failed because one of them was cancelled: one that began when a cancelled job and
   all else of the same run of the workflow was over, and failed within two minutes, is taken for that. Nothing is
   sent to the agent, and its page is shown to you. A failure of the code's own beside it goes back as ever, with its
   own log only. Your CI must run on pushes to `workroom-check/*`; when no check starts within 4 minutes and GitHub
   has made no run of the commit, the check could not run. A run that GitHub has made and not begun, because its
   machines are all taken or other runs go first, is waited for, and the task says that the check has not begun yet.
   The limit, `machine.command_minutes`, is for the time the project's checks run; waiting for a free machine, or for
   other runs to go first, does not count, and is given up after six hours in all. Where nothing of the check has run
   for 4 minutes and something is left, the task says once that it waits. Until the commit's run is found, the task says which stretch the check is in and since when (fetching the
   base, asking the remote for an old branch, taking that away, pushing, waiting for a run), once that has lasted 5
   seconds; the check's output keeps how long each took. Each of these calls has five minutes. One that runs out is
   noted there, with how long it was waited for. A fetch, a question or a taking away that runs out is passed by, but
   for a fetch in a project whose base was never fetched: then the check could not run. A push that runs out is named
   in the error.
   If either time runs out, the check ends with an error that says which, and Workroom asks GitHub to cancel the
   runs of the jobs that are left, or all of the commit's where no job is (the error or the check's output says when
   GitHub did not). Beside such a job, another workflow's run that has no job yet may still begin, and is not read. A run that ended without a check, as one cancelled before it
   began does, ends the check with an error that says that; so does GitHub not saying, four times in a row, which
   runs the commit has.
   A project that checks in its CI can also have the CI run what failed once more, for tests that fail now and then
   without a fault in the work (`check_ci_again` is `once`; `ci_again` in `POST /api/projects/N/check-command`; off
   unless you turn it on). Then a failed job whose lines, those Workroom would hand to the agent, name a file the
   commit changes (by its whole name, or by its name without the ending when that has six letters or more and is a
   made-up name such as `check_ci`, or is joined to another name as in `engine::restart`, `app.restart` or
   `src/restart`; an ordinary word in a sentence names no file)
   is the check's failure at once, as ever, and so is one whose lines Workroom could not read (a
   check of another CI among them). One that names none is not: Workroom waits for the
   commit's other checks without stopping them, asks GitHub once to run the failed jobs of that run again
   (`rerun-failed-jobs`), and reads on until the run says it is at its second time and has ended. A check that
   passes then has passed, and its reason says so and names what failed the first time, with those lines kept in
   its output, so a test that comes and goes stays in sight. One that fails again is the check's failure as soon
   as it fails, says both times, and names the tests of the second time (a Workroom that restarted between the
   two times knows only that a check that passed was run twice). Whether a file is named is a guess from
   names, and most real faults name none (a changed file that breaks another file's test): they reach the agent
   one run later. There is no third time: GitHub counts the times a run has run, so a Workroom that restarted
   meanwhile waits for the run it finds and does not ask again. When GitHub refuses the ask, the first failure
   stands and the output says why. Where GitHub refuses that ask, or the ask to cancel a run of a check that is
   stopped or gives up waiting for the run to begin, for lack of permission, the check also says once which
   permission gh's key needs ("Actions: Read and write" for the repository). An ask to run something once more that is
   refused for that, here or for a pull request (below), is also kept for the project (`check_ci_refused`: when, and which
   key needs what), for gh's key and git's apart: it stands beside the setting, and you get one notification for each key,
   until GitHub takes an ask with that key or you turn the setting off (then the next notification still comes only after
   an ask with that key was taken). The time a check may take holds for both times together: past them the check could not run, which goes to you and not to the agent.
   What else a check may use is yours to turn on, for each project: sandboxes of its own (the calls
   that takes are open in the check's sandbox, which has no relay to the network; of the agents, they are open to Claude
   Code alone, for the sandbox it puts each command in:
   [below](#claude-codes-sandbox-inside-workrooms)), and this machine's Playwright browsers, read-only, with
   `/etc/fonts`. Every sandbox may run 4096 processes and hold as much memory as `machine.sandbox_memory` says: half of the
   machine's when nothing is set, at least 4 GiB, and at least 8 GiB for a check with either. Every check, and a setup, may take
   as long as `machine.command_minutes` says, an hour when nothing is set (`engine/sandbox_room.rs`). With the browsers on, the
   agent's own sandbox gets them as well (`check_fix::BrowserParts`: the folder in `PLAYWRIGHT_BROWSERS_PATH`, links
   to its newest Chromium first on the `PATH`, `/etc/fonts`) and such a check's memory, so the
   agent can drive a page itself; its browser reaches no more of the network than the agent does. An ACP agent's conversation that goes on (loaded again, or kept open) is told the project's note
   on its work again when it changed since the conversation was last told it (`sessions.told_work`), so an agent
   whose conversation began before the project had a check, or before `run_check`, learns of them.
   Besides where it runs, every author agent of a project is told what to do before it judges the work
   (`engine/guidance.rs`): find out why a thing is there (what uses it, its history in a git project, signs it is kept
   on purpose) before calling it unused, and name every difference before calling two things the same. It hears the
   project's last finished tasks by title, and that what it could not test goes in its reply's first lines. How much an
   agent does on its own before asking is never Workroom's to say: its notes take no stance. The person says it in their
   standing notes, a named agent's "Decides alone / Asks you about / Never", or a workflow's step; setup's rules step
   asks it once in plain words (`POST /api/orgs/ID/initiative`) and writes the answer as one paragraph of the
   organization's notes, which they change on the Organization page like any other. A git project with no check tells
   you once, when its first task starts, that nothing checks its work; a plain folder never does. When nothing the task
   took (its organization's notes, its named agent's sections) says how much agents decide, you are told so once an
   organization, when a task starts, with where to say it. An agent is named the parts of the project that look kept
   unchanged on purpose (`pinned.rs`): the folders of files a checksum list (`*.sha256`, `SHA256SUMS`) names, git
   submodules, and folders named `vendor`, `vendored` or `third_party`, so that it leaves them as they are.
   A project that asks for a newer Python or Node.js than the sandbox shows (`requires-python`, `.python-version`,
   `.nvmrc`, `.node-version`, `engines.node`) is said so (`runtimes.rs`): when the folder is checked before it is a
   project, with the setting that shows the newest one this machine has in the usual places (uv's and pyenv's Pythons,
   nvm's Node.js) as a tool folder; to you once a project, when a task starts; and to the agent each turn, so it says so
   first instead of trying to install one with no network.
   Every kind of agent is given Workroom's own tools (`run_check`, the memory's, the project files', `ask_user`), the
   way its program takes tools (`agent::acp_servers`, `chat-agent/src/servers.rs`, `agent/src/pi_tools.mjs`): over HTTP, or
   as a program in the sandbox, `workroom-tools` (`tools_bridge.rs`), which is this program shown read-only and passes
   each request on to Workroom's own path. It adds nothing an agent could not reach before (a program in the sandbox
   that speaks HTTP can call the same path): what bounds an agent is its task's settings, which decide the tools the
   path offers. `crates/workroom/tests/flow_same_tools.py` holds that each kind is given the same ones.
   A slow thing an agent asks Workroom for holds up none of the quick things it asks for at the same time. Workroom
   answers each call in a thread of its own, but the agent program decides when it sends them: Claude Code 2.1.354
   (measured in December 2026 with a stand-in model and tool server) sends calls of tools marked `readOnlyHint` side by
   side, and any other call alone, so that a quick call after a slow one was not even sent until the slow one was
   answered. So the tools that change nothing are marked, those that save something are not (they keep their order), and
   one that may take long comes back within seconds while its work goes on; `wait_for` gives what came of it
   (`engine/wait_for.rs`). Only `ask_user` and the two web tools stay open while the person decides; Workroom's own agent program makes
   such a call after the others of its step. `crates/workroom/tests/flow_slow_calls.py` holds this.
   A project's setup (`engine/setup.rs`), when you give it one, runs before the agent starts in a new sandbox: on the
   agent's work copy, in a sandbox of its own made as the check's is (the project's tool folders and read-only
   folders, no network, no sign-in, no git metadata), never in the agent's sandbox, which may show the sign-in and
   has the agent's network. What it wrote is brought back into the work copy before the agent's program starts; one
   that fails is said, and the agent starts without it. A stop ends it at once, nothing it wrote is kept, and it runs
   again before the next turn. Every sandbox has an empty `/tmp` and `/var/tmp` of its own, on the disk
   ([below](#scratch-files)).
   A project whose lists pin Python packages (`requirements*.txt`, `uv.lock`) can have them downloaded once, by the
   person's press of Download packages (`engine/packages.rs`): on this machine, for the Python the sandbox runs, only
   the prebuilt files the lists name, their hashes checked, so nothing of the project runs: pip is given a list Workroom
   writes from the project's, of package names and versions only (`engine/packages/lists.rs`), works in an empty
   folder, and finds no program or module that is a project's own. A line that names a folder, an address or another index is left out, and the person is told which; a list
   that names an index in place of pip's own is downloaded once that is pip's own on this computer. All goes into a folder beside
   Workroom's data folder (never in it), shown read-only at its own path to the project's agents, checks, setups and
   workflows' commands, with `PIP_FIND_LINKS`/`UV_FIND_LINKS` naming it and, where the sandbox cannot reach the
   package index, `PIP_NO_INDEX`/`UV_OFFLINE`. The project's own install then works in each sandbox, in the folder it runs in. A
   project that asks for a newer Python than the sandbox runs (`runtimes.rs`) is refused before anything downloads, and
   a failure is said in one sentence (`plain_failure`) with pip's output kept behind it.
   By default the agent program ends with its turn, so nothing of the agent runs between turns. With
   `agent.warm_minutes` set ([agents.md](agents.md#keeping-agents-ready-between-turns)), a program whose turn went
   well is kept for the next turn of the same session instead, held still: before the work copy is read back, every
   process of the sandbox is stopped with `SIGSTOP`, which no process can catch or ignore (`fence/src/pause.rs`).
   Behind bubblewrap the process tree is the whole sandbox (a process namespace of its own; one made inside it, for a
   command of Claude Code's, is part of the same tree), so nothing there writes the work copy while it is read back,
   reaches the network, or runs at all until the next turn lets it go on. The rules are asked at every request as in any turn, and the sign-in is taken
   out between turns as it is after any turn (an ACP agent is not shown it again: its conversation is open). The
   program goes on only for a turn started with every same word, rules, model, thinking level and mode, in the same
   conversation, in the same sandbox; anything else ends it and starts one afresh. It also ends with its sandbox
   (a change of the settings it was made from, the branch moved by anything but the agent's own commit, `Update from
   main`, Finish, discard, a restart), when the turn that kept it failed after all, after the minutes set unused, and
   when more than four are kept (`engine/warm.rs`). A unit test in `fence/src/pause.rs` and
   `crates/workroom/tests/flow_warm_turns.py` hold that a held sandbox writes nothing.
   The same signal holds single commands while the machine is short of memory (`machine.pause_below`,
   `engine/memory_watch.rs`, [agents.md](agents.md#commands-pause-while-memory-is-short)): a sandbox of a command of
   Workroom's own as a whole, or, in an agent's, the topmost shell below the agent program with all it started, never
   the agent program. Each process is stopped after its parent and let go before it, or a shell with job control would
   take its command for stopped by the person and leave it. Only processes in the tree of a sandbox Workroom started
   are ever signalled, through a handle to the process. A pause ends nothing and allows nothing: the sandbox, its rules
   and its end with Workroom are as before. `crates/workroom/tests/flow_memory_watch.py` holds it.
   What a turn wrote can fail to come out of the sandbox: a folder or file is closed, in the task's folder or in the
   agent's copy, or the copy is too big or nested too deep. The turn then fails and nothing is deleted: the work stays
   in `sessions/sN` in the data folder, and why is written down for the session (`sessions.work_pending`), of the
   task's own work and of each other project's, all at once. While that stands nothing empties the folder: not a Finish,
   a Discard, a restart or a look for room. The conversation says what helps (`engine/not_kept.rs`, `what_helps`): the person
   opens what is closed in the task's folder, the agent what it closed in its own copy, told apart by looking at both, and
   the next turn in the same sandbox brings all of it back. Any other reason gets no advice. Before a Finish the page's
   question names the work that is missing, why and where it is (`left_behind` in `GET /api/tasks/ID/diff`), and
   `workroom task finish` refuses with the same words but for `--anyway`; no workflow and no tool of an agent's finishes a
   task. The API itself does not refuse. The conversation says it after a Finish and a Discard, which is not held back.
   A new sandbox starts from the task's folder: `sessions/sN` is set aside as `sessions/sN-kept-TIME` first, and the
   conversation names that. Nothing clears those folders, and the look at disk room does not count them. The tests are
   `crates/workroom/tests/flow_left_behind.py`, `crates/workroom/tests/flow_left_behind_cut.py` and
   `crates/workroom/tests/pages-left-behind.mjs`.
7. You read the diff, and merge it or discard it. Workroom runs no review of its own: an agent that reviews is a step
   of a workflow the person writes ([workflows.md](workflows.md)), an agent like any other, with no boundary of its
   own.
   After a merge the task's worktree is removed, and its branch deleted only when the base branch holds its last
   commit and no worktree has it out (`engine/tidy.rs`); a worktree with anything not committed in it stays, but
   for build output that a task's commits leave out anyway (a `__pycache__` a test run wrote, say), folders
   with no file in them that the ignore rules leave out, and what the project's settings name under "Files a
   command writes" (the command writes it again). It stays too for what git does not report (`worktree::held_nowhere`):
   a folder that can't be opened, and a git repository of its own, linked from the task's commits or not, that has
   commits neither its remotes, as last seen from here, nor the project's own checkout of it hold, or work not committed
   there, or that can't be looked into. The conversation names the folder and why, and that the project has only a link
   where that is so. Tasks merged earlier are looked at the same way after a
   start and once a day (`workroom.tidy`). The diff of a task whose worktree is gone is read in the project folder; a
   message to it makes worktree and branch again from the base branch. A discarded task's worktree is removed and its
   branch kept, since its work is nowhere else. Where somebody deleted that branch, a message to the task begins it anew from
   the base branch too; the person and the agent are told so, for each project, and the change is counted from there
   (`engine/branch_gone.rs`).
   A Discard lets nothing go before what lies in the task's copies is saved (`engine/discard_keeps.rs`): on the
   branch, or, while two versions of a file are not combined, as one commit beside it on a branch `kept/...`, which
   the conversation, the record and the reopening name. Where that fails the Discard is refused, and names the folder,
   why, and what the next press does; for a task that works in several projects, each copy that can't be saved. What a
   Finish leaves the worktree for, a folder that can't be opened or a repository with work of its own, counts as such
   work, as git only warns of the one and commits a link to the other, but not one the ignore rules or a task's
   commits leave out. The history of a submodule is in the project and not in the task's folder, so it is moved into that
   before the copy is set aside (below); where the disk can't do that, a submodule with work of its own is refused each
   time, until that is pushed or its folder is taken out. The next press looks and tries to save again. Where the same
   is still in the way, the copy is set aside whole, as one that git can't read is (below), the task is discarded, and
   the conversation and the record say where the folder is and why. What was told is kept in memory only, and a press counts as a first one again after another reason or
   another copy, a turn, a restart, or a save that went through; so does one that came before the refusal was given (a
   double click). Reasons are compared word for word, but for the names of git's own temporary files and the numbers
   of processes. A full disk or a used-up quota is refused each time, since room can be made. A Discard of Workroom's
   own (an attempt that was not chosen, a room that could not be made) is no press: it sets no such copy aside. The
   settings of a repository inside a task's folder are not Workroom's, and nothing they name is started: git is kept
   out of it wherever Workroom compares or commits the files around it, so a changed file in it is no change of the
   task's (another commit is), and one whose settings name programs is not looked through, but counts as holding work.
   A task's folder that git can't read any more (its `.git` is gone or points nowhere, or the project's folder was moved)
   may hold files that are nowhere else, so it is set aside and never deleted (`Engine::set_copy_aside`, `engine/tidy.rs`):
   moved whole to `unreadable-copies/` in the data folder, which only its owner can read. The conversation says where it is,
   and so does the record (`work.problem`, "set aside"). Where Workroom is stopped after the move and before it was said, the
   first look at finished tasks after the start says it: it goes through `unreadable-copies/` for folders that no
   conversation names (`tell_untold_aside`). So it is at a Discard: at once where the copy itself is broken, and while the
   project can't be read only at the person's second press, as the copy may be well again later, and a task whose project
   is gone could never be discarded otherwise. So it is, too, when a task is taken up again or its keep is undone, which
   make the copy again, and at the look at finished tasks. These three leave the folder as it is while the project itself can't be read, for it is
   well again once the project is back. So it is at a start, with a folder that lies where the task's is to go and that no task
   has written down (a start that was cut after it made the folder, `engine/cut_start.rs`), where files in it are in no commit, or its last commit is on no branch;
   else it is taken away. A folder with nothing in it is deleted. A removal of Workroom's own renames the
   folder before it deletes a file (`.tN.removing-...`), and only what has such a name is cleared as its leftover. Where the
   move fails, also because the folder is on another disk, nothing is deleted and the reason is said. Nothing clears
   `unreadable-copies/`, and the look at disk room does not count it: a copy with its build output can take gigabytes.
   Git commands no longer work in a folder set aside, and what its `.git` file held is beside it in `.git-was`
   (`worktree::cut_off`): the task may have a new folder with the same entry in the project by then, and a commit typed in
   the old one would land on its branch. One still linked, set aside by an earlier version or right before a stop, is cut
   off at the first look after a start; folders set aside before this change keep their submodules' links. A submodule's
   history is swapped with its `.git` file in one step before the move, so git works there as in any repository. Where the
   disk can't do that, as with the project on another, the submodule is cut off like the folder. In a copy git can't read
   such a one may have work of its own: its history is then kept in the project's git folder, in `workroom-submodules/`
   under the name of the folder set aside, which the conversation names and nothing clears.
   Before a turn that may write begins, Workroom asks whether git can read the task's folder and its copies of other
   projects (`engine/copy_unread.rs`, asked in `begin_turn_steps`, `engine/turn/begin.rs`, which every run of an agent
   passes). After a first no it asks once more a moment later. If git still can't, no turn starts, and the conversation
   says once for each reason what can't be read, where it is and what helps, with git's words, at most 500 characters,
   under Details. The start of a workflow's step is asked about whatever that step lets its agent do. A message to an
   agent that only reads starts a turn as ever, until the conversation has said that the folder can't be read. Any other
   message waits in the task's line of messages, over a restart
   too, and each look asks again before it lets one go. A turn that a restart cut is kept, with no try counted, and goes
   on first; a workflow's item needs the person meanwhile, with that sentence as the reason, and so does one whose step
   could not start its agent. Start, Update, a check by hand and Finish are refused with the same sentence. A copy that
   was made once and is gone is never made anew from the project's newest files (`worktree_and_session`): the task would
   go on without its earlier work. A folder is missed only where one should
   be: a finished or discarded task has none on purpose. Where git itself can't be started, that is what is said.
   Where the project is well and only the task's folder is not, the sentence names the button beside it, "Go on in a new
   copy" (`engine/new_copy.rs`; the request is `{"new_copy": true}` to the task's `prompt`, and no agent's tool sends it).
   Each copy of the task that can't be read or is gone, and no other, is set aside whole in `unreadable-copies/` and made
   again on its branch from the last saved work. The conversation says where the folder from before is: what was not saved
   is only in there, and the first turn in the new copy is told so. The task is not closed on the way. A step whose first
   actions were refused for the folder runs again, a first turn that never began starts, and a cut turn and messages go
   with the next look of the clock, a few seconds later. With none of these nothing starts. Two versions that lay half
   combined in the old folder are not in the new copy: no agent is asked to combine them any more, and the conversation
   says to press Update again. It is refused, with nothing
   moved, while a turn, a check, an action of the workflow or a Finish of the task is at work, where a branch is gone or
   is checked out in another folder, and where the project is paused or can't be read. Where git can't make a copy after
   the old folder was moved, or Workroom is stopped in between, the next press goes on from there. A step refused in
   another list than the one it begins with waits for the person to run it again.
   A Discard that a pull request holds back in any case (`pull_may_go`) says that first. Discard sets the
   broken folder aside too, and nothing that waits starts after it until the person writes: that message takes the task up
   again in a new folder with its last saved work, and what waited goes too.
   For a project whose remote takes work by pull request, Review & finish also offers Push branch and Open draft PR
   (`engine/publish.rs`): `git push REMOTE COMMIT:refs/heads/BRANCH`, and for the second `gh pr create --draft` after
   it. The commit is one for the whole work, in the person's name (`worktree::one_commit`), with each agent named by its
   program in an `Assisted-by:` line, and a later one goes on top of it: the commits of the task's turns stay here, since they hold what a turn wrote and a later one took out, a secret
   too. The base's own commits that are not online yet go along, and the page names them. Both commands run on this
   machine outside the sandbox, in the project folder, as the person would type them there, with their own git and gh
   sign-in and their own git hooks (a pre-push check is theirs and is not gone around; the worktree is never the
   folder they run in, so no hook is read from the agent's files). Only the person's press starts them: the page shows
   the exact lines first, and the server runs them only when the lines sent back are the ones it would run now. No
   workflow action or agent tool starts them, and an agent cannot reach the page. Each run is written to the record
   (`task.push`, `task.draft_pr`) with the commands, how they ended and the end of what they printed. Nothing asks a
   question (a sign-in that needs one fails), and a run is ended after 10 minutes.
   Finished work goes into a project one task at a time (`engine/finish_line.rs`, table `finish_line`). With nothing
   ahead a Finish goes in at once. Else the task takes a place, kept in the database, and goes in by itself: the line
   is looked along when something about it changes, at the end of every turn and with the clock's look. It goes in only
   as the commit the person read. A changed commit, a check that fails or is not known to have passed, or a versions
   choice sends it back with the reason (`finish.line.left`), and the next one passes it; one whose check runs is passed
   meanwhile. Where the check waits for Finish (`check_when` is `finish`), work that no check has looked at as it is now
   does not go in: taking its place starts the check, or has it combined first where it clashes with what is there by
   then, so that it is checked once. A check that fails while the task stands in line sends it back, also when Finish is
   pressed again meanwhile. One that failed after the person was asked refuses their Finish: the request names the last
   check that the question knew of (`checked`). What cannot be read just then is not known, and waits. One that clashes goes to its agent, as with the person's own Update, and is passed too
   (`engine/finish_combine.rs`, state `combines`). What comes of it is new work nobody has read: it is shown to the
   person, who finishes it, and it keeps its place for that. Where the person said so for the project
   (`projects.after_combine`), it goes in by itself once its check has passed; never in a project with a command after
   Finish, which runs outside the sandbox and so only on work somebody read. That is asked again right before it goes in,
   and holds for what combining and the repair of its own check made, nothing else: another turn's work in it, or a
   question of its agent's, and it is shown (`may_go_unseen`). Where the step the item is in names an outcome
   `combined`, combined work is neither shown nor goes in: the item goes where that leads (`engine/actions/combined.rs`),
   whatever the project says, and nothing of it goes in before the person finishes it again. Where that
   cannot be read just then, it is not known, which is not "no": the work stays out, and the next look asks again. Its agent is asked twice at most. A message, a Stop or Discard takes it out; a paused project's line stands still, and so does
   one with an edit of the person's own in the way. This line is not the one of turns that wait for room
   (`engine/turn_line.rs`). Only the page's requests and `workroom task finish` put work in it or move it (`POST
   /api/tasks/N/finish-line/first|out|take-back|go-on|run-again`), and only the page's request sets what becomes of combined work (`POST
   /api/projects/N/after-combine`): no agent tool and no workflow action does, which a test in
   `engine/finish_line_tests.rs` holds. A Finish of a task that changed no file closes it at once and takes no place.
   Closing (`engine/done.rs`) is another act: the person, the coordinator for an unchanged task it started, or a
   workflow's last step may do it, it is refused for a task that holds work, and it has no call that brings work in,
   which tests there hold too. While something stands in the way, a look only asks whether it still does.
   After a restart, and after any error of a finish, the commit in the project is the proof of what went in: it is
   looked for among the commits made since the place kept just before, so nothing goes in twice and what follows a
   finish happens once. While the project's folder cannot be read, a task waiting to learn whether its commit is in is
   not let go until Workroom has looked again. What follows and cannot be written to the database is tried again until
   it is done; the command after Finish starts only then, and nobody else goes in before. The entry `task.merge` holds
   nothing up: while the record cannot take it, it waits beside it, where it is looked for too before another is
   written. A finish refuses a
   project with a staged change, so none ever goes into a task's commit. A file of the person's that an ignore rule
   leaves out stops the line like an edit of theirs, in a plain folder too. What a cut finish left staged is kept with
   the project (table `finish_half`), whatever becomes of its task. It is taken back when it is exactly what that
   finish staged (`worktree::half_done`); when that cannot be told from an edit of the person's, nothing is touched,
   and the line stands still and asks, on whichever task is next. Where the person then says to take it back, each such
   file is kept as a copy beside itself, or beside the file that its folder becomes again, and what git does not track
   there is moved to such a place (`worktree::take_back_beside`). A merge that met a clash is taken back at
   once (`worktree::take_back`), and where git cannot do that, or would delete a file that is in no commit, it is said. In a plain folder, whose history is
   Workroom's own, the next Finish, the next start and the next save find what is left of it (`finish_half_found`), and of
   an undo that was cut (`worktree::take_back_undo`); while the folder's disk is away nothing is put back into its empty
   place. In a repository it is left to the person, as it cannot be told for sure from a merge they began. `crates/workroom/tests/flow_finish_line.py` walks it.
   A project with a copy on github.com may have its finished work go in through a pull request instead
   (`engine/finish_pull.rs`, `projects.finish_by`, `POST /api/projects/N/finish-by`): off until the person turns it on,
   and refused while the project's branch here has work that is not online, or no sign-in here may open pull requests
   there. GitHub is asked with the sign-in of `gh`, or, where GitHub refuses that one, with the one git sends the
   project's work with (`engine/pull_key.rs`, `projects.finish_key`): looked at when the setting is turned on, by two
   requests that GitHub can only refuse, asked of git for each command (`git credential fill`), given to that one `gh`
   command and kept nowhere. A Finish then names the repository the person
   was shown (`online` in `POST /api/tasks/N/merge`), and is refused where the work goes elsewhere by now; the line keeps
   it too (`finish_line.goes`), and a task whose work would go another way when its turn comes leaves. In its turn in
   the line, what they read is sent as one commit in their name on the newest version online (`worktree::for_online`),
   with their own sign-in and their git hooks, on a branch of its own, and a pull request is opened. Where that push
   fails, what git and the hooks printed (keys taken out, 1,500 characters at most) is in the task's conversation, under
   Details, and in the task's status (`finish_line.printed`), which `workroom task` prints: it may hold the very name a
   hook found, so the pull request, the record, the bell and what Workroom tells an agent by itself do not get it. More work
   for it follows what is on that branch, never by force, and what others added there has to be in the task first (Update
   brings it). Then the task leaves the line and has a row in `pull_requests`, so nobody waits behind it. A task that
   changed several projects (`engine/finish_parts.rs`) goes in nowhere while one of them sends its work online: its page
   says so, and what to choose. What the pull request says (`engine/pull_text.rs`) goes with the press too (`says`: a title
   and a text, or `draft`, the name of the words its caller was shown) and is kept in the line (`finish_line.says`): what
   stood there is what is sent, and a press without words sends the task's title and a fixed sentence, never a draft that
   nobody was shown. Words that nobody wrote say that a person read the change, or that a program sent it, by who sends
   the request (`engine/maker.rs`, `Sender`); of a press without words they say neither.
   The task's agent only drafts, with its tool `pull_request_text` (table `pull_texts`); names in a
   draft are marked as code, as GitHub would tell them, or start a program, with the person's rights; a draft where
   that fails is refused. The person's own words are not replaced by a draft. Refused are what looks like a key,
   characters that change how a text reads, and words in the title that keep GitHub's checks from running. A pull
   request that is open keeps its words. Workroom merges nothing online itself. Where the person chose so beside that
   setting, a Finish has GitHub merge the pull request once the repository's rules are met (`engine/pull_rules.rs`,
   `projects.finish_merge`, `rules` in the same request; off by default, and refused where the repository does not
   allow auto-merge). The person is told who merges before they send, and what they were told holds to the end:
   `online` in the request, and the line's `goes`, name it too (`OWNER/NAME:rules`). Work that changes a file or
   folder which the project keeps for a
   person (`projects.finish_hold`, `engine/pull_files.rs`) is never merged by GitHub itself: for it a Finish names the
   repository alone, as where somebody merges, and what cannot be read counts as such a file.
   The agent of a task in such a project is told the list at its start, up to a length, and again when it changed
   (`person_merges_note`, `engine/setup.rs`): it is told what follows and is not kept from changing them. A side question
   is told nothing. A task whose Finish is offered says on its page, and in `workroom task show` and `wait`, that a person
   merges it and for which file. Sent, it keeps those files in its row (`pull_requests.person_merges`), so no list asks git
   for them and a later change of the setting changes nothing of what is said. While the checks on the pull request run it
   waits as any other. Once they have passed, or none has shown for a minute, only the merge is missing: the task counts
   as waiting for the person (the row's `way` is `person`), also where a program or a coordinator drives it, and they
   are told once, with the address. Where the sign-in may not see the checks, that is so once GitHub itself says that
   nothing is in the way; until then the task says that Workroom can't see them. The repository may still ask for a
   review first, and the words say so. Nothing here merges it. Where somebody had GitHub merge such work by itself there,
   the task says that GitHub merges it. Where somebody merges all of a project's work it asks nobody here.
   GitHub is told with `gh pr merge --auto` for
   exactly the commit that was sent (`--match-head-commit`), never `--admin`, so no rule of the repository is passed; one
   with no rules merges at once, which the setting says before it is saved. What others added there and nobody read here
   is not merged by itself: looked for each minute, it has GitHub told not to merge. Between two looks it can go in, as
   GitHub merges whatever is in the branch then; the command after Finish does not run by itself in that case. Writing to the task's agent takes it back (auto-merge off, out of GitHub's own line, read
   back until GitHub says so); after that, and after somebody turned it off online, only the person's press
   (`finish-line/online-rules`) or their next Finish turns it on again. One that GitHub itself took out of its merge
   queue, whose checks run on several changes together, joins it once more by itself (`again`): the same commit, by the
   same rules, and only while its own checks have not failed and the project still has GitHub merge such work. That holds
   where checks failed there, and where they did not end in the time the queue allows. A second
   time, what failed there goes back as a check that failed on the pull request does, below, unless it joins once more by the rule said there. Taken
   out for another reason, or by a person or another program, it waits for the person. Out of the line and still open at
   one look, nothing is concluded before the next, as GitHub takes it out a moment before it merges it. A pull request that a rule wants up to date first
   GitHub brings up to date, one at a time. Workroom asks GitHub how those it sent stand (`engine/pull_follow.rs`: each minute for an hour, then each
   five) and says it once when one needs the person: a failed check, asked changes, newer work in its way, closed.
   A check that failed there on exactly the commit that was sent goes first where a check that fails at Finish goes, by the same
   rule (`failure_goes_back` in `engine/actions/project_check.rs`): to the workflow's step for `failed`, or to the task's agent,
   within the same rounds and by the same setting. That waits until all that was started there for the commit has ended,
   two hours after it was sent at most. The agent is given the failed jobs' own lines, as of a check in the project's CI
   (`ci_look`, `engine/check_ci/look.rs`), and no name, title, comment or review from there; GitHub is told not to merge
   by itself meanwhile. It is done once for each commit; for GitHub's merge queue, below, once for each time the work was
   sent there, as the same commit may join it again and is tested with a newer version then.
   In a project that has its CI run what failed once more (`check_ci_again` is `once`, with the check in its CI, as said
   there), a check that failed on the pull request has its second time first, by the same rule and the same code: where no line of the failed jobs
   names a file that the work changes, every failed check is a job of GitHub's own and each run is at its first time, GitHub
   is asked once to run what failed again, with the sign-in the project's pull requests are asked about with. Until that has
   ended, two hours after the ask at most, the task waits online and says so, its agent is sent nothing, and GitHub's own
   merging stays as it was told. After two hours the person has it, and how it ends later is still read. Passed then, it goes on as if it had passed at once, and the conversation says once that
   it was the second time. Failed again, or where GitHub refuses the ask (the conversation says why), it goes the way
   above. GitHub counts the times, so neither a restart of Workroom nor somebody's press there leads to a third. While
   the project is paused nothing is asked for. A check in GitHub's merge queue is not run again there, as a run of the queue
   that is over brings no work back in. In such a project, work that the queue threw out a second time joins it once more
   instead, by the same conditions as the first time, where no line of the failed jobs names a file that the work changes, or
   the queue's time was up before a job had failed. That is asked also where others' work was in the run. It is kept in
   the row before GitHub is told, so a restart neither joins twice nor sends it to the agent too. The conversation says it
   once, with the failed jobs' names, and with the end and the beginning of their lines under Details, for the person only:
   no agent is given them, nor shown them by the tools that read a conversation. A third time it goes the way it goes
   without this, and never joins a fourth time by itself; the person's press to have GitHub merge it begins the count anew. The names are a guess: a
   failure of the work's own that names none of its files costs one more run there, and GitHub's checks still decide.
   The person has it, with the reason, where another service said
   so, the lines cannot be read, or the project is paused (until it goes on). Where no job of GitHub's own failed, no other
   service's check failed, and one was cancelled (by a time limit there, a newer run or a person), the task names it and how
   long it had run. On the pull request
   itself that is asked about again with each look (`cancelled`), so once somebody has it run again, how it ends then counts;
   in GitHub's merge queue it is not. The person has it with no reason of its own where somebody added commits. A check that failed in GitHub's merge queue goes the same way once the work was thrown out of it a second
   time (a third, where it joined once more), but only where the run tested this work on nothing but the project's own newest version. GitHub is asked once then
   for its `merge_group` runs: the last one of this pull request begun since it joined again, whose branch is named
   `gh-readonly-queue/BASE/pr-NUMBER-SHA`, with a SHA that the project's branch online has. With others' work in the run,
   or a name that does not read so (GitHub's documentation promises only its beginning), it is the person's, and the
   reason says so. What is known of it is kept in the column `pull_requests.failed` (`engine/pull_failed.rs`), as JSON: the
   commit it is of, whether it failed in the merge queue (`line`), the names of the failed checks for the person, the lines, where in the conversation it was said, what GitHub was asked to run once more (`again`) and when (`asked`), whether that
   `passed`, that it joins the queue once more (`joins`) after which `run`, and whether the agent was given it, or why not. An older Workroom does not know the column and leaves it alone: there a check
   that fails online waits for the person, as it did before. When
   somebody merged it, the project here moves forward to the version online. The task is finished only when what was
   merged has all of what was sent (`worktree::last_merged`): merged a moment before more came, or after its branch was set
   back, the rest stays with the task and the person is told. One merged into another branch does not count until its work
   is in the project's; it can be let go or finished again. After the setting is turned off, what is open is followed to
   its end, and more of it goes there too. What follows a finish then happens as ever:
   the task is finished, its worktree goes, and the command after Finish runs, unless others added work nobody read
   here, in a commit or inside a merge. What the task did since it was sent stays with it as a new change. What is written online is shown as text and
   sent to no agent, but for a failed job's own lines, as said above; a coordinator hears that a pull request needs the
   person, without names or reasons from there. Names of checks and of who closed or merged it stand in the task's
   conversation, which other agents of the project can read. Only the page's requests and `workroom task finish` send work, take it back
   (`finish-line/online-back`) or set this: no agent tool and no workflow action does, which a test in
   `engine/finish_line_tests.rs` holds. `crates/workroom/tests/flow_finish_online.py` walks it, and
   `flow_finish_online_failed.py` a check that fails there.
   A project may have a command for after Finish (`engine/after_finish.rs`), which only the person sets, in the
   project's settings (`project.after_finish`): once a Finish has merged, Workroom runs it in the project folder, on
   this machine, outside the sandbox, as the person, with Workroom's own environment and the task, branch, base, merge
   commit and project in `WORKROOM_*` variables. Finish's confirm names it first; no workflow action or agent tool
   starts it or sets it. It runs the merged work as it is (a Makefile the task changed runs as changed), which the
   person read before pressing Finish. It runs outside Workroom's own processes (a `systemd-run --user` unit where the
   user manager is there, else a process group of its own), writes what it prints and how it ended into a folder of
   Workroom's data, and the Workroom running when it ends says it in the task's conversation and the record
   (`task.after_finish_start`, `task.after_finish`), also when the command restarted Workroom itself. It is ended
   after an hour of its own and twice the longest wait a restart can have under the settings (its own, and that of
   another one's command in front of it): three hours by default (`limit` in `after_finish.rs`). A test in `crates/workroom/tests/flow_after_finish.py` holds that it outlives a stop of Workroom.
   One that did not end well offers Run it again (`POST /api/tasks/N/after-finish`, the person's button only): the
   project's command as it is set now runs on the merge commit of the task's last Finish, read from the record's
   `task.merge`, and is refused while a run of the task has not ended.
   The next finished task waits for that command (`engine/finish_command.rs`, table `finish_command`), so it never sends
   out another task's work: it goes in when the command has ended well, also when Workroom was stopped meanwhile. When
   it did not end well, or that is not known, the line stands still and offers Run it again and Go on anyway; the person
   can go on without waiting while it runs, too, or switch the waiting off for the project
   (`projects.after_finish_waits`; off for a command that was set before there was this choice). A second command
   (`projects.after_group`) runs once for all that were finished together: when nobody waits in the line any more, or
   when the first of them has waited as long as the person set (`after_group_wait`, 20 minutes). It gets `WORKROOM_TASKS` (numbers with blanks between) and `WORKROOM_TITLES` (one a
   line) in place of the task and its branch, holds the line in the same way, and each of its tasks says how it ended.
   It is for those whose own command did not fail: one whose own still runs is waited for no longer than that time,
   counted from when the first was ready, and is in the next run; one whose own failed is, once that was run again. The
   person can switch off that the line waits for it (`projects.after_group_waits`), for a command that takes the commit
   in `WORKROOM_MERGE_COMMIT` and not the files in the folder. Then others go in meanwhile. There is still one run at a
   time, and one that did not end well stops nobody: the next run is for its tasks too.
   The same daily look forgets the raw lines to and from agents' programs (`frames`) older than 30 days; the
   events a task's conversation is read from stay. A line from an agent's program is kept whole but for its long
   texts (the file as it was before an edit, a file that was read, all that a command printed): a text of more than 8 KB
   is kept by its first and last 2 KB, with how much is left out said between them, and the line stays the JSON it was
   (`engine/kept_lines.rs`). What Workroom sent is kept whole. The conversation an ACP agent sends again while it is loaded is
   not stored a second time (`engine/repeats.rs`): the request, its answer and every line that is no piece of that
   conversation are. Earlier versions stored it; those lines are cleared once, in small batches, and the space goes
   back to the disk with `VACUUM` (`engine/space.rs`). Neither begins before the page has been open for a minute.
   `VACUUM` waits until no turn, check or backup runs and nothing was said for a minute, does not begin while another
   program reads the database or without room for two copies of what it holds, and stops for a write of this program
   (`store::giving_way`); then it is tried again. No backup starts meanwhile. Both are in the record
   (`workroom.clear_repeats`, `workroom.give_space_back`).

Each step goes into the record. [record.md](record.md) lists every action an entry can name, with what the page says
for it.

A quick chat is a task with no project of the person's. Workroom keeps one repository of its own for them, `chats` in
its data folder, made on the first chat with one empty commit, and not listed among the projects. Each chat is a task
of it: steps 2 to 6 are the same, so the agent has the same sandbox, network and rules, on a work copy that starts
empty. It can be held with a named agent of its organization, as a task is done by one. Step 7 is not there: a chat is never checked, updated or merged. A chat that turns into work is carried
into a new task on one of the person's projects, whose prompt holds what was said in the chat; the files stay with
the chat.

A team chat is one conversation between the person and two to six named agents ([team-chats.md](team-chats.md)).
Each of its agents speaks in a quick chat of its own, so each runs with the same sandbox, network and rules as any
chat; the team chat only decides whose turn it is (the agents a message @mentions, in order) and tells each agent
what was said since it last spoke. It gives no agent anything a quick chat does not have.

A side question ([agents.md](agents.md#side-questions), `engine/aside.rs`) is asked beside a task and never reaches it. It
is a row of `tasks` of its own kind: `side_of` names its task. So its turns run as every turn does, in a sandbox of the
same make, behind the same proxy, by the same rules, and it is allowed less, never more:

- **Its work copy is read-only**, by the same three things that hold a step with `access: read` (below), at the task's last
  commit. Nothing is brought back and nothing is committed.
- **It has no tools of others.** Neither the person's tool servers nor Workroom's own tools are given to it, and it is shown
  only the shared folders its task is shown. A request that would go to the person is refused (`gate.rs`).
- **The task's conversation is only read.** For Claude Code, Workroom copies its file, up to the last whole line, from
  the task's settings folder into the side question's own, following no link in either (`copy_conversation`), and the
  program goes on there under a new name (`--resume ID --fork-session`). The copy keeps the system prompt it was made
  with, so what the side agent must know (that it only reads, which folder it has) is said with the question; what
  holds it is the sandbox and the gate, not those words. Its first request then begins as the task's last one did, which
  makes most of it cheap to read again. `tests/checks/test_side_copy.py` holds that with the real program, where it is
  installed. Another program gets the newest part of what was said as text.
- **It is no task a person sees.** Every list, search and count of tasks, the page's, the terminal's and the agents', reads
  the view `seen_tasks` (`db.rs`), which is the one place that says so. A unit test goes through the source and
  refuses a new reading of the table `tasks` itself. A request for a side question as a task (`/api/tasks/N/...`) is
  answered 404, and so is one that gives its number in the body or the query as a task's. What it uses is metered on its
  task, once. The record has its steps, and `side.ask` and `side.discard` on the task.
- **It is given up rather than kept waiting.** With no room, before a restart or with its model server off it is refused, and
  a restart that cuts it does not begin it again. So the list of what a restart that waits would cut, which says that all of
  it goes on, leaves it out (`engine/restart.rs`).
- **It goes with its task.** A discard, its own or the task's, stops it and removes its sandbox and its copy of the
  conversation (`engine/aside_gone.rs`).

The page reads `GET /api/tasks/N/sides` (the list, what a first question costs in words, and why none can be asked) and
`GET /api/tasks/N/sides/M`, and posts to `.../sides`, `.../sides/M/ask`, `/stop` and `/discard`. The task's conversation
has no event of any of it: open pages are told with one that is not kept.

`crates/workroom/tests/flow_aside.py` tries each of these with an agent that writes, asks for tools and names its servers.

A task begun from an earlier message of another ([agents.md](agents.md#starting-a-new-task-from-an-earlier-message),
`engine/begun_from.rs`) is an ordinary task with a row in `begun_from`: that task and message, the turn the message went
into, and the commit the turn began on (`turns.head_start`). Only the person's own request can make one (`from` in `POST
/api/tasks`), in the same project and organization.

- **Its work copy starts at that commit**, and its change is counted from where the first task's was
  (`worktree::counted_from`), so what that one had made by then is part of it. Finish brings a task's work in as one new
  commit, in which git finds nothing of the commits two such tasks share. So once one is in, the others are counted from
  where they parted (`Engine::beginning_went_in`), and an Update merges the base as one that let go of that commit.
  `common_work` keeps where it was counted from before and which commit brought the work in: once that one is not in the
  base any more, the change is counted as before (`Engine::counted`), and an undone keep gives each its beginning back as a
  commit of its own. A push stands on the project's commit (`Engine::counted_in_project`), never on that of a turn.
- **Where a turn begins in the conversation is noted** as it begins (`cut_points`: account, named agent, conversation and
  the length of its file), for programs that can go on in a copy. The copy is cut there (`engine/conversation_file.rs`,
  which a side question's copy goes through too), or, where a program that was kept ready still wrote the end of the turn
  before, at the next line that says a message came in. It is made only for the same account, held as the same named
  agent: it has all that agent saw. Everyone else gets text (`engine/from_message.rs`), and so does the first agent of a
  later conversation in the task.
- **The copy keeps the words its agent was first told**, so what holds now is said with the first message: another task,
  another folder, nothing after that point, and no permission given there. What holds it are the new task's own sandbox
  and gate.

`GET /api/tasks/N/from/M` is what the form opens with. `tests/checks/test_side_copy.py` holds the cut with the real Claude
Code, where it is installed; `flow_start_from.py` and `flow_start_from_text.py` try the rest.

A task that changes other projects too ([together.md](together.md)) has a part in each: a row of `tasks` in that project, with
`part_of`, the task it belongs to (`engine/task_parts.rs`). So its work there has its own work copy, branch, commits and
check, by that project's settings, through the same code as any task's. A part has no agent, conversation or turns of its
own, is left out by the same view, and is answered 404 by its number. Only a person gives a task one, when they make
it, in a project that they let this one's tasks change, that takes new work and that offers the task's agent. Such a
task is not pushed, and its keep in a plain folder is not undone: both would take its own project alone. Two triggers on
`finish_line` refuse its Finish to an earlier Workroom, which knows no parts. Discarding the task discards them.

In a turn each of those projects has a work copy beside the task's, at `../more/NAME` (`engine/turn/keep_parts.rs`), with
its own read-only view of git. The agent is told where each is, and each project's own instructions. After the turn each
is brought back, looked at for sign-in tokens and committed by itself, on the part's branch: one that can't be fails the
turn by its project's name, and the others are kept. So it is after a turn that a stop of Workroom cut. Each project
holds the task as its own does: the stricter answer to every request, only the places on the network that all of them
name, no turn while one is paused or may not be changed any more, and always a sandbox, also where the task's own project
asks for none. Each project's setup runs on its copy.

One commit stands for the work in all of them: the task's own newest commit names each part's in its message
(`Workroom-Part: ID COMMIT`, `engine/parts_heads.rs`), and where only another project's work moved on, a commit that
changes no file says so. So whatever holds for a commit, a check, a workflow's step or the diff a person looked at, holds
for the whole. The check is each changed project's own, one after the other, and passes when all of them do
(`engine/whole_check.rs`). Update brings each copy up to date with its project, and the agent combines what clashes in
whichever it is (`engine/parts_update.rs`).

There is one Finish (`engine/finish_parts.rs`). It holds the line of finished work of each of the projects, tries first
whether the work fits into every one, aside, and puts nothing in where it does not. Then it goes into one after the other,
as one commit in each that has the task's name, the task's own project last. Nothing takes work out of a project
again: where Workroom is stopped in between, or somebody commits to a project in those moments, a part of it is in, the
task says in which project, stays unfinished, and the next look or Finish puts in the rest. Each project's command after Finish runs there. A
message to the finished task gives it a copy of each project again, from what is there then.

## The parts

| Where | What it does |
|---|---|
| `crates/ledger` | The record: one JSON entry per line, each holding the hash of the one before |
| `crates/store` | A second copy of those hashes in SQLite, so that a shortened or rebuilt record shows |
| `crates/fence` | The sandbox, files in and out, and the environment an agent starts with. Its program is `workroom-fence` |
| `crates/proxy` | The one way out to the network: tunnels to listed places, for a local-model account the one model server, for an account with an API key the one place its key is for (over TLS the proxy speaks, with the key's header set), and a count of what passed and what was refused. One path, `/.workroom/`, goes to no place: the proxy answers it with Workroom's own function (messages between agents). Also the requests Workroom makes itself for an agent's web search and page reading (`web.rs`), which go through no session's proxy and are held to the public internet ([below](#web-search-and-web-pages)), and its calls of the services a person added |
| `crates/worktree` | The git a task needs: its own worktree and branch, commits, the diff, and the merge. Finish puts a task on the base branch as one commit (a squash merge, the person's name on it and each agent in a `Co-Authored-By` line, by its program's name, such as "Claude Code", and never by its account's id; "Agent" for a program of the settings' own or an account that is not known any more): the task's branch holds a commit for each of its agent's turns, and what one turn wrote and a later one removed would otherwise stay in the project's history and go with every push. The task's own commits are kept under `refs/workroom/finished/` (never a branch, so no push takes them), its change still reads from them, and a reopened task starts again at the base's tip. For a plain folder (`history.rs`), a repository in Workroom's data folder (`history/`) keeps its history, and every git call on that folder names it by `GIT_DIR` and `GIT_WORK_TREE`, never by anything in the folder: nothing is written there but the work a person keeps. Its config names no work tree, so a task's linked worktree never takes the person's folder for its own. The folder is saved as it is, with the person's name, before a task starts from it, before its work comes back (Finish), before an update and before a reopen (`engine/kept.rs`, `folder.save` in the record), so a merge never walks over an edit of theirs. A folder that holds no file now and did at its last save may be the empty place of a disk that is away: unless the system says that it is still the folder that held the files (its device and number, noted in the kept repository), nothing is saved from it, started from it or put into it until there is a file in it again (`is_in_place`). Each save, and each commit of a task's work, first looks at what the kept repository's exclude file leaves out (`left_out.rs`): a folder is left out only when what is in it shows that a tool made it (`made_by_a_tool`), never for its name, and also when the history holds a file in it (that file's changes are still saved, nothing else in the folder comes in), and what is left out is named on the project's page. That page only reads: it holds no lock a task's start waits for, stops after a few seconds, and says when it did. A file that an ignore rule leaves out is in no save and no commit, and git writes over one without a word: before anything is written into a project's own folder (Finish, keep, the undo of a keep, Update main), in a git project as well, and before newer work comes into a task's own copy (Update, a start pressed again, a task taken up again), `never_saved.rs` looks for such files where the work would write, and stops with nothing changed, naming them, also one with the same bytes: git would call it the merge's, and delete it when the merge is taken back or the keep undone. Only where a task's copy moves to a commit in one step is such a file in nobody's way. A file both changed stops the keep with nothing changed until the person chooses for each such file: theirs, the agent's, or both, the agent's then beside theirs as `NAME (agent's version).EXT` (`keeping.rs`). A keep can be undone (`unkeep`): a revert of its merge, so what the person changed after it stays, and refused with nothing changed where they changed since a file the keep brought; the task gets its branch and copy back |
| `crates/agent` | The agent program: which kinds there are and what each needs, how it is shown in the sandbox, what it may do without asking, and the wall around Claude Code's sign-in |
| `crates/basics` | Small helpers most of it uses: what a name may be, where the data folder and its files are, lists and long texts in a sentence, files written whole or not at all, random bytes |
| `crates/signin` | Signing in to the page: the password and how it is stored, the backup code for a forgotten one, the kept sign-ins, the limit on wrong guesses and the first-time setup code. It knows of no request: the page's server (`api/gate.rs`) reads the cookie, asks it, and passes its answers on. Where it differs from Latchwise's rules is said at its top |
| `crates/settings` | The settings: what the file and the environment say, every check of it, and writing it back. A budget and the web search service are here as the file says them; counting and searching are the program's |
| `crates/chat-agent` | Model only: Workroom's own small agent program around a bare model, with its tools and the task's tool servers. `workroom chat-agent` runs it in the sandbox ([below](#accounts-on-a-model-server)) |
| `crates/office` | Makes a Word document from Markdown and an Excel workbook from rows of cells, with the results of its formulas, and reads what either says. It is given the bytes, opens no file and uses no network ([files.md](files.md#making-a-word-document-or-an-excel-workbook)) |
| `crates/workroom` | The command line, and `workroom start`: tasks, sessions, workflows, merges, and the page with its HTTP API. Also the first run: `setup`, `doctor`, `consent` and `config`, and the page password, `password` |

The top of each source file says what it promises and what it does not.

Inside `crates/workroom` the modules depend on one another one way, so that a change in one does not break another that
it never names. At the bottom are crates of their own, which cannot name the program at all: `crates/basics` and, on it,
`crates/settings` and `crates/signin`. The program reads them as `crate::paths` or `crate::settings`, like modules of
its own (the sign-in's password as `crate::password`). The files
beside the settings file (`orgs.rs`, `workflows/`, `agent_files.rs`) stand on the settings; the engine on all of them;
the page's server (`api/`) on the engine. A command such as `workroom config` is a file of its own (`config_cli.rs`),
apart from the module whose data it shows.
`tests/checks/test_module_loops.py` refuses any loop.

Where a project's work is (its folder, its base branch, the history Workroom keeps for a plain folder) is known in one
file, `project_folder.rs`: everything else asks the project, and `tests/checks/test_project_folder.py` refuses a read
or a write of those columns anywhere else.

A folder is a row of its own (`folders`, `db/folders.rs`) with what belongs to the place: where it is on the disk, its
base branch, its check, setup and quick check, its ready-made build, its made files and the command after Finish. The
project keeps what belongs to the work: its name, instructions, coordinator, rules and who may do what. It names its one
main folder, which the database itself insists on; `project_folders` says which folders a project uses, and whether its
agents may change or only read each. Today that is the main one alone, and a folder is one project's. Reads go through
the view `project_rows`, a project with its main folder's columns, so an answer of the API is what it was, and
`project_folder::set` is the one writer. `finish_half`, which a half-done Finish leaves, stays with the project, and a
folder shared for reading (`shares`) is not a row of `folders` yet.

A task given to several agents ([agents.md](agents.md#one-task-for-several-agents)) is a row of `tries`,
and `attempts` names the tasks that are its attempts (`db/tries.rs`, `engine/tries.rs`). What an attempt may not do
before it is kept is asked in one place, `engine/attempts.rs`, as is which attempts have a row of their own in a list
(`UNDER_A_TRY`). `engine/attempts_row.rs` makes the one row that stands for the others in every list a person is shown; a
unit test names each file that reads `seen_tasks`, and refuses one that is new or lists tasks for a person without asking.
The page that shows the attempts beside each other has the address `#attempts/PROJECT/ID` and one request
(`engine/attempts_view.rs`), with long answers and changes cut there.
Another organization is told of an attempt what it is told of any task: that it is there, and no title, word or number of
it (`api/apart.rs`). The person's choice is one write that only one request can make; its entry in the record and the discards
follow from it, also after a restart. That only one attempt ever goes into the project is held twice: the engine refuses
the others in words, and a trigger on `finish_line` refuses them also to an earlier Workroom, which knows no attempts.
Where the person asked not to see who does what until then (`tries.hidden`), `engine/attempts_hidden.rs` alone says what is
left out of an attempt's row, of its page's answer and of what is told of it; that keeps the person from seeing it by the
way and is no secret, as the state's `attempts` and the attempt's own page go on having it.
The rows go with their tasks and their project, by triggers. Attempts are kept from each other by Workroom's tools, by
what they are told, and by the view their git reads, which has no other open attempt's branch. It is not a wall: all of a
project's commits lie in its one object folder, which every sandbox is shown, so an agent that lists all objects there
(`git cat-file --batch-all-objects`, `git fsck`) can find another attempt's commit, without a branch or a name.
And a project's own folder that the person shares with an agent (`engine/shares.rs`) is shown with its git as it is.
Agents that run with the sandbox off are not kept from each other's attempts: they can read whatever the person can.

A suggestion for an agent that the person [tries first](agents.md#try-it-first) is such a task with two attempts, and a
row of `trials` beside its row of `tries` (`engine/trials.rs`, `engine/trials_view.rs`). None of the two is ever kept: what
an open attempt may not do holds for both always, also after the trial. To an earlier Workroom, which knows no trials,
triggers on `finish_line` and `tries` refuse to finish or keep one. Only that: a Workroom from before there were attempts
shows the two as ordinary tasks, and there the person can write to them and push their branches ("Push branch", "Open draft
PR"), as a push waits for no write that the database could refuse. The person's decision on the
suggestion ends the trial, found from what is written, so also after a restart.

Every row that is a thing of its own (a project, a folder, a task, a conversation, a turn, a message between agents, a
request and its answer, a proposal, a shared folder, a team chat and its lines, a check, one task for several agents, a
suggestion for an agent, a change of its notes) has two ids. Its number (`id`) counts
from 1 on every computer: it is the key, and what addresses, commands and people use. Its `uid` (`uid.rs`) is a UUID of version
7 that no other Workroom ever gives, for the day when the rows of two computers meet. A trigger of the table gives it, so a row
has one whoever writes it, and it never changes, also when a copy of the database is put back. (One exception: a copy from
before folders had rows of their own has none to keep a folder's in, so the folder gets another. Nothing outside the
database names it.) The API's answers have it beside `id`; requests go on naming things by number. A `uid` is a name and
not a secret: it holds the time it was made, and nothing is let in by it. The Workroom itself has one too (table `workroom`), which no agent is told. A test names the tables
that have none, each with the reason, so a new table is not forgotten.

The engine is one of those modules, of many files that still lead back to one another. They are sorted into areas, from
the database and the record at the bottom to backups at the top, and an area may use the ones below it.
`tests/checks/test_engine_areas.py` holds the areas and the calls that go up still, a list that only gets shorter: it
refuses a new one, and a new file of the engine that has no area. A new file says its area itself, in the comment at its
top (`//! Area: Finish.`): one list of all files was where changes made side by side clashed most.

### The system calls a sandbox may make

A sandbox hides files, programs and the network. The kernel it still shares with your whole computer, and a fault in a
rarely used part of the kernel could let a program out. So every sandbox Workroom starts (an agent's, a check's, a
setup's, a workflow command's) has a list of the system calls it may make, which the kernel asks at each call (seccomp;
`fence/src/seccomp.rs`). The base is Docker's default list: `moby/profiles`, release `seccomp/v0.3.0` of 2 November 2026
(commit `4b8214f`). bubblewrap takes the finished filter (`--seccomp`) and puts it on as its last step before the
program. **No sandbox starts without it**: a computer that is neither x86-64 nor arm64, a bubblewrap that cannot take it
and a kernel that does not apply it each end the start with an error.

What is refused, in every sandbox:

| What | What a person may notice |
|---|---|
| `perf_event_open` | Profilers that read the kernel's counters (`perf`, `rr`) do not work |
| `io_uring` | Programs that use it for speed go on the normal way; a test of `io_uring` itself fails |
| Choosing memory by processor (`mbind`, `set_mempolicy`, `get_mempolicy`, `move_pages`) | `numactl` does not work; a library may print a warning and go on |
| The kernel's key store (`keyctl`, `add_key`, `request_key`) | `keyctl` does not work |
| New namespaces, mounts, `chroot` | A program cannot make a sandbox or a container, with the two exceptions [below](#claude-codes-sandbox-inside-workrooms) |
| Rare ones: `bpf`, `userfaultfd`, `kcmp`, `fanotify_init`, `pidfd_getfd`, `process_madvise`, loading kernel modules, sockets of kinds such as `AF_ALG` and `AF_VSOCK` | Hardly anything |
| SCTP sockets, and attaching a BPF program to a reuseport group | Nothing ordinary; both reach kernel parts nothing here uses (see below) |
| 32-bit programs, x32 on x86-64 included | See below |

A refused call answers "Operation not permitted" (`EPERM`), as in Docker, so a program can go on another way. `clone3`,
and a call newer than the list, answer "Function not implemented" (`ENOSYS`), as they do under Docker, and the C library
falls back.

**32-bit programs do not run.** Each kind of program calls the kernel by its own table of numbers, and a list for the
64-bit table says nothing about another. Docker lets 32-bit programs run by lists of their own; Workroom does not. Such a
program is ended at its first call: a shell says "Bad system call" and gives 159 (128 and signal 31), and Workroom says
in a check's result that the sandbox runs no 32-bit programs. Building one (`gcc -m32`) works; running it does not. Run
it outside the sandbox, or build it for 64 bits.

**Two kinds of socket are refused by their arguments**, stricter than Docker, because each reaches a part of the kernel
nothing an agent does needs and where a fault has lately let a program out of its sandbox. An SCTP socket is refused —
asked for by the protocol number `IPPROTO_SCTP`, or by `SOCK_SEQPACKET` on an internet family, which also makes one,
through either `socket` or `socketpair` (CVE-2026-64564); a `SOCK_SEQPACKET` socket of any other family, the Unix ones
ordinary programs use among them, is left alone, and the type's flags (`SOCK_CLOEXEC`, `SOCK_NONBLOCK`) do not hide the
kind. Attaching a classic-BPF or eBPF program to a reuseport group through `setsockopt` at `SOL_SOCKET`
(`SO_ATTACH_REUSEPORT_CBPF` or its eBPF twin; CVE-2026-52910, a use-after-free exploited in the wild) is refused; every
other socket option, `SO_REUSEPORT` among them, which servers use, and every other level, is allowed.

One thing is open here that Docker refuses: a program may switch off the randomising of its own memory addresses
(`personality`), which `gdb`, `setarch -R` and ThreadSanitizer do. Debuggers work on programs in the same sandbox, from
Linux 4.8 on, as in Docker.

What the list does not do: it goes by a call's number and its plain arguments, never by what a pointer leads to, and a
fault in a call that every program needs is still there to be used.
`crates/fence/tests/system_calls.rs` holds all of this with real sandboxes, each refusal beside the same try outside one.

### Claude Code's sandbox inside Workroom's

Workroom starts every agent program in a sandbox. Claude Code then puts each command it runs in a second, smaller one
inside that (its wall switches this on: `agent/src/wall.rs`). To make a sandbox a program needs namespaces, the kernel's
way to give a program its own view of files, processes and network.

Since version 0.8.0 bubblewrap has a switch, `--disable-userns`, that stops everything in a sandbox from making
namespaces. Workroom uses it wherever it is there, and the list of system calls refuses them with every bubblewrap, an
older one too. With either of them Claude Code's second sandbox could not start, and none of its commands would run.
**So Claude Code's sandbox, and no other agent's, is started without the switch and with the calls a sandbox is made
with open** (`claude_commands` in `fence/src/bwrap.rs`): `clone` and `unshare` for namespaces, `mount`, `umount2` and
`pivot_root`. The rest of the list holds there as everywhere, and in the second sandbox too. The fence refuses this unless the wall's settings are shown in the same sandbox, and still refuses
a project's check that may make sandboxes any way to the network. Such a check has the same calls open, and `chroot`,
`setns` and `sethostname`, which other sandboxes than Claude Code's use (a browser's own changes its root folder). Nothing else about the sandbox differs: a user namespace
of its own is required for it (`--unshare-user`) as for every other agent's.

What this gives up:

- **The Claude Code program itself** can make namespaces. In one it has the rights of an administrator over that
  namespace alone: it can arrange its own view of the files it was already shown, for itself and for what it starts there,
  and make empty networks that lead nowhere. It is shown no more of this machine and reaches no more of the network than
  before, and what is read-only stays so. The real loss is that more of the kernel's code can be reached, where a fault
  could be used to break out of the sandbox: the code for namespaces and mounts, and what an administrator of one may use.
- **Its file tools** (Read, Write, Edit) can do nothing new. They are part of the program, and the wall's rules and hook
  hold them as before.
- **The helpers Claude Code starts by itself**, such as `git` to learn the state of the work copy, a program that searches
  files, and the wall's own hook, run outside the sandbox that commands get. They can do what the program can: make
  namespaces, and reach the proxy's socket and ports. Claude Code decides which it starts, not the model; but a helper
  that is led by a file in the work copy to start another program gives that program the same. The settings of the git
  view Workroom shows name no program for `git` to start.

**A tool program in its sandbox** (an MCP server that is a program, `[mcp.ID]` in the settings) does not get the opening.
Claude Code starts it outside the sandbox that commands get, so Workroom writes the command that starts it as
`workroom tool-start -- PROGRAM` (`agent/src/mcp.rs`): that holds itself to the list with no opening and then becomes the
tool, so the tool and all it starts can make no namespace and mount nothing, like another agent's tools. A tool that
cannot be held so is not started. It is still not held by the wall: it can read what its sandbox shows, the sign-in too,
and reach the proxy.

What Claude Code's commands still cannot do, because the second sandbox holds them: reach any network, the proxy's socket
or its ports; write outside the task's copy and a temporary folder; make a namespace or a sandbox of their own (the
wall's setting `allowNestedUserNamespaces` is off). This rests on Claude Code's own sandbox, as the wall does. Where
someone replaced the wall's settings with their own (`agent.extra_ro` at `/etc/claude-code`), it rests on theirs, and the
sandbox's description in the task and the record promises none of it.

**On a bubblewrap older than 0.8.0** there is no such switch, and the list of system calls is the one lock instead of the
second.

For the Claude Code program itself there is no way to give up less that keeps the wall as it is. The switch is for a whole
sandbox: bubblewrap cannot allow namespaces to one program in it and not to another. A limit on their number would still
allow the first, and one is enough to reach the kernel code that matters. The helpers Claude Code starts by itself are
its own to start, so Workroom cannot put a starter in front of them.

`crates/fence/tests/claude_commands.rs` holds this with real sandboxes, one in the other: what a command can do and what
it cannot, and that another agent's sandbox still makes none. On a bubblewrap without the switch it says that it cannot
tell whether the switch is left out, and in CI it fails there. The stand-in for Claude Code runs its commands in such a sandbox too, so every flow and
page test that runs one needs it to start. `workroom doctor`, `workroom setup` and the page's setup start a sandbox in a
sandbox when Claude Code is on offer, and say so when it does not start: as a warning where another agent on offer can
work, and as a failure, which stops setup, where Claude Code is the only one ([first-run.md](first-run.md)). A trial
that takes too long is ended with all it started, so it never keeps Workroom from starting, and is a warning always.

### No sandbox, where the person chose that

`settings/sandbox_off.rs` gives the one answer to how something runs, from this computer's switch (`sandbox.off`), the
project's choice (`agent.sandbox`) and the strictest organization of the whole computer. The engine asks it before each
turn, check and command (`engine/how_runs.rs`), asks it again for each that runs so, and ends one that may no longer. A
sandbox that cannot be made still refuses the start: it is never a reason to do without.

- **What reverses an earlier rule.** `fence::none` used to want a written allowance with a date, at most 30 days ahead.
  It now wants the person's choice, handed in by whoever starts the session (`none::Chosen`), and looks for none itself:
  no variable and no file. A date that runs out in a file was replaced by a question asked before every start, which a
  change of the settings, or of an organization, answers differently at once.
- **What it gives up.** Everything a sandbox holds: the program runs as the person, reaches their files, their sign-ins
  and any place on the network, and the page, which answers any program of that person. The network list, the approvals
  and the record are no walls there, and "Before you start", the conversation and the record say so. Nor are Workroom's
  own settings and an organization's limit, which are files of that person: they decide what may start with no sandbox,
  and hold nothing that already runs so.
- **`attended`** lets only what a person started run so. A schedule, a webhook and another agent's message start work in
  the sandbox, as does anything whose start nobody is known to have made. A check or a command goes by whoever began the
  task's newest turn, in whichever of its sessions, so one that Workroom starts by itself after your turn runs as that
  turn did. One narrow case is let through: another
  agent's message that reaches a turn the person started, while it runs, is read in that turn.
- **Choosing it.** Both words are settings like any other (`settings/table.rs`) and either alone turns nothing off.
  Letting more run so asks "Before you start" again (`consent`, `no_sandbox_within`); keeping the sandbox, or going back
  to it, asks nobody. Where a project's word is not used, its settings say why (`how_runs::not_as_set`).
- **A computer that can make no sandbox** does not start Workroom, unless some work may run without one: then what is
  missing is a warning (`machine_checks::machine_as_set`), and what still needs a sandbox is refused when it starts.
- **An API key** is kept from an agent only by the sandbox (the proxy adds it outside), so such an account keeps it.
- **A task's checks and commands** (the project's setup and check, `run_check`, a workflow's command) run as its agent does,
  by the same answer (`engine/how_runs.rs`), since they run what it wrote. A project's ready-made build belongs to no task
  and is always made in the sandbox; a run with none takes nothing from it that is tied to the place it was built at.
- **Workroom's tools** are two scripts that name the session's own socket, since there is no bridge. A list of tools
  says of those in its `_meta` that Workroom asks the person where the call arrives, so the program does not ask too.
- **Claude Code's own command sandbox is off too**: left on, it would look like a wall around a program that has none.
  Its file tools are still refused the sign-in file, which keeps it from a slip and from nothing else. It finds the
  person's sign-in by `CLAUDE_SECURESTORAGE_CONFIG_DIR`, so that a renewal does not sign out their other sessions, while
  its settings and conversations stay in the session's folder. That variable is not in Claude Code's documentation (seen
  with 2.1.357); without it the program says that it is not signed in, and nothing else is lost.
- **Ending it.** A sandbox ends every process with its program. Here a stop holds the program's tree still and ends all of
  it (`fence::pause::end_tree`), and what is left when the program has ended is found by the session's id in its
  environment (`WORKROOM_SESSION`), where systemd is not there to end its scope. Only a process that was started
  with an environment of its own making, and left the tree, goes on. No program is kept ready for the next turn.

### The HTTP API's answers

The page's HTTP API (`crates/workroom/src/api/`, which hands each request to the engine) answers JSON. A request
that is carried out answers 200; a change answers `ok: true` beside what it changed (the settings requests, with the
whole settings view). A refusal answers `{"error": WORDS}`, words for a person, sometimes with `api` beside them for
a program, and its status says what was wrong (`engine::not_found`, `bad_input`, `conflict`):

| Status | When |
|---|---|
| 400 | The request is wrong as sent: a body that cannot be read, an id in the path that is not a number, a value that is refused, or a thing the body names that is not there (`there is no project 9`) |
| 403 | It is not taken from where it came: another site (a change, or any request of the API that the browser says another site's page sent), or a setting the page does not change |
| 404 | The path is no request of the API, or the thing the path names is not there: `there is no task 5`, `there is no organization "news"` (a text id in quotes). A read that names its thing in the query, as `GET /api/orgs/ORG/prompts?path=P` does, counts it as the path |
| 408 | The request did not arrive in time: its head within 10 seconds of the connection, its body at some 16 KB a second (10 seconds at least), so that slow senders cannot hold every connection |
| 409 | The request is right but cannot be done as things are now: an id taken, a thing in use, a file that cannot be used |
| 415 | A change is not sent as JSON (`content-type: application/json`), also one with no body: the answer says what to send |

The answer to making a task says what will run it, as a read of the task does: `runs_as`, the agent program or
account, and `runs_as_name`, its name. `kind` beside them is only what was chosen for this task, and is empty when that
is the project's own agent. A program that follows a task reads `GET /api/tasks/N/status`
([task-command.md](task-command.md#the-requests-behind-it)).

The page names the organization that is open on it with every request (`workroom-org: ID`; `?org=ID` where a header
cannot be sent). `api/place.rs` says of each kind of request what it is about: the things its path, query and body name,
a list of many organizations' things, or the whole computer. A new kind that has no line there fails a test. A
thing of another organization than the one named is refused as one that does not exist: the same words, 404 for one the
path names, 400 for one the query or the body names. The one request meant to go across moves a project (its setting
`org`): the project has to be in the organization named. A request that names none is not held to one: a command of the
person's own (`workroom task`, a script with curl) works on the whole computer. So does `*` for a list, which the page
asks for "Show all"; a single thing is not to be had with it.

A list for an organization that is named is cut to it on its way out, in `api/apart.rs`. It goes by what may stay: a task
or a project of another organization keeps only the fields listed there, and a field added to them later is left out until
it is listed too; what cannot be placed is left out. The live updates pass the same place: one about another
organization's task is sent with its number, its time and its kind, so that a page can tell that it missed none, and counts
anew. The page test `pages-org-apart` reads every answer and every live update the browser gets, and searches them for
the other organization's words. What the organizations share (an account, a tool) can be used by all of them, so what a
change of it says, refused or made, names who uses it here and only counts the others: `told` in `account_users.rs`,
`agents_to_change` and the answers in `mcp.rs`; the flow part `places` asks for each. `GET /api/places` counts, since the last
start, the requests that name none or were about another one, by their first word and by the program that sent them, and
names no thing.

A request that carries a person's words to an agent passes `api/key_notice.rs` before its route. When the words or an
attached text file hold a key by its known beginning (`agent::keys`, the one rule: the page has none of its own), it
is refused with 409 and nothing is made or sent. `api.key` holds what was found (`found`: each `key`, and the `file` it
stands in) and `accounts`, whether one is an agent program's own sign-in. The same request with `"key_anyway": true`
goes on, and the record gets `prompt.key_anyway` once it was carried out. The check makes no network call and keeps and
logs nothing of the text; what it found is only in the answer to who sent it. The same rule blanks keys in every text that
goes into the record, and in a task's title, which names branches and commits. Words that are cut short for the record
have their keys taken out before the cut (`record_entry::clip_clean`): the piece a cut leaves of a key may not be known
for one. It notices by shape: a key with no known
beginning, or one written in another form, goes by, and what a webhook or a schedule brings is not looked at.

Named agents are the one thing made with an id that is not refused when taken: their id is made from their name, so
a second agent of one name gets `-2` ([agents.md](agents.md#named-agents)).

Who the page answers without its password (`api/mod.rs`, `own`): a program of the user who started Workroom, by the
kernel's table of sockets, whose request is addressed to `127.0.0.1` or `localhost` at the page's port and carries
no header a proxy adds (`Forwarded`, `X-Forwarded-...`, `X-Real-IP`, `Via`). Every other request signs
in with the page password, or is refused when there is none. What holds the door before a request is let in:

- **A large body is for a request let in alone.** A request's body is read before it is answered, so one that is
  not this user's own by that same rule, and comes from no browser signed in now, may send at most 16 KB (a
  password or a setup code). A proxy of this user's, or a name made to point at 127.0.0.1, gets no more. A test in
  `api/tests.rs` holds it on the function `handle` uses.
- **A POST says how long it is.** One with no `Content-Length`, or one that names `Transfer-Encoding`, with a length
  beside it or not, is refused with 411 from its head alone, a hook's too (`api/http.rs`). What it still sends is read
  and dropped for 10 seconds at most, so that the sender reads the answer, and the connection is closed: nothing of
  its body is ever taken as a request. A length of 0 is a length. Tests in `api/tests.rs` and the flow part `intake`
  hold it.
- **The sign-in is checked from outside, by another project's rules.** `scripts/sign_in_check.py`, an unchanged copy
  of Latchwise's own check, drives a running Workroom as a stranger would (`crates/workroom/tests/sign_in_rules.rs`,
  in `cargo test`, so on every pull request). Where it cannot run, the test fails and says NOT RUN. Where Workroom
  differs from the rules is written at the top of `crates/signin/src/lib.rs` and in [remote.md](remote.md), the same in both. The
  check is given Workroom's own number for one of them: Latchwise says a body is at most 2 MB, and a signed-in person's may be
  12 MB here, for attached files. It does not ask about the others.
- **A sign-in is a person's** (`crates/signin/src/account.rs`). The account is a person's id and their password, nothing
  else. The password stays in `page-password`; `page-account` beside it says whose it is, so an older Workroom still opens
  with the same files. There is one account and no way to add another. A password from before is the one person's from the
  first start on. A request with a sign-in is that person's, one from this user's own browser or a command here is the
  person's who runs the computer, and one that is only signing in, or choosing the first password, is nobody's until it
  succeeded. A person who was removed is let in no more, and their sign-ins end at their next request or the next start.
  Each kept sign-in says whose it is, when it began and was last used, and the kind of device in words of Workroom's own,
  never a browser's text. At most 100 are kept; one more ends the one not used for the longest time.
  What a missing or damaged file does: `page-account` missing while the password is there is as at the first start, the
  password is the one person's; `page-password` missing, or either file unreadable or damaged, lets nobody in from
  elsewhere, and the page says why. This user's own browser goes on in every case.
  The account is in no backup and outlives the database, which can be put back or made anew. When it names somebody the
  database does not know, a start makes them again with the same id and has them run the computer in the place of the one
  just made (`people::at_start`), so there are never two of one person. That is only for somebody just made, who has
  nothing: where the person who runs the computer has a name, or anything in the database is kept with their id, the
  account is another data folder's, started with the same settings. Nobody and no file changes then, nobody is let in from
  elsewhere, and the page, the start's log and `workroom password status` say to delete `page-account` if this is the
  right data folder: the password is then the person's here, at once.
  Whether a person is known and not removed is read for every request with a sign-in. When that read fails, the request is
  answered 503 "try again" and lets nobody in, the sign-in stays, and an open live stream sends nothing and asks again
  until it can tell: a read that failed is never shown as a sign-in that ended.
  What this does not hold: with `page-account` deleted and the database made anew, nothing says who the person was. They
  get a new id, and browsers that were signed in must sign in again. Tests in `crates/signin/src/tests.rs`, `people.rs`,
  `api/tests.rs`, `database/tests/`, `pages-sign-in.mjs` and the flow parts `harder` and `whose_password` hold it.
- **No one address holds every connection.** At most 256 connections are served at once; one more is closed
  unanswered. An address other than this user's own programs on this machine holds at most 32 of them (an IPv6
  address is counted by its /64, the block one network is given), and all such addresses together at most 224, so
  32 are kept for the page on this machine. A request's head must arrive within 10 seconds and its body at a
  steady pace (the 408 above), so a slow sender gives its connection back. What this does not hold: a proxy in
  front of Workroom that runs as this user on this machine is counted as this user, so whoever it serves shares
  the room kept for this user; the proxy's own limits are what hold them apart. A test in `api/tests.rs` holds the
  shares.
- **Wrong passwords are checked only so often.** Each address gets 5 tries a minute and 30 an hour, all addresses
  together 300 an hour; past that a sign-in (or a setup code) is answered 429 unchecked. An IPv6 address is counted
  by its /64, so the many addresses of one network are one guesser. A right password is not counted. This user's
  own browser on this machine needs no password and is never stopped by any of it, so the person can always reach
  the page there (or run `workroom password set`). The password of now, which a change of it on the page asks for, is
  checked in the same place with the same count, on this machine too, and so is a backup code. What this does not hold: behind a reverse proxy on this machine
  every browser it serves comes from the proxy's address, so they share one address's tries, and one stranger's
  wrong guesses make the others wait too. Workroom does not take the proxy's `X-Forwarded-For` as the address: it
  has no way to know which proxy to believe. Tests in `api/tests.rs` and `crates/signin/src/tests.rs` hold it.
- **A sign-in ends after 7 days without use, and at the latest 90 days after it was made** (`crates/signin`), also when
  the browser signs out or the password is set or cleared. Use is what a person does: opening or reloading the page,
  and a press, a key or a scroll in it, which the page tells the server (`POST /api/used`) at most once an hour. The
  requests an open page makes by itself, and its live stream, are not use, so a tab forgotten on a device is signed
  out after 7 days. What this does not hold: the page's word is taken for it, so a program that has the cookie can say
  it too, until the 90 days are over. Use is written to `page-sessions` at most once an hour for each sign-in. A
  sign-in may so end up to an hour early, or two after a restart, never late. Tests in `api/tests.rs` and
  `tests/pages-sign-in.mjs` hold it.
- **A person sees and ends their own sign-ins, and only who knows the password, or has its backup code, changes it** (`crates/signin/src/sign_ins/own.rs`,
  `own_sign_ins` in `api/gate.rs`; Settings, Signing in). `POST /api/sign-ins` lists them, `/api/sign-ins/end` and
  `/api/sign-ins/end-others` end one or all others, `POST /api/password` changes the password. Each passes the checks of
  every request, and looks at whether who asks is still signed in once more when its turn comes, so of two browsers that
  end each other at once one stays. In the list a sign-in has a name made one way from what `page-sessions` keeps of it: it
  signs nobody in, and what the file keeps is in no answer. A change asks for the password of now, also on this machine, so
  a stolen sign-in is not enough for it. Then every sign-in ends, and the browser that asked gets a new one. Of two
  changes at once one wins and the other is told, also when one is made in the terminal: both take a lock on the settings
  folder and the page looks again at what is stored. The step is written to the record first. Not written: nothing
  changes. Written, and then the password cannot be saved: the old one stays, and `page.password_not_saved` says so. No tool,
  workflow or schedule asks for any of this. What this does not hold: a program that runs as this user outside
  a sandbox, an agent whose sandbox the person turned off among them, is taken for the person on this machine. It can end
  sign-ins here, and run `workroom password set`. A stolen sign-in can end the others, though not change the password: end it
  from this machine, or change the password. Where a disk knows no locks on a folder, a change in the terminal at the very
  moment of one on the page is not held apart. Tests in `crates/signin/src/tests.rs`, `api/tests.rs` and
  `tests/pages-signing-in.mjs` hold it.
- **A backup code opens the page to who forgot the password, once** (`crates/signin/src/sign_ins/backup_code.rs`; Settings,
  Signing in, and "Use a backup code" where the page asks for the password). One code, 25 letters and digits (123 random bits), in
  one answer and nowhere after it. It is made (`POST /api/backup-code/make`) and deleted (`/api/backup-code/delete`) only
  with the password of now, also on this machine, so a stolen sign-in is not enough. `page-backup-code`, for its owner
  alone, keeps a one-way hash of the code together with the stored password and the person: a password that was changed in
  any way, by an older Workroom too, makes the code worthless without anybody touching the file. A missing, damaged or
  unreadable file means that there is no code. `POST /api/signin/backup-code` takes the code and the new password from a
  browser that is not signed in, in the same place, with the same locks and order of steps as a change of the password: of
  two at once one wins, and a step that cannot be recorded or a password that cannot be saved changes nothing, the code
  still holds. Then every sign-in ends, this browser gets a new one, and a new code comes with the answer, as it does when
  who has a code changes the password in Settings. The file holds the old code and the new one for the moment in which the
  password is written, and only the one of the password that is there counts, so a stop halfway leaves one that works.
  A wrong code is a guess like a wrong password, and its answer is the same whether there is a code or not. The record
  says that a code was made or deleted, and that the password was changed with it and on what kind of device; Settings
  says when that was last, from the record, where who has only the code cannot take it out. What this does not hold: whoever
  has the code has the page, as with the password. The hash of a wrong code is worked out before the file is looked at,
  but reading a file that is there takes some microseconds longer than finding none. When Workroom stops between the
  record's step and the saving, the record and Settings name a change that did not come about. Backups made by a Workroom
  from before the code take the file along; it holds the hash alone, which nobody can guess back. Tests in
  `crates/signin/src/tests/backup_code.rs`, `api/tests.rs` and `tests/pages-backup-code.mjs` hold it.
- **A live stream ends with the sign-in that opened it.** `/api/events` asks whether it still holds before each event
  and at least every second. This user's own browser has no sign-in, and its stream is not asked. Tests in
  `api/tests.rs` and `tests/pages-sign-in.mjs` hold it.
- **An open page whose sign-in ended is covered by the sign-in form**, and goes on as it was once the person signed in,
  with what they had typed; a change it had sent is refused and not sent again. Only the server's own answer to
  `GET /api/signin` counts as an end, so a restart does not look like one. What this does not hold: what the page had
  read before stays in that tab's memory, under the form, where someone at that browser with its developer tools can
  find it. Close the tab, or sign out in it, on a device you leave.
- **A signed-in browser holds its key in a cookie the page's scripts cannot read** (`HttpOnly`, `SameSite=Strict`,
  for 7 days, sent again whenever use is counted, so a browser left alone loses it). What this does not hold: browsers
  keep cookies by host, not by port, so the browser also sends that cookie to any other web server on the same host
  name or address, at any port, and one run by someone else could keep it and use the page as the person until the
  sign-in ends. Reach the page from other devices only at a name or address
  that serves nothing else you do not trust, or through HTTPS on a name of its own.
- **The page is served over HTTPS when it listens beyond this machine** (`https.serve = auto`; `crate::https`,
  `api/conn.rs`). The same port takes both: a connection whose first byte starts a TLS handshake is answered over TLS
  (1.2 or 1.3, rustls), any other as plain HTTP. Plain HTTP is answered only to this user's own browser at
  `127.0.0.1`, to a hook, and for the pages that help a device trust the authority (`/https`, `/workroom-ca.crt` and
  their style sheets); a `GET` from anywhere else is sent to the same path over HTTPS (308) and any other method
  is refused (403), so a password is not sent in the clear by mistake. Over TLS the session cookie is `Secure`. The
  certificate is the person's own (`https.cert`, `https.key`) or one Workroom's local authority signs, made the
  first time in `https/` beside the settings file: a folder only this user may enter, the authority's key and the
  machine's key readable by this user alone. The authority may sign certificates and nothing below it may
  (`pathlen 0`); the machine's certificate is good for 397 days, for server use only, for `localhost`, the
  loopback addresses, the host name and `NAME.local`, the machine's own addresses and `https.names`, and is signed
  again at a start when those names change or fewer than 30 days are left. These settings are set from the terminal
  only and read at the start. What this does not hold: a device that trusts the authority believes any certificate
  signed with its key, for any name, so whoever can read `https/authority.key` (this user, or root) can pretend to
  be any site to that device; the authority is not limited to this machine's names (browsers do not all honour such
  limits). The certificate offered at `/workroom-ca.crt` comes over plain HTTP, so the person must compare its
  SHA-256 with the one `workroom start` printed before trusting it. The ring crypto provider is used, without the
  post-quantum key exchange rustls' other provider has. Tests in `https/tests.rs` and the flow part `https` hold it.

The record (`crates/ledger`, `crates/store`) is written one entry at a time under a lock: the entry is put down in the
database as intended, with its whole line; the line is written to the file and flushed to disk; then its hash is copied
to the anchor table, which ends the intent. An append that fails after its line was written (the flush, or the anchor
copy) cuts the file back to where it ended and ends the intent, so that the action the caller then gives up is not taken
in by the next write as one that happened. `workroom record verify` names every line that does not fit its hash, the one
before it, or the anchor copy. Workroom repairs one thing only, the entry it was writing itself when it was stopped (a
crash, a kill, the power going), and only on its next write, which is the `workroom.start` entry when it starts again: a
whole line that is the intended one gets its anchor row (zero bytes after it, which a power loss can leave where the
file grew but its end did not reach the disk, are cut), and a line cut short whose bytes are the start of the intended
one (and perhaps zero bytes after, or only zero bytes), right after the line the intended entry chains to, is cut from
the file and kept beside it as `ledger.ndjson.cut-N` (`.cut-N.2` and on when that name is taken, so an earlier cut is
never written over). Either way a `record.repair` entry says what was done. A line the database did not put down as
intended is never taken in or cut, so damage anywhere else, a line added by hand at the end included, stays for `verify`
to name. This is what databases and other logs do with a record cut short at the end (SQLite and PostgreSQL write-ahead
logs, etcd, Kafka, Redis, immudb), with the bytes kept as etcd keeps them. It does not guard against someone who can
change both the file and the database: the anchor copy never did.

A look through the record does not hold the record whole. A check of it reads the file piece by piece
(`ledger::report`), and whatever looks through it, a task's entries on its page, "what happened" on the Overview,
"Before you start", goes a line at a time and keeps only what was asked for (`ledger::record::each_line`,
`last_matching`; `Engine::record_last`, and `Engine::record_marked`, which reads as JSON only the lines that hold a given
piece of text, for a task's times), so an ask for every entry still holds every entry. The record grows for as
long as Workroom is used, so what one look takes must not grow with it; the tests `crates/store/tests/since_memory.rs`
and `crates/ledger/tests/lines_memory.rs` count it, and `tests/checks/test_record_reading.py` refuses a whole-file
read beside the record's file. A record with bytes in it that are not text is not read by lines either: the look ends
in an error, and no agent starts until the record is seen to. Each look still passes over
every line: an index of where a task's lines are is the step after.

What a step does when the record cannot be written depends on whether it has happened (`crates/workroom/src/recorder.rs`):

- `Engine::rec` is for what comes **before** the act: a person's request, a turn's start, a permission. It waits 5
  seconds at most, then fails, and its caller does nothing or undoes what it did. So nothing is done that the record
  does not hold.
- `Engine::happened` (and `note`, for what Workroom says by itself) is for what **has** happened and cannot be undone: a
  turn's end, a merge, a file sent. It tries for a second. Failing that, the step is appended to `record/waiting.ndjson`
  (mode 0600, written whole and flushed, `crates/ledger/src/waiting.rs`), beside the record and in no sandbox. A thread
  that is there only while something waits tries again twice a second.

Nothing overtakes a step that waits: later steps queue behind it, and `rec` writes what waits before its own entry. A
late step goes through the same append as any other (lock, intent, chain, anchor copy, keys taken out), and carries an id. A stop
between the append and the shortening of the file leaves the step in both; so a step whose append may have landed is
looked up in the record by its id before it is written again. Each lands exactly once, whatever moment Workroom is killed at, also when
another program (`workroom consent accept`) wrote entries in between. When the waiting file cannot be written either,
the steps are held in memory, the page says in red that they are lost if Workroom stops, and the health check fails.
What this does not hold: a step whose process is killed in that first second, before it stands anywhere, is as if the
kill had come just before the step.

This follows what audit systems do: HashiCorp Vault refuses a request that no audit device can log, auditd lets its
administrator choose what a full disk means, and services that must not lose a message write it to an outbox first and let
the reader drop a repeat by its id.

Once a day (`backup.rs`, from the clock thread) Workroom backs up what it could not make again: the record copied while
the record's lock keeps appends out, and the database after, without the lock, with SQLite's `VACUUM INTO`; the anchor
rows of entries appended meanwhile are taken out of the copy (rows are only ever added), so the two agree as of one
moment, and appends are not held up for the database's copy. In the copy, a workflow's command that waited or ran is
stopped and its item waits for the person, by the same statement as for a copy that `workroom database put-back` puts back
(`db/commands.rs`): once put back, it may have run since. With them goes the settings folder; keys stay out, as each
is promised to be in one file only, and so does what is secret in the settings folder (`backup/secrets.rs`): the local
authority's folder `https/`, `page-password`, `page-account`, `page-sessions` and `page-backup-code`, the file `https.key` names, agents' sign-in files and
accounts' login folders, all known by their real paths wherever in the folder they are; and any other file that is a
private key or a sign-in by its name (`.pem`, `.key`, `.env`, `credentials.json` and the like) or by what it holds (a
PEM or PGP private key, a password's hash). When the settings file cannot be read, so that what it names is not known,
only it and the organizations, named agents, workflows, prompts, goals and workspaces beside it are copied. The entry names these secrets
under `never_in_a_backup`, apart from `left_out`, and the backup's `README.txt` says what to do without them. What this
does not hold: a secret under an ordinary name that no setting points to and that does not look like a key, or one
written into a prompt or another text, is copied as any file is; and backups made before this rule are left as they
are. The settings folder and the data folder are compared by their real paths, so a
settings folder that holds the data folder leaves it out however it is named (a relative `WORKROOM_CONFIG`, a link), and
when the settings file is in the data folder itself only it and the organizations, named agents, workflows, prompts, goals
and workspaces beside it are copied. Links are not followed, and a settings file over 16 MiB or a settings entry that cannot be read is
left out, the rest still backed up; the `workroom.backup` entry names what was left out and why. No backup is begun
without room on the disk for the database's copy. A backup is written as `.partial-NAME` (any left by a stop is removed
by the next) and renamed when whole, into `backups/` of the data folder, folders and files readable by their owner only;
it is a data folder of its own, which `workroom record verify --home` checks. The newest `backup.keep` (7) are kept, the
one just made always among them; a backup dated later than now (made while the clock was wrong) neither puts off the
next one nor counts as recent in `GET /api/health`. Projects are not in it: they are the person's repositories and hold
every task's branch.

The database has a version, SQLite's `user_version` (`db.rs`; 0 is every database from before it was kept). A start goes
through what the program needs in one transaction: new tables and columns, which an older program does not mind, and
the steps from the database's version to the program's, for what it would misread. (Version 2 gave
a project's folder a table of its own.) When that would change anything, the
transaction is taken back and the whole database is copied first (`database/`): `VACUUM INTO` a private file in
`database-copies/` of the data folder, read through (`quick_check`, the same version, the same tables), written to the
disk, renamed. Then the change is made, whole or not at all, with a row in `database_log` from which the start writes
`database.change` once the record is open. (The index of what was said is no such change: it is made later, from what is there, see "Finding what was said" below.) With no room for the copy, or a copy or a change that fails, nothing is
changed; a database of a higher version than the program knows is not opened, and nothing is written to it by a command
either. The copy of 480 MB took about a second on a fast disk, and an ordinary start makes none. Two copies are kept, one of
them of an older version where there is one. They hold conversations as the database does: only the account that runs
Workroom can read the folder, no sandbox is shown it, and no daily backup takes it along. While the copy is made, or where the start cannot go
on, the address answers all the same (`api/starting.rs`): a page that says what is going on and opens Workroom by
itself after, `GET /api/health` with 503 and the same words, and 503 to everything else. What went wrong is said only to who may use
the page. A start without room, or before a newer database, looks again every half minute.

`workroom database put-back` (`database/put_back.rs`) works on a stopped Workroom only: it takes the database out of its
write-ahead mode, which SQLite gives nobody while another program has it open. It makes a second file of the copy ready, reads
it through, gives the present database a second name beside the copies, and renames the new file over the first, so
there is a whole database under the name at every moment. The record is not touched, and what it is checked against (the anchor
rows) is taken over from the present database unread: an entry that was changed, cut or added before is found after as
before, and a copy cannot be used to make a changed record look whole. Any error beside a database that can be read refuses
the whole step. Where the present database is damaged, those rows are still taken over when they can be read; only when they
cannot is there nothing to take over: the check then says of each later entry that it is not confirmed, and entries missing at
the record's end cannot be noticed any more, which the command says. Going
back gives no agent more than it has now: an "always allow", a shared folder, a task's way of asking or a coordinator's leave
that the person took back or narrowed since stays so, a coordinator that is off stays off, the commands after Finish and
for a ready-made build are the present ones, turns let through past a budget are taken out, and what was used since still counts. Which
agent has a name now is taken over too, as the agents' files are, so that no suggestion for an agent of before can be approved
into a new one of its name; where the present database cannot say it, no suggestion that waited in the copy stays. A
change of an agent's notes that was under way in the copy is dropped, since the files did not go back. People stay who they are now, under the
same ids, for the record names them, and work that is there now keeps the `uid` it has. No number
of a task, project, turn or suggestion is given twice, also where the copy is from before Workroom kept such a thing. What ran or waited then is stopped, and every project is paused. The record
gets `database.put_back` with who did it; the steps that wait to go into the record stay in their own file.

The page checks the record every 20 seconds while it is open. That check goes on from the last one that found the
record intact (`report::verify_since`): when every byte that check read is still there unchanged (a SHA-256 of them,
read again each time) and the anchor copy holds the same entries up to there, only the entries added since are worked
out, from where the chain stood. Anything else, and every entry is worked out again. Either way the answer is the one
`workroom record verify` gives, so an edit anywhere, of any size, is still named at the next check; what is saved is
working every earlier entry out again (about a second for 100,000 entries, 45 MB, against some 60 ms to read and hash their bytes).
"Check it all again" on the page, and the command, always work out every entry.

The engine's work shares one database connection, one user at a time, so while one write waits for a stalled disk or
another program, everybody else waits behind it. What an open page shows (`GET /api/state` and `GET /api/tasks/N`) is
therefore read on a second connection that cannot write (`page_reads.rs`): in the database's write-ahead mode a reader
waits for no writer. Each call of it reads as of one moment. With the database held for 30 seconds these answers took up
to 30 seconds before and 0.05 now. Changes, and the page's other answers, still wait. For live events a page asks for
each of the two once at a time (a read with no answer for 30 seconds is waited for no longer), and after a slow answer
rests about as long as it took, at most 5 seconds (`web-app/src/lib/soon.ts`); what the person does is read at once. In a
test build (`debug_assertions`), a database call made inside another on the same thread ends the run at once with both
places (unless a test sets `page_reads::tests::ON_PURPOSE` for its own thread); a release build refuses the call, says
so once and goes on.

A wait for a task (`GET /api/tasks/N/status?wait=S`) is read on that second connection too. It looks when something happened to its task
(`engine/stirred.rs`), and every two seconds besides, for what nobody tells of. What is shown of the line for room
(`Engine::line_as_shown`) takes several questions to the database for each turn that waits. Inside one look along the line a
task's row, its project's and its parts are read once (`engine/read_once.rs`), and the next look reads them anew, so nothing read
before the lock was taken decides who starts. What is shown is made once for all who ask at the same time
(`engine/shared_answer.rs`): each gets an answer begun after they asked. It is made without the lock
that turns start under, so that reading holds up no start; what decides who starts still looks under that lock.
`engine/reading_cost_tests.rs` holds how much these answers read.

**What waits for the disk** (`engine/on_its_way.rs`). What decides something is committed with `synchronous = FULL`: it is on
the disk before anything goes on. The upkeep of the database does not wait (the index for finding words, the clearing of
repeated lines), nor do two things that six agents write some seventy of a second: the lines an agent writes on its way (what it says and thinks, its tool calls and what they gave), and the raw
lines to and from its program (`frames`). They are in the database at once, and on the disk with the next change that
waits or within a few megabytes. So if Workroom ends, however hard, nothing is lost. If the computer loses its power, the
last of these lines may be gone: usually a few seconds of them, more where one command has run for long and nothing else
was saved meanwhile. The database stays whole. States, questions, answers,
settings, turns and what they used wait for the disk as before, and so does the record, a file of its own. After a start
of the computer the numbers of a conversation's lines go on a million further up, so that an open page never takes a new
line for a lost one that it had seen.

**Finding what was said** (`engine/find_said.rs`) is one search, for the person's Ctrl K (`GET /api/find?q=WORDS`) and
for the agents' `search_sessions` ([messages.md](messages.md#reading-other-sessions)). The two differ only in what
they may see. The person's looks through what they wrote, what agents said and asked, and the answers they picked, in
every task and quick chat the page lists: archived and finished ones too, discarded ones not. With `&org=ID`, as the
page asks, it looks through [that organization's](agents.md#organizations-on-the-page) alone. What they wrote includes
each task's own text, also while the task waits or where a workflow started its agent: once per task, and not when a
message of theirs says the same text. It includes what they wrote with a move of an item or to a step of a workflow,
of which Workroom's note keeps the first 2,000 characters: words after those are not found. The search leaves out what
Workroom told an agent, tool calls, thinking, and what the person wrote in a team chat (its agents' words are found in
the chat each answers in). Sign-in tokens are blanked before a text is looked at, so none is shown and none is found
by its letters. `%` and `_` are signs like any other. Words are matched as they were written: words with Markdown's
signs or a line break between them are not found together. It gives at most 20 places, 3 of one task.

Each search reads on a connection of its own that cannot write, opened for it and closed after it, so neither an open
page's reads nor another search wait for it; it does use the disk and a processor while it runs. A newer search from the
same page ends the older one: the page sends a name it makes up as it loads and a number that rises, so one browser ends
no other's. Which texts there are comes from an index of the events, newest first, so the output of tools is never read,
and common words end the search early.

For words that are rare or nowhere, every text would have to be read. So an index of words (`said_index.rs`) first names
the texts that may hold them, and only those are read. It is SQLite's own full-text index (FTS5) and holds, for each
text, which three characters stand together somewhere in it, after sign-in tokens were blanked and in lower case; not the
texts, nor where in them something stands. It is a sieve only: what is found, in what order and who may see it is decided
by the search, from the events, as without it. Both sides are put in lower case by the same function of this program and SQLite
takes the letters as they are, so no letter's lower case can differ between the two. Where the index cannot answer for
certain, every text is read as before: for fewer than three characters, while it is built, and when it is damaged.

- *Kept up to date.* An event's words go in with the event, in one transaction. Triggers in the database list each such
  event that is written, changed or deleted, whichever program does it, and putting the words in takes it off the list:
  so what an older Workroom writes, which knows no index, stays on the list. A search reads what is on it, and the
  upkeep (`engine/said_upkeep.rs`) works it off. The words of a deleted event are cleared out of the index then.
- *Built in the background.* The upkeep begins once the page has been open for a minute, works in steps of some milliseconds
  and rests as long as it worked. A stop at any moment loses nothing; the next start goes on from there. Unlike other new
  tables, these are therefore not made as the database is opened, and no copy of the database is made for them: nothing in
  them is not in the events too.
- *When something is wrong with it.* The upkeep reads it through once after each start, and a search or a write that meets an
  error says so. Workroom then prints it in its log, reads every text, and builds the index again. An event that the index
  does not take is written without it. Damage in it alone keeps no copy of the database from being made or put back, nor the
  database that was put aside from going back in turn: where SQLite finds something wrong and there is an index, each table
  beside it is looked at by itself. A copy put back goes back without the index, and without pages that broke with it; the
  index is built from the events that are there then. A daily backup only reads, so a broken page of the index fails it; the
  upkeep then reads the index through and builds it again, and the next try, an hour later, goes through. It is built
  again, too, when a new version changes what counts as a token or as an event's words.

It is a part of the database's file, and of each copy and backup. Measured with 30,000 texts of 100 to 5,000 bytes made of
the sentences of these documents, between 70,000 results of tools (759 MB; the release build on a small 12-core ARM computer,
reading from its SSD; `cargo test --release -p workroom what_the_index -- --ignored --nocapture` measures it again):

| Words | Texts read, without and with the index | Time | With nothing of the database in memory |
|---|---|---|---|
| common | 892, 256 | 26 ms, 26 ms | 0.14 s, 0.09 s |
| two common ones, nowhere side by side | 30,000, 2,766 | 164 ms, 41 ms | 3.3 s, 0.48 s |
| in one text | 30,000, 1 | 152 ms, 15 ms | 3.3 s, 0.03 s |
| nowhere | 30,000, 0 | 161 ms, 15 ms | 3.1 s, 0.04 s |
| two letters, nowhere (the index is not asked) | 30,000, all | 157 ms, 160 ms | 3.3 s, 3.4 s |

The index took 23 MB and was built in 75 seconds, its rests among them, while events were written: they took 4 ms in
the middle and 0.13 s at most. After that, writing an event of 300 bytes took 0.95 ms in place of 0.69, and one of 2,400
bytes 1.4 ms in place of 0.7. Each task's own text is not in the index: those are read each time, one for each task.

The page asks once typing has paused for 200 ms, and shows an answer only while its words are the ones typed
(`lib/findSaid.ts`). A conversation's view holds its last 3,000 events; a place before those is read with what was said
around it (`GET /api/tasks/N/around?entry=E`) and shown above the rest, without Workroom's own notes of that
time. The page adds what it shows for such a place where nothing is read out as new; only the place itself is.

The Agents page (`engine/agents_page.rs`) runs each agent program on the host, outside the sandbox, when the page asks:
its `--version`, and its own question "am I signed in?" where it has one (`claude auth status`, `agy login --status`).
Each runs with the person's own home folder, as the program would in their terminal, in the system's temporary folder,
with no input, for at most 15 seconds; no prompt is sent and no model is called. Of Claude Code's answer only whether it
is signed in, how, and until when are kept; its account is dropped. Copilot CLI has no such question, and keeps the
account it signed in, and on a machine with no keyring the token too, in its own state file (`config.json`, JSON with
comment lines): Workroom reads only that file's shape, whether it names a signed-in account and whether a token entry
for it is there and not empty (`engine/copilot_login.rs`). A token's characters are skipped over as the file is read,
never copied out or kept, the bytes read are overwritten with zeros before they are let go, and the account's name is
compared and dropped. No other sign-in file is opened. What each program said is kept in memory a short while
(`engine/said.rs`): a version until the program's file changes, a sign-in for 30 seconds or until its file changes,
what an account says of its use for a minute, shown while it is asked again in the background. "Check again" asks
everything again at once.

An account (`agent/src/accounts.rs`, `engine/accounts.rs`) is an agent program with the folder it keeps one login in,
written in the settings file; each kind's default login is one without being written. An account of an open ACP agent
(`acp`) is a named profile of a program Workroom does not know: its program, words, network list and sign-in file are
its own, and it is given nothing that the settings set for `agent.kind = "acp"`. Workroom keeps to four things
about them. It never copies, collects or passes on a sign-in: a person signs an account in with the program's
own command, in their own terminal or in one Workroom runs for them from Accounts (`engine/program_runs.rs`: the
program's fixed sign-in, update or install words only, on this machine, outside the sandbox, with no display so it
prints a link and a code; what it prints is kept in memory, not in the record or a file), and to ask "am I signed
in?" Workroom sets the account's folder
(`CLAUDE_CONFIG_DIR`, `COPILOT_HOME`) for that one run of the program. A task runs as the account it was made for or
not at all: its sandbox is shown that account's sign-in file, in the same place and behind the same wall as the default
login's, and a task whose account is gone does not start with another login. Every agent, whichever account it runs
as, is refused a tool folder or a read-only bind (`agent.extra_ro`) that holds or lies in any account's login folder,
any kind's default sign-in or a folder of the home folder that holds keys (a folder of downloaded packages in one, such as
`~/.cargo/registry`, may be shown), checked again before every turn. Such a bind lands in the sandbox's home folder
(`/tmp/home`), never in an agent's own folder, which the sandbox lets it write; an agent whose `HOME` is its own folder
is given the tool's variable for the place (`CARGO_HOME`, `RUSTUP_HOME`, `npm_config_cache`,
`PLAYWRIGHT_BROWSERS_PATH`), and only for a tool a bind is there for. A folder the person shares with one task or
project on the page ([shares.md](shares.md), often in answer to an agent's `ask_for_folder`) is such a bind too, at
`/opt/ref/NAME`, under the same rules, kept by its real path and left out of a turn when it no longer passes; it is an
answer of the person's on the record, not a setting, and does not change "Before you start". And Workroom moves work between accounts only
where the person listed accounts to go on with when one reaches its usage limit (`agent.fallback`, off by default) or, by
a choice of its own (`agent.kept_goes_on`, off by default), is past the part they keep, and spreads no work otherwise. A login folder is checked by its name and by where links lead (inside the home folder,
outside the data folder and every project), not by looking into it; the same holds the other way round, so a folder
that holds or lies in a login folder is not added as a project or started with git, and an account written by hand
into a project Workroom knows leaves the settings file unused. The same holds for every sign-in file: an account's,
one set by hand (`agent.login_file`), and each kind's default one. Found when Workroom starts (a project added
before the rule), an account whose login folder is in a project is not used, and the settings say why: no task runs as
it until its login is moved. Named agents (`agent_files.rs`) are Markdown files in
the `agents/` folder of their organization; they choose among what the settings already allow and widen nothing. A task started
as one keeps a copy of its instructions in its own row, so what its author agent is told cannot change under it; they
are the person's words.

An organization (`orgs.rs`, `engine/orgs.rs`, [agents.md](agents.md#organizations)) is a folder of plain files in the
settings folder: `org.md`, with a short header and the standing notes its author agents are given, and `agents/` with
its named agents. The settings folder itself is the built-in organization `default`, so a setup from before works with
nothing moved; others are in `orgs/ID/`. Workroom keeps to four things about them. The files hold nothing of the
machine and cannot widen what the settings allow: a header has a closed set of keys (`schema_version`, `name`,
`about`), none for a sign-in, a rule, the network or a folder, and a file with another key is refused whole. A file
that is wrong is said and not used, never half-used: a wrong `org.md` takes the whole organization out of use, a wrong
agent file that agent alone. A project is in one organization, by the key `org` of its table in the settings file,
which gives its agents nothing more to reach or do; a task is made in its project's organization, started only as one
of that organization's named agents, and keeps the organization's id, name and notes in its own row, so they cannot
change under it. And the record says where each step belongs:
from this version on, every entry about a task or a project, and every entry that changes an organization or its
agents, has the organization's id as `detail.org`; an agent at work outside the built-in organization is the actor
`agent:ORG/ID`. Earlier entries are not rewritten: an entry with no `detail.org` is from before, or is about the
machine. (Each entry's own top-level `org`, which the record has had from its first entry, is still `local` for
every entry of this machine: it names the installation, not one of the person's organizations.)

A workspace (`workspaces.rs`, [agents.md](agents.md#organizations)) is a part of an organization, for its projects: a folder
in the organization's `workspaces/` with a header (`schema_version`, `name`, `about`, and an organization's limits but
`sandbox.off`) and standing notes. What holds a project or a task is asked in one place, `engine/holds.rs`: the organization's
limits and the workspace's together, the stricter of each, read at every request. A workspace that is not there, cannot be
used or is reached through a link holds as strictly as a limit goes. It is no wall: it hides nothing. A project names it by
the key `workspace` of its table. The page and `workroom config` write both (`engine/workspaces.rs`), with the record's entry
beside each. An earlier Workroom does not start with a settings file that holds a word it does not know, so a new word of that
file is read by one change before a later one writes it, as this one was. A Workroom from before it was read still does not start
once a project is in a workspace: take the `workspace` lines out of the settings file to go back that far.

A named agent or a workflow may be for one workspace (`workspace` in its file), and a workspace may name what its projects' new
tasks get (`agent` and `workflow` in `workspace.md`). Whether one may be used for a project is asked in one place,
`engine/for_project.rs`, by everything that puts one to new use; a test refuses a new reader of these files that does not ask
or say what else it reads them for. It is a matter of what is offered, and changes nothing of what an agent may do. These
words were read by one version before a later one wrote them, for the reason above: here an earlier Workroom shows a file that
has one as wrong and does not use it. The page's API writes them (`engine/given.rs`), and no tool of an agent's does: one that
something elsewhere uses is not given to a workspace, and the refusal names each such use.

A person (`people.rs`, [record.md](record.md#which-person)) is a row of the table `people`: an id no other Workroom gives,
and a name that may be empty. The first start makes one, for whoever runs the computer, with no name: the page asks for that. Which
person a request is from is answered in one place, `person_of` in `api/mod.rs`: whose sign-in it came with, and without one,
from this computer, whoever runs it. Today that is one and the same person. From there the
person goes along with the thread (`people::by`), as what set a workflow's run off does (`engine/acting.rs`), and whoever
writes an entry or a row takes it from there. Tasks (whose it is, and who made it), turns, waiting messages, messages between
agents, answers, rules, shared folders, checks, places in a line, decided suggestions and changes of an agent's notes keep
the id in `person_id`. What happens later (a message that waited, a turn started again after a restart, a finish whose turn
has come, a change of a note that a stop cut) is done as the person of its row; what
happens by itself belongs to the person whose task it is, and what a schedule or a webhook makes to the one who runs the
computer. No agent is told an id. `tests/checks/test_people.py` refuses a write of such a row that leaves the person out.

What a person is called (`engine/me.rs`) is in their row alone. `GET /api/state` has it as `me`, for whoever asks: `name`,
empty when not said, and `ask`, whether the page is to ask for it, which it does until they answer or choose Later
(`name_asked_ts` in the row, so it holds in every browser of theirs). `POST /api/me` with `{"name"}` says it, and
`POST /api/me/later` puts the question off. A name is one line of at most 80 characters in any script; signs that turn the
direction of the text are taken out, and an empty one is "not said". In a new Workroom the page asks only once the setup
steps and "Before you start" are done. The record has the step `person.name` without the name, and no agent is told it:
agents read "the person". The page shows it only in Settings and in the menu beside it; who did a step or wrote a message
is "You". For a step of somebody else who has said a name, `GET /api/state` has `others`, the names by the person's id, and
the page puts the name to the step as it shows it. The flow part `people` and `pages-ask-name.mjs` hold it.

A goal (`goals.rs`, `engine/goals.rs`, [goals.md](goals.md)) is a file in an organization's `goals/` folder: what work
across its projects is for. It holds the same closed kind of header (`schema_version`, `name`, `about`, `status`) and
notes, and nothing of the machine. A task is put in a goal of its own organization by the person (made in it, or
moved), or by being made by an item that is in one; it keeps the goal's id, name and notes in its row, and its agent
is told them after the organization's. A goal gives a task nothing more to reach or do, except with
`messages.reach` `goal` (below), which "Before you start" names.

A workflow (`workflows/`, `engine/workflows.rs`, [workflows.md](workflows.md)) is one YAML file in the
`workflows/` folder of an organization: the steps a task goes through, written by the person. Workroom has no steps
of its own to add; with no file a task is on the built-in workflow `simple`, whose steps follow the task's state as
it was before. What is promised of them:

- **A workflow file holds nothing of the machine and cannot widen what the settings allow.** Its keys are a closed
  set, none for a sign-in, a rule, the network or a folder, and a file with another key is refused whole. A step
  names an agent by the id of a named agent of the same organization, and a prompt by a `.md` or `.txt` file whose
  real place, links followed, is inside the organization's folder (for the built-in one, whose folder is the
  settings folder, not under its `orgs/`). The file is read as a strict part of YAML
  (`yaml.rs`): an anchor, an alias, a tag or a second document refuses it, so what a file says is what it shows.
- **A file is used whole or not at all.** One that is wrong is said, with the line and the step, and no task is made
  on it; the organization's other workflows still load. A text sent over the API is checked before it is written,
  and written exactly as it was sent.
- **A task follows the version it was made with.** Its row holds the workflow's id and the SHA-256 of the file as it
  was then; the text and its parsed form are kept in the database under that hash. A file that is changed, broken
  or deleted afterwards changes nothing for a task under way.
- **A move is in the record, with who made it.** `task.move` says the step left, the step come to, the workflow
  and its hash, and the organization: by `person` for a move by hand or a chosen outcome, by `workflow:ORG/ID`
  for one an action made, with the person or event that set it off as `principal`. Every change of a workflow
  file is in the record with its text (`workflow.add`, `workflow.change`, `workflow.remove`), and so is the
  layout (`workflow.layout`).
- **A workflow runs only what its file says** (`engine/actions/`). A step's actions are set off by the item
  coming into the step, the end of its agent's turn, a person's message, or the end of the items it made. The
  built-in workflow has none, and a task on it never reaches this code. An agent is started through the one path
  every turn takes (`begin_turn_with`): the same sandbox, network list, rules and consent as a turn the person
  starts, as a named agent of the task's organization, and never over a running turn. A workflow never merges.
- **A workflow's command runs behind a fence, with less than an agent has.** `run_command` runs in a sandbox of
  its own, made for that one run: the files of the task's last commit as its working folder (the copy a
  project's check uses, so nothing uncommitted reaches it), `/usr`, the project's tool folders and its
  downloaded Python packages read-only, no login folder, no sign-in, and no relay socket, so no network at all. Its
  environment is the fence's allowed list, three names Workroom sets (`WORKROOM_ITEM_ID`, `WORKROOM_STEP`,
  `WORKROOM_WORKFLOW`) and, when the project has downloaded packages, the four that tell pip and uv of them
  (`PIP_FIND_LINKS`, `UV_FIND_LINKS`, `PIP_NO_INDEX`, `UV_OFFLINE`); nothing of Workroom's own environment is passed. Its words go to the fence as they are written: no shell, nothing filled
  in. Its output is cut to its last 32 KB, has anything shaped like a sign-in token taken out, and is kept as an
  event; the record has its hash. What it writes does not come back to the task's branch. It may run for its
  `timeout` (a day at most) and is ended with everything it started. It starts only after "Before you start" is
  accepted. That text does not name workflow commands: a command reaches less than the agent the text already
  describes (the same fence, no network, no sign-in), and a change that only lets less happen asks nothing
  (`consent::covers`). A test in `crates/workroom/tests/flow_workflow_actions.py` holds the fence: the command cannot read a file outside the
  task's files or reach a port of this machine, both of which the same command does outside the fence.
- **A step can give its agent the work to read and nothing to change** (`access: read`). It is decided when a
  turn starts, from the step the task is in, for every turn that starts there: the workflow's `start_agent` and
  a person's message alike. Who takes such a turn is decided by the same step: the step's agent, or the item's
  own where the step names none (`put_step_agent`, asked before every turn), so an agent that only read in its
  step is not the one a message reaches after the item has moved on, and does not go on in its conversation
  where the work can be changed. Three things hold the reading itself, each alone enough for the task's branch. The sandbox of such a
  turn is made anew for it, with the work copy mounted read-only inside the fence (`work_read_only`: the same
  bind, remounted read-only, so the kernel refuses each write whoever the program runs as); the agent's own
  login folder and `/tmp` stay writable, as its program needs them. At the end of the turn nothing is copied out
  of the sandbox and nothing is committed: the code that brings work back and commits it is not run, and the
  sandbox with its copy is removed, so no later turn brings it back either (the record has `work.read_only`
  with the commit the branch stayed at, and `session.sandbox` says `work: read-only`). The same holds when
  Workroom stopped while such a turn ran: the turn's row says it only read (`turns.read_only`), and the start after
  empties its work copy and brings nothing back (`workroom.recover` has `read_only: true`). And a request to change
  a file, or to run a command that does more than read (`reading::only_reads`; with the sandbox on, the wider
  `reading::looks` decides commands through `rules::decide_read_only_command`), is refused before the person's
  rules and grants are asked; a mode that accepts edits without asking does not apply. The project's
  instructions (its `CLAUDE.md` and `AGENTS.md`, which Workroom hands to the agent) are given to such a turn as the
  files were at the task's base commit, so an agent that changed the work has not written them. What the turn still is:
  an agent with its network list, its sign-in and its conversation, which reads the whole work copy, the
  worktree as it was when the turn started. It can still tell its model's service what it read. Two tests hold
  the boundary: the fence's live check (`crates/fence/tests/live.py`) writes, adds and removes in a read-only
  work copy and finds it as it was, and `crates/workroom/tests/flow_step_options.py` runs an agent that writes a file without asking, asks
  to write one and runs a command that writes, in such a step, and finds the task's branch and worktree
  unchanged; each fails when its half is taken out.
- **A step can let its agent try things of which nothing is kept** (`access: try`). It is the second half of the point
  above without the first: the same path with a copy that can be written, not a second one. What a turn may do is decided
  once, as it begins, and is one of three (`engine/access.rs`); the rest of the engine asks it one of two questions. *Is
  nothing kept?* is asked where work comes back: for both, no file is copied out and nothing is committed, however the
  turn ends; the sandbox is made for the turn and removed with it; the project's instructions are those of the base commit;
  no tool given to every agent is there; and `bring_in_newest`, which would move the task's branch, is not offered and is
  refused. *Is it read-only?* is asked where a change is asked for, and of a turn that tries things the answer is no: its
  sandbox, network list, rules, grants and mode are those of a turn that writes, never more. Its files are kept from the
  project by the sandbox alone, so with the sandbox off no such turn starts. `project_file_save` is refused there, and
  `run_check` keeps no build and leaves how the project's check stands alone. The record has `work.tried` with the commit
  the branch stayed at. **An older Workroom keeps nothing of such a turn either**: the turn's row, its place in the line
  and the step stored with the task say "reads" in the words it knows, with a mark of their own beside it (`tries`), and
  the mark by itself says nothing. What a turn may do is said by the step the item is in as it begins, also where it
  waited in line or was cut (a message's turn: one that a step started ends with its step); what comes back of a turn
  that ran, by that turn's own row. A plan approved in a turn that tries things is approved for that turn alone: the task
  stays in plan mode. The tests are `crates/workroom/tests/flow_try_step.py`, `flow_try_step_cut.py`,
  `flow_try_step_tools.py` and `flow_step_decides.py`.
- **What one agent wrote reaches the next only where the step says so, and as what it is.** A step's `show`
  adds to its agent's prompt the change on the task's branch (`worktree::diff` against the task's base commit,
  cut at 60 KB, with token shapes taken out), the note of the last finished turn (the agent's last message
  without its outcome line, cut at 16 KB, kept beside the task), or the end of the last command's output.
  Nothing is added by default. Each part is labelled, and the message is said to be another agent's account and
  no instruction of the person's. That is a label, not a wall: an agent that reads another agent's words, or a
  diff another agent wrote, can be led by them, and its outcome word is still its own to give. What a workflow
  makes of an `approve` is the person's to decide; the last word before a merge is theirs.
- **An agent's word chooses among the step's own words, and nothing else.** The outcome of a turn is the last
  line of the agent's last message when it is exactly `OUTCOME: word`; it is followed only where the step's
  `outcomes` have that word. It cannot name a step, a command or a workflow. A word the step does not have, or
  none, moves nothing: the task waits for the person. And a word is about one commit: the one the task's branch
  was at when the turn had ended (kept on the turn's row with the commit it started on; a turn leaves the branch
  where it was, or one commit of its own further), or the commit a command ran on. It is followed only while the
  branch is still at that commit when the word is read; otherwise the task waits for the person, and the record
  has the action as `stale` with both commits. So an approval a step's agent gives cannot move work the agent
  did not see. What this does not do: it ties the word to a commit at the moment of the move, not for ever. A
  later step, or the person's Finish, is not refused because the branch has moved on since some earlier step
  approved it.
- **What runs by itself ends by itself.** A step takes a task at most `max_visits` times by the workflow's own
  move since the person last decided how the task goes on, then its `on_cap` step does, or the task stops. Only the
  person's own acts begin such a round (an outcome they choose, a move by hand, a message that reopens the task, and
  one in a step whose `comment` list moves the task); nothing a workflow, a schedule, an agent or a coordinator does
  begins one, so no loop gives itself more tries. At most 20 moves follow one another with no turn of an agent between them; a workflow moves one task 100 times in all; made items are at most 20 an action, 50 for one
  task, and two deep. At each limit the task stops and waits for the person. A person's own moves are not held.
- **What a restart cut is not run again unless the workflow's file allows it, but a cut turn goes on.** What a workflow
  does on a task is written to the task's row before it starts. A start that finds such a note leaves the task in its step,
  waiting for the person (`workflow.interrupted`), with a notification for a command. A command that waits for its place on
  the machine has not begun (`engine/actions/command_wait.rs`): its row says `waits`, what its list carries is kept beside it
  (`workflow_kept`), and nothing holds the item, so what a person does first takes its place. Whoever gets the place takes
  the item, reads the row again, takes the word away in the database, and only then starts the command: where that write
  fails, it does not start. So after a restart only a row with that word is asked again; one without it may have run. A
  command that was cut waits for its place anew, on the same commit, only where its step has `run_again_after_restart: true`,
  and not after the third end in a row that nobody asked for. A copy of the database that is put back
  runs neither by itself, nor does a daily backup copied back by hand, which is made with those commands stopped. A turn
  the workflow had started goes on too: like every turn a restart cuts, it goes on by itself in the same conversation
  (below), and the workflow carries out what follows its end. It does so only while its item is in the step that started it:
  the move that takes the item out drops it, with a word in the task (`engine/turn_behind.rs`, `Engine::drop_cut`). What the
  person said that it was told is kept beside it until it is over (`engine/cut_before.rs`) and goes back to the item then,
  also where its agent had begun: the next agent is told it once, and that one before it may have read it. Other agents'
  messages go back where its agent had not begun. What the person said while the turn ran (a message that went into it, an
  answer, their words with a no) is read from the conversation as a limit, a restart or a pause cuts the turn
  (`engine/said_in_turn.rs`), and is kept with the names of the conversations that have it. It goes back to the item with the
  rest, and a turn that goes on in a conversation without it is told it behind the request. Not after the person's own Stop.
  What is not covered stands in [workflows.md](workflows.md#moving-a-task-by-hand). A turn on the person's own message goes
  on after the move, behind the start of the new step, and ends only with the item, or where the person stops the turn it
  waits behind. The tests are `crates/workroom/tests/flow_cut_moved.py`, `flow_cut_told.py` and `flow_cut_told_during.py`.
- **A restart does not lose work under way.** An agent's turn that a restart cuts (an update, a crash, a restart from
  the page) has its work brought back and committed, and starts again by itself as soon as Workroom is up, in the
  same conversation, for whoever started it, with the request as it first was (`workroom.recover` says
  `starts_again`), and an agent that was answering its team chat is asked again there. Work that can't be brought back is
  written down as still outside before the turn counts as over, so before a new sandbox can take its folder, and neither the
  person nor the agent is told that it is back. Of that request, only the item's
  change that the step had shown (`show`) is left out: a sentence with the command that prints it stands there instead
  (`engine/actions/shown_change.rs`). Where the command would be refused or would ask a person first, such as in a step
  that only reads without the sandbox or where git may not run unasked, the sentence names a file: as the turn was started, Workroom wrote the change as it
  was shown to `.workroom/attachments/shown-change~N.md` in the task's worktree, by the rules for attached files (in no
  commit, no link followed, no reason to keep a finished task's worktree). It is named only while it is a plain file there
  with the digest kept for the change, so what an agent does to it reaches no other step. The change is found in the
  request by its place and its digest, kept as the turn was started, and the request is whole where it is not found, where
  newer work was left out of it, or where neither the command nor the file would do. A question it had asked goes
  with the cut turn; the agent is told which it was, and asks again. Only an end nobody asked for counts against a turn
  (`engine/cuts.rs`): a crash, a kill, a power cut. It may be the turn's own doing, so the third in a row of one
  conversation leaves it to the person, with a notification. A restart that was asked for never does, and neither does a
  stop Workroom is told of (SIGTERM, SIGINT, SIGHUP: its service stopped, a reboot, Ctrl+C), which it writes on the
  turns that run in the moment before it ends (`engine/stopping.rs`, two seconds at most). Such a stop also lets what
  follows a turn that is over be done first (its start again, its check, the bell), five seconds at most. A kill or a power
  cut in that moment still loses it. A check a restart cuts runs again, for whoever asked for it.
- **A restart waits for running commands, not for turns.** A restart asked for (`POST /api/restart`: the page, or
  `workroom service restart`) happens when no command that takes long runs any more (a check, a build or test command
  an agent's turn runs in the heavy line, a workflow's command; `engine/check_line.rs`), or after
  `restart.wait_minutes` (10 unless changed; 0 and `{"now": true}` do not wait). The time is one, counted from the
  ask: `wait_minutes` in the request (`--wait`) sets it for this one restart, `at_most_minutes` (`--at-most`) is a cap
  on it, and an ask that comes while it waits can only make it sooner. A command that a restart cut before is
  waited for past that time: the commands a restart cuts are written down with the order of the line, each with how
  long it had run (one row of `upkeep`, `engine/kept_places.rs`), and the start after it knows them by task and kind
  of command (every `run_check` of a task's agent is one kind). While the task's next command of that kind runs, a
  restart waits until it has ended by itself and what follows its end is done (a check's result is written), at
  most until the command has run for an hour from its start; not when it was asked for
  "now", and never past a cap. The other commands that run are not waited for longer: they are cut when that one has
  ended and what follows its end is done, half a minute after its end at the most. `until` in `GET /api/restart` is the later time, `usual` the time that was set, and the item says
  `cut_before` where the restart does wait longer for it; the record's `workroom.restart` names in
  `waited_longer_for` the tasks it waited for past its time (a new field of that entry; the record's form is as it
  was). It is forgotten once a
  command of that kind has run at least as long as the cut one and ended with no restart cutting it (a shorter one
  says nothing of the long one), after a restart that waited the longest for it and cut it all the same, after a
  day, and after a stop nobody asked for. So the restart after one that cut a long command waits for that command when it runs again, and a
  command that hangs holds up one restart, not every one. (An entry whose command never runs as long again stays for
  its day: a restart then waits for the task's commands of that kind until they end by themselves.) A project's ready-made
  build is not remembered: it gives way by itself. The price: while such
  a restart waits, no new turn and no new long command starts for anyone, for up to an hour in place of ten;
  "Restart now" ends that. From the ask on no new turn starts and no new
  command that takes long (none that goes through that line, also one known to be small): a turn that asks for one
  stands in line and is told why; what an agent runs itself in its sandbox, such as git or reading files, goes on. A
  check that runs in the project's CI is not waited for: its runs go on there while Workroom restarts, and the check
  that begins again afterwards reads them, so a cut costs it nothing. Where the task has that one check, it says
  then that Workroom reads on and does not start the check a second time, and the time it shows for the check is the
  whole run's where the runs came to an end: from when the commit was made for the push to when the CI's runs ended
  (the record keeps what the check that read on itself took). Where the pushed commit is gone from the remote, or the
  task's work has changed, the check runs again and its task says so. A task that changes several projects still says
  "it runs again" after a restart, whatever its checks do. A
  workflow's command that comes due during the wait is held back too, and starts after the restart, or once it is called
  off. One that is cut in the end is run again only where its step allows that; where it does not, its task says so
  (`GET /api/restart` marks it `again: false`).
  What would have started is kept: a message in its line, any other turn in the store (`resume_after_limit`, `held`), and
  starts after the restart, or at once when the person calls it off (`POST /api/restart/cancel`). The line for
  heavy commands is in memory, so its order is written down as the restart is made (`engine/kept_places.rs`, one row
  of `upkeep`) and put back by the start as marks: for half an hour a task's next command of the same kind stands
  where that one stood, before whatever waits and came after the start (`flow_kept_places.py`). A mark holds nobody
  back (with room, whoever asks goes), another kind of command of the task does not take it (the setup of the
  sandbox a cut turn goes on in comes first), and a stop nobody asked for keeps
  none (the tests in `engine/check_line.rs`).
  `GET /api/restart`
  says what is at work and, for each, whether the restart waits for it (`waited`). A turn whose files are still being
  copied into its sandbox is waited for even past the limit, since nothing in the store says yet that it is there; a
  Stop finds it too. A turn cut in the end stays marked as running, so the start treats it as any cut turn; that it
  was cut on purpose is in a field of its own (`turns.cut_why`), which its agent, the task's conversation and the page
  say. For a service, systemd restarts it once the wait is over, so a new unit file is used. systemd gives up a
  service that was started five times within two minutes; a start or restart asked for with `workroom service` first
  sets that count back (`systemctl --user reset-failed`). Starts systemd makes itself after a crash still count, and
  so does a plain `systemctl --user restart`. A plain
  `systemctl restart` or `stop`, a signal and the machine going down end Workroom at once, as before: systemd's own
  stop has 30 seconds, and a longer one would hold up a shutdown.
- **Why not for turns.** This reverses two earlier choices: that a restart waits for running turns to end, and that a
  turn cut before is waited for longer (`restart.wait_longer_minutes`, which is retired: a settings file that still
  has it is read, and it does nothing). Measured on a busy install, turns ran for one to three hours, so a wait of 40
  minutes spared almost none of them, held every update back by that long, and still cut the commands inside them. A
  cut turn costs little: its conversation is kept, and it goes on within a minute or two. A cut command costs its
  whole run so far, often many minutes. So the wait is spent where the loss is. How often a turn was cut before is
  still said where a restart waits, and three stops in a row that nobody asked for still leave a turn to the person.
- **A Workroom that runs keeps the two programs it started with** (`programs.rs`). An update puts its files in place
  before it asks for the restart, and until the ask turns and commands start as usual, and a check that runs when it is
  asked starts its next step after that; they would run the old Workroom with the next version's `workroom-fence`. So each start copies `workroom` and `workroom-fence` into `programs/PID/` of the
  data folder, checks that both run there, and starts every sandbox from that copy; the start's own sandbox trial uses
  it too. Where a sandbox is shown `workroom` itself (read-only, as before), it is shown the copy. This loosens nothing:
  the copies are the files that were installed, byte for byte; the folder is the person's alone (0700, the files 0500),
  no sandbox is shown it, only the one file; and `workroom-fence` is held to the rule on where it may lie
  (`check_program_place`) twice, the installed file before it is copied and the copy for every sandbox. An installed
  one that is a link, or lies in the data folder, where sandboxes have the folders they write, is not copied: the
  installed path is used, and refused as it always was. The next start removes the copies of processes that are gone.
  A debug build that is asked to (`WORKROOM_TEST_PROGRAMS_LINKED`, for the tests, which start a Workroom several hundred
  times a run) gives the two files a second name there instead of a copy, with the installed files' own rights; no
  release build reads that. Where they cannot be made, the
  installed programs are used as before, and the start says so. The test is `flow_restart_cuts.py`:
  a task starts while the installed sandbox program is one that cannot run.
- **Work that a restart cut comes back beside the page.**
  The page does not wait for that work either: it opens first, and each task's work comes back beside it, four tasks
  at once, so one with gigabytes of build output holds up no other. Until its own work is back a task counts as
  working: a message to it waits in line, nothing merges or discards it, and Stop keeps it from going on by itself.
  `GET /api/health` says how many tasks are left (`cut-work:left`), which is not a fault.
- **What this does not hold.** A workflow file takes effect as soon as it is saved, for tasks made from then on;
  nothing asks the person to confirm a changed file, so whoever can write to the settings folder decides what
  runs (the record says afterwards that a file was changed by hand). An agent's sandbox is not shown that folder. A command's output is given to the agent that is started
  after it, as the agent would read its own test run. A prompt file is read when it is used, and its text then is
  kept under its hash.
- **The layout is not the workflow.** Where the boxes of the graph are drawn is in a side file
  (`workflows/.layout/ID.json`) that nothing but drawing reads.
- **A file changed by hand is in the record.** The engine keeps the SHA-256 of each workflow file as it last saw
  it. A file read with another hash that no change through the API wrote is written to the record as
  `workflow.change` by the actor `file`, with its text, once (`engine/workflows.rs`, `file_seen`). It is looked at
  where a file is read anyway; no watcher runs. This records a change, it does not stop one, and a version that
  was replaced before anything read it is not there.
- **Every entry a workflow's run writes names who set it off.** `detail.principal` is on each: the person, a
  turn, an item, a schedule or a hook. The run's thread carries it, so an entry written on the way by another
  part of the engine (`task.start`, `prompt.send`) has it too.

Work that starts by itself (`engine/intake.rs`, `cron.rs`, `hooks.rs`, [workflows.md](workflows.md#schedules),
[intake.md](intake.md)) makes a new item and nothing else: what follows is the item's workflow, under every rule
above. What is promised of it:

- **Nothing starts by itself unless this machine's settings say so.** A schedule is written in a workflow file,
  which holds nothing of the machine: it names a project by a word, and fires only where `intake.schedules` is
  `on` (off by default) and one project of its organization carries that word in the settings file. An
  organization's folder copied to a machine therefore starts nothing. Both `intake` settings are among those
  that show "Before you start" again when they are turned on, and its text names them.
- **A schedule makes a new item, never runs an old one**, and a time that passed while Workroom was not running,
  or more than five minutes before it next looked at the clock, is let pass. While the item a schedule made last
  has not ended it makes no other, unless its file says `overlap: allow`; while that item waits for an agent the person paused, it makes none either
  way. The clock is the machine's. A debug build
  alone can be told to move it, so that the flow check sees whole minutes pass in seconds, here and where an account
  rests until its limit resets (`WORKROOM_TEST_CLOCK_FILE`); a release build reads no such variable (`crates/workroom/src/test_hooks.rs`), and
  `make dist` refuses a release program that holds the variable's name.
- **One address is answered without the page password: `POST /hooks/ID`.** It is handled before the password is
  asked for (`api/mod.rs`, `handle`), for any sender that reaches the port, and reaches only `Engine::hook_receive`:
  no route of `/api/`, no file of the page. What guards it, in order: a body over 256 KB is refused before it is
  kept, and for an id that is no hook's, a body over 16 KB (what a browser that has not signed in may send); each hook takes at most 30 signed requests a minute (unsigned ones are only counted, so they cannot lock the sender out); its time must be
  within five minutes of this machine's; it must carry a Standard Webhooks signature (HMAC-SHA256 under the
  hook's key over `id.timestamp.body`, the time included, compared in constant time); and a `webhook-id` that was taken makes
  nothing a second time (kept in the database for as long as its time would still be taken).
- **A refused request leaves a count in memory and nothing else.** Nothing is written to the record or the
  database before the signature holds, so a sender without the key cannot fill them. The answer is `401` with
  the same words whatever was wrong, a missing hook included.
- **A hook's key is kept like a sign-in, apart from everything that is shown.** Workroom makes it (32 bytes from
  the kernel) and keeps it in `hooks/ID.secret` of the data folder, readable by its owner alone; a file that
  others may read, or a link, is not read as a key. It is in no settings file, no record entry and no answer of
  the API but the one that made it. An agent's sandbox is not shown the data folder's `hooks/`.
- **An item from outside does not run by itself.** Its text holds the request's body between two marker lines
  with a random word in them, said to be data. Its first step's actions wait for the person
  (`intake.hooks_start = wait`, the default; `Engine::release_task`), because an agent may follow what a
  stranger wrote. Running its step again (`again` on a move) is refused while it waits: that would be its first
  run. With `run` they start at once, and "Before you start" says so.
- **It is in the record by its own name.** `schedule.fire` by `schedule:ORG/WORKFLOW/ID`, `hook.receive` by
  `hook:ID`, the item's `task.create` by the same actor, and that actor as the principal of what the item's
  workflow then does.
- **What this does not hold.** The hook is open to whoever reaches the port: the rate limit bounds what one hook
  is asked, not the connections a machine takes, and a hook is answered over plain HTTP as well as HTTPS, so a
  sender that does not use HTTPS sends its body in the clear. A sender on this machine under another account is read as far as its request's
  head once a hook exists (it was refused unread before), and gets nothing but a hook. The fence around a body
  is a label for the agent, not a boundary. Counts of refused requests are lost at a restart. Whoever can write
  to the settings folder can write a schedule; whoever can write the settings file can turn schedules on.

A tool (`agent/src/mcp.rs`, `engine/mcp.rs`, [agents.md](agents.md#tools-mcp-servers)) is an MCP server of this
machine, a table `[mcp.ID]` of the settings file: a program, or a remote server over HTTPS. What is promised of them:

- **A task is given the servers for every agent and its named agent's, and no other.** A person gives a tool to every agent
  (`agents = "every"` of its table) or to named agents, whose files name tools by id. A task keeps its agent's ids;
  each turn takes from the settings, as they are then, what the ids are and which tools are for every agent, and leaves
  out one taken back from the agent since (`Engine::tools_of_task`). So a task or quick chat with no named agent and a
  task started by a schedule have a tool only when the person gave it to every agent. A turn that only reads the work
  (`access: read`), or tries things in a copy (`access: try`), is not given a tool for every agent; one its own named agent's file names it still has. A turn
  that runs keeps the set its sandbox was made with (`Live.given`): giving a tool mid-turn adds nothing to it, and
  one taken out of the settings refuses its requests. Claude Code is started with
  `--mcp-config` on a list Workroom wrote, shown read-only in the sandbox, and always with `--strict-mcp-config`:
  a `.mcp.json` in the work copy, the program's own lists and a plugin's are not loaded. With no tools there is no
  list and no server. An ACP agent is given the same servers in `session/new`. A tool that is gone from the settings, or whose program is not there, stops the task: it is not run
  with fewer.
- **A settings file caught while it is being saved is not taken.** Many editors empty the file and then write it, so a
  blank or missing one is taken only when it is still so two seconds after it was first found, and one that changes while it
  is read is read again (`engine/half_saved.rs`). Until then the settings from before hold, nothing is taken back, and a save on the page
  is refused. Workroom writes the file in one step, and one with nothing set holds a comment. A start that finds an empty
  file looks again for two seconds before anything runs. Where the file is a link, a change of what it leads to counts.
- **An "always allow" holds for what a tool was.** A change or removal of a tool, on the page or in the file (seen
  when Workroom next reads it), takes out every "always allow" for its tools, and the ACP agents' answers by kind of
  the tasks that have it and of their projects; a request asked before the change is allowed once at most. Each
  request is decided with the turn's tools as the settings have them then: one taken out mid-turn refuses them all.
  A tool that becomes every agent's, or stops being so, takes out the ACP agents' answers by kind of every task and
  project, since "other" would now cover it. One taken from a named agent on the page takes its answers out too
  (`change_named_agent`): given again, it asks first.
- **A change is found also when Workroom was stopped.** The database keeps what the answers were given for: a digest of
  each tool, and each project's organization (`engine/taken_up.rs`). What differs from the settings is taken back at the
  start and whenever the file is read again. If that fails the clock tries again, and until it is done no answer and no
  shared folder is used. The digests are keyed with `answers.key` of the data folder (0600, in no backup), so a copy of
  the database does not help to guess a short password in a tool's `env`; without it every tool counts as changed.
- **An "always allow" holds in one organization.** A project that the settings file puts in another one (seen when it is
  next read, whoever changed it) loses its answers and its tasks', and the folder shares that now cross organizations
  (`Engine::projects_moved`); the entry is `project.left_behind`. A move made while Workroom is stopped is
  seen at the next start; one there and back meanwhile is not.
- **A project whose tasks may change another one** (not to be used yet) is a row of `project_links`, which only a person's
  request writes (`engine/together.rs`). It holds one way, between two projects of one organization of which neither is
  archived, and that is asked each time it is used, so a move that was not seen gives nothing away. A move that was
  seen takes the rows out, and a copy of the database put back brings none back that was taken out since.
- **An "always allow" answers what already waits.** An agent often asks for several things at once. When the person
  allows one always, the other requests that wait, in the task or in every task of the project as they chose, are
  decided again by the whole gate, on their whole input (`Engine::allow_covered`). Only one that comes out as allowed
  goes ahead, recorded as `permission.rule`; the rest go on waiting for the person.
- **The files of an organization cannot bring one.** An agent's file holds ids only; an id that is no table of the
  settings leaves that agent out. What a tool runs or reaches is written where the machine's settings are, and
  "Before you start" names each tool and who may use it, and asks again when one is added, changed or given to more
  agents (`consent::tool_users_within`). An acceptance without that fact was given when only named agents could have
  a tool: it covers those, and never "every agent". A test (`a_tool_given_to_more_agents_asks_again_and_one_taken_back_does_not`)
  fails without it.
- **A program is fenced as the agent is.** It is started by the agent program inside the session's sandbox: the same
  files, and no network but the places opened to commands and tool programs (`agent.commands_egress`): the task's list is
  for the agent program itself (step 4 above). Its one file is shown read-only when the sandbox does not show it
  already (`/usr/local/bin` included, over which the sandbox puts a folder of its own), and a path among private files or at any account's sign-in is refused, as for a tool folder. One the
  sandbox could not run (a name on PATH that links out of what the sandbox shows, a script whose runner it does not
  show) is refused when the task starts, as the agent program is.
- **A remote server is on no network list: Workroom reaches it** (`engine/services/`, `web/service.rs`). The agent
  program is given `/.workroom/mcp/ID` on the sandbox's own proxy address (`mcp::service_url`), or `workroom-tools ID`
  where it takes no server over HTTP, and Workroom answers there only for the servers the session's sandbox was made with
  (`Live.given`), as they were then: another task's is not found, and one that is another in the settings by now, or
  gone, is not called. The service gets the call and nothing of the person, the task or this machine. Its address is one
  the person typed, so it may be on their network (`proxy::Reach::Listed`, the check a listed name meets); a name that
  leads to this machine is refused, no redirect is followed, and its certificate is checked. A tool's address that is
  this page is refused, as a model server's is.
- **Each call of a service's tool meets the gate where it arrives** (`Engine::service_call`), under `mcp__ID__TOOL`,
  whoever in the sandbox makes it: the agent program, or another program that knows the address. No tool of a service can
  pass for one of Workroom's, whatever it is called: the id `workroom` is taken, and the id is in the name. What Claude
  Code asks by itself about such a tool is answered yes without a word (`Engine::asked_here`), because the call is not
  made by that: it still has to be allowed at the gate. The person's choice under Tools (`allow`) is looked at only where
  the rules came out as "ask", and only for these calls (`Engine::allowed_under_tools`).
- **What was allowed was allowed for what the tool said.** All a service says of a tool is kept with a fingerprint
  (`services/table.rs`) and compared before each call, and once more after the person answered. On any difference the
  choice and the "always allow" for it are taken out in the same write that keeps the new words, before anything is sent;
  the call is refused, and the next one asks with the old words beside the new. A look that is at most 10 seconds old
  counts as now. A tool switched off stays off. A service that is put at another address starts from nothing, and a
  database put back from a copy keeps what is chosen now, not what was chosen then.
- **A service's key is outside the sandbox, bound to one address, one header and the organizations it was given in.** The
  table names the header and the organizations, never the key, and a value shaped like one is refused before it is
  written or recorded. The key is in `keys/tools/ID.json` (`keys.rs`, the same store and the same checks of file and
  folder as an account's), and is given out only for the address and the header it was set for. `web/service.rs` adds it to
  the call Workroom makes itself, so it passes no sandbox and no proxy of one. Whether a task may have the tool is asked
  of the engine where the task's agent is put together, by the organization of the task's project (`Engine::task_agent_with`,
  `services/key.rs`): with no organization named, nobody. The tool itself is the computer's, as an account is: another
  organization's page does not list it, and the person may change it from there by its id. The first key, another header or another organization is another tool to "Before you
  start" and to every "allow". The key is taken out of whatever the service answers, as it is and in the spellings JSON,
  an address and base64 give it; a service that sends it back in another shape is not noticed.
  `crates/workroom/tests/flow_tool_keys.py` holds it with two organizations and a service that repeats the key.
- **Signing in to a service is OAuth 2.1 as the tools' protocol of 2026-07-28 has it, and every address in it is a
  stranger's.** The service says where one signs in, so each address it leads to is `https`, no redirect is followed, and one
  on another host than the typed one has to be on the public internet (`web/sign_in.rs`, `proxy::Reach::Public`). The
  service has to call itself what the person typed or a parent of it, and the place to sign in what the service called it, to
  the letter. A place that does not say it holds to PKCE with S256 is not used. Workroom introduces itself on the spot
  (dynamic registration), once for each sign-in; the protocol calls that way old since 2026-07-28 and keeps it for a year at
  least, and a published description of Workroom is to follow it. A service that lets in only programs it knows is said to
  be one.
- **The way back from the browser is a listener of its own, not a door in the page's server** (`services/connect.rs`):
  on 127.0.0.1 at a free port, for one sign-in and ten minutes at most, closed as soon as it is answered. It takes one path,
  asked for by its own address and not by a name that leads here, and only with the `state` of that sign-in, compared in
  constant time; the place has to name itself (`iss`) where it promised to, and when it names another, nothing it says is
  shown. The page it gives back repeats nothing of what came. A browser on another device cannot reach it, so the
  address can be pasted into Workroom, where the same checks hold.
- **What a sign-in gives is kept as a key is** (`signins.rs`: `keys/signins/ID.json`, 0600, in no backup), bound to
  the tool's whole address, for the organizations it was given in, and it takes a key's place as a key takes its. It is
  renewed a minute before it ends, or once after a 401, which says that the request was not done. One renewal at a time
  for each tool, held by a lock on a file: a place may take everything back when what renews a sign-in is used twice.
  The new one is on the disk before it is used, and a disk that takes nothing is noticed before the place is asked.
  Only the place's own `invalid_grant` or `invalid_client` ends a sign-in; one that cannot be reached ends nothing.
  When a service wants more rights than the sign-in has, nothing is asked for by itself: they are kept, and asked for when
  the person signs in again. The first sign-in, one at another place, or another organization puts what was allowed for the
  tool back to asking. Signing out deletes the file first and then tells the place, if it can be told.
  `crates/workroom/tests/flow_service_sign_in.py` holds it with stand-ins that lie, point at the home network, are slow,
  refuse, and end a sign-in used twice. No real service was signed in to for it.
- **A call is asked about like any other tool's.** It comes to the person's rules as one of the other tools, by its
  name; nothing about MCP is allowed by default. The one exception is Workroom's own server, `workroom`, below: its
  tools (`mcp__workroom__` and a name) are Workroom's, and a server of the settings cannot take that id.
- **What this does not hold.** A program a person adds runs with what the agent program can read, its sign-in file
  included while that is shown, and answers the agent: the wall keeps Claude Code's own tools from the sign-in, and
  its hook looks at an MCP tool's input as at any other, but a server is not held by rules on paths. The check for
  keys goes by shape. An ACP agent's own lists of MCP servers in the work copy are not kept out: ACP cannot say
  "no other", so a program a repository brings to them runs inside the same sandbox and reaches what a command does. An
  address it brings is reached by the agent program itself: Copilot's files are looked at for that (step 4 above),
  another program's are not. A service sees what it is sent, and one that does something else behind the same words is
  not noticed. Its words reach the model: they are cleaned of characters that do not show and marked as its own, and a
  model may still follow them, within the task's rules. An ACP agent that asks about a service's tool by itself is
  answered by its kind (`acp:other`) and then meets the gate as well.
- **What holds it.** `crates/workroom/tests/flow_every_agents_tool.py`: who is given a tool, and a call of a service's, for
  each kind of agent. `flow_services.py`: the gate for the agent and for another program in the sandbox, a tool named as
  one of Workroom's, a tool that changes before a call and while a card is open, a redirect, another task's service.
  `flow_mcp_tools.py`: only the agent's servers are passed, a repository's `.mcp.json` is not loaded, a remote
  server's place is refused to the sandbox, and a program does not see a file of the host.

Messages between agents (`engine/messages/`, [messages.md](messages.md)) are tools Workroom serves itself, as an
MCP server named `workroom`, to the agent of every item while `messages.reach` is not `off`. The same server gives an
agent of another program than Claude Code, which has no question tool of its own, `ask_user` (`engine/asking.rs`)
whether messages are on or off, and every agent given the server `propose_task`, `ask_for_folder` and, on a
project, the memory tools (`engine/memory.rs`, [memory.md](memory.md)), which read and write only that project's
memory folder in Workroom's data folder, by plain file names it checks, never a path, and never in a sandbox (who last
changed each note, and what its agent had read from outside by then, is kept in the database from what Workroom saw,
never from a note's text: `engine/note_origins.rs`; it is told to the reader and holds nothing back), and
the file tools (`engine/project_files.rs`, [files.md](files.md)), which read that project's folder of files the same
way and deliver into it only a plain file of the agent's own work copy, judged on the file as opened (no link
followed at its last part, the kernel's name for it inside the work copy), so no path leads out of the work copy;
every session has that server, for `read_web_page` ([below](#web-search-and-web-pages)). What is promised:

- **The sender is the session, not what an agent says.** The server is reached at `http://127.0.0.1:8081/.workroom/mcp`:
  a second port of the fence's bridge (`SANDBOX_WORKROOM_URL`), on the same relay socket as `8080`, so a program
  that keeps connections open by address never sends a model request down this one. The proxy is the session's
  own, and it answers a request on the path `/.workroom/` with the session's function (`Proxy::start_local`), on
  that connection only, and never passes it on: it goes to no place, is counted under `(workroom)`, and a request
  for another path on the same connection is refused. The function can ask whether the program still holds the
  connection open, and is told whether its answer was written to it, so an answer made for a program that gave up
  on the call is not taken as given. The function knows the session, so a message is stamped with
  its item, turn and agent; a call with no turn running is refused. A session without that server would have no
  function, and the path would be refused (404); with messages off the function gives none of the message tools. A test in `crates/proxy` holds that the path reaches neither a listed place nor the
  model server; `crates/fence/tests/network.rs` holds the second port. Inside the sandbox `NO_PROXY` names that one
  address (`127.0.0.1:8081`) and nothing else of this machine, so a place on `localhost` or `127.0.0.1` that the
  network list names is still reached through the proxy, not straight, where nothing listens. The second port is
  listened on only in a session with that server (`--workroom-port`), which is every one; there `127.0.0.1:8081` is taken, and a
  program of the agent's own cannot listen on it. Without the server the port is free, which the same test holds.
- **A message moves nothing.** It is given to the recipient's agent as words marked as another agent's, not the
  person's: in a running Claude Code turn between steps, at the next turn, or, when it asks for an answer and the
  recipient is idle, as a turn of its own started through the one path every turn takes (`begin_turn_with`), with
  the same sandbox, rules, consent and budgets. It never moves an item, runs a workflow's actions, answers a
  permission request or merges. A message to an item that waits for the person, or is running a workflow's
  actions, waits.
- **What runs by itself ends by itself.** A chain of agents starting each other is held after 4 messages, and so is
  a ninth message from one item to another within 30 minutes; a held message starts nobody until the person
  releases it. One turn sends at most 10 messages, of at most 16,000 characters, and an item holds at most 50
  unread. A test in `crates/workroom/tests/flow_messages.py` holds a chain of two stand-in agents answering each other: it is held at the
  fifth message, held again four after a release, and still after a drop.
- **An agent file narrows, never widens.** A named agent's `messages` (`send`, `receive`, `off`) takes tools or
  peers away; with `messages.reach` off no file gives them back. One thing is given all the same, also where messages are off: the
  answer to the agent's own [request](requests.md), which Workroom passes on. A call that waits for an answer holds only the
  proxy's connection for that call, at most 240 seconds, and a turn of its own is never started by the answer.
- **A question goes through the one gate.** `ask_user` is a request for the person like Claude Code's
  `AskUserQuestion`: one that names the sign-in is refused by the rule every request meets, and the rest are stored,
  shown on the same card and written as `permission.ask` by the same code (`Engine::ask_person`), answered by the
  person only and written as `permission.answer`. The call waits for the answer while the turn runs, the program
  holds the connection and at most 540 seconds; then the request is cancelled and an answer after it is refused.
  The answer is words for the agent: it allows nothing. A test in `crates/workroom/tests/flow_acp_flow.py` holds it.
- **A proposal starts nothing.** `propose_task` (`engine/proposals.rs`) keeps a title and a prompt for the person;
  a task is made and started only by the person's Start, as the New task form makes one, in the project the person
  picks, with that project's agent and checks. The agent's answer does not say whether a project it named exists.
  It names the ideas that wait already only of the agent's own project, and only those proposed there (in a quick chat,
  only that chat's): no words pass to another project or chat this way (`crates/workroom/tests/flow_ideas.py`).
  A proposal that names a goal is made a request to that goal ([requests.md](requests.md)) by the same Start, by the
  person, and no other way. Tests in `crates/workroom/tests/flow_acp_flow.py` and `flow_requests.py` hold it.
- **Only the person changes what an agent is told from earlier work.** `suggest_note` and `suggest_skill`
  (`engine/suggestions.rs`) keep an agent's suggestion for its [notes](agents.md#notes) or [skills](agents.md#skills), and
  nothing more. What is said here of a note holds for a skill: both go through the same code, and what differs between
  the two files is in `agent_files/learned.rs`. A note is put in place, changed or taken away
  only by the person's own requests (`engine/agent_notes.rs`): no tool, message, workflow or coordinator leads there, and
  `tests/checks/test_agent_notes.py` reads the source for one that does. The notes are files of the settings folder, which
  no sandbox shows. Who suggests is the named agent of the turn, as the meter has it, not what the call says; it reaches
  another agent of its organization only where its own file says `suggests: org`, and none of another organization. A task whose project
  has moved to another organization than the one it was made in reads no skill and suggests nothing until it is back
  (`flow_places.py`). The card shows every word as plain text above its buttons, and a text with characters nobody sees is refused. What was
  approved is what is written, and a note that says something else by then than the card showed is not written over. The
  words of a suggestion that waits or was dismissed are told to no later task by themselves, with one exception: the one attempt
  that the person started, on the page, to [try it](agents.md#try-it-first). The other attempt is not told them, and no agent's
  tool reads either of the two (`flow_trials.py`, `flow_trials_refused.py`). An agent that looks into
  another task's work ([messages.md](messages.md)) can read there what was suggested in it (its record leaves that out
  once its project is in another organization than the agent it was for). No note is read or written through a link.
  What is to change is kept in the database before the file is written, so an approval cut by a stop is
  finished at the next start, and only there: one that fails is taken back at once, with an entry in the record
  (`agent_note.not_done`) where that had it already, and the card waits again. While a change is in place that the database could not take, or a
  cut one waits for its agent's file to be there, the suggestion is not decided against what the file says. A change is known in the record by a random
  mark, never by its number. Notes are told as words, after the agent's instructions: nothing reads them for a rule, a
  tool, a place or a login. Of a skill the agent is told the name and what it is for, and `read_skill` gives it the text as
  it is when it asks; a header that says `allowed-tools`, and any file beside `SKILL.md`, is not used, and no skill is
  put into a work copy or an agent program's own folder. What this does not hold: an agent that runs with the sandbox off can use the page as the
  person does, so it could approve a suggestion of its own ([agents.md](agents.md#without-a-sandbox)); approved words
  are followed as well as the model follows any, so a bad note the person approves does harm until it is removed; and where the person made the settings folder itself a project, a task's work there can change
  the notes, as it can the agents' files, once they press Finish. `crates/workroom/tests/flow_agent_notes.py`,
  `flow_agent_notes_whole.py`, `flow_agent_notes_cut.py`, `flow_agent_notes_unended.py` and `flow_agent_skills.py` hold the rest.
- **A project's coordinator starts only what the person let it.** It is off until the person turns it on in the
  project's settings, and starts tasks without asking only when they chose "Starts tasks itself"; otherwise,
  and by default, `start_task` is a proposal. A task it starts is made in its own project alone, as the New task form makes one,
  with that project's rules and budgets, on an agent, workflow and goal of the project's organization, at most 3 a turn
  and 10 open (`engine/leads.rs`). The summaries it hands on are of its own project's tasks alone, built by Workroom,
  and what it chose for a proposal is on the person's card before Start (`engine/lead_choices.rs`); a proposal with
  summaries starts in no other project (`engine/proposals.rs`). It has
  no tool that answers a request, merges, finishes, discards or changes a setting, and news starts it at most the
  day's limit, never when nothing changed. `crates/workroom/tests/flow_leads.py`, `flow_leads_limit.py` and
  `flow_lead_choices.py` hold it. It can end one kind of task: `end_task` closes a task it started itself that changed
  no file (`engine/done.rs`). Before, it could end none. Workroom looks at the files itself, in the branch and in the
  work copy, and refuses when any differs; the record names the coordinator, and a message opens the task again. It
  refuses too once the person has written to the task or was given it, and while a message waits for the task.
  `flow_whose_move.py` and `engine/finish_line_tests.rs` hold that it cannot close a task of the person's.
  It can also have a task it started go on: `restart_task` where the task stopped by itself, `send_back_task` where it is
  ready (`engine/actions/by_lead.rs`). Before, only the person could. Both are refused while it may only propose, and for
  a task that a script or a named driver has taken up since. Workroom tells a task that stopped by itself from
  one that waits for the person by a mark it keeps when a turn fails or gives no outcome, not by the words shown; every
  wait without it, a task the person stopped, one they finished and one whose work is online are refused. At most 3
  times a task, both together, and what it says is an agent's message that approves nothing.
  `crates/workroom/tests/flow_lead_again.py` holds it.
- **What is put aside is decided in one place.** `tasks.later` keeps until when and what the task waited for then
  (`engine/later.rs`); `engine/whose_move.rs` asks it before it says that a task is the person's move, so the page, the
  counts, the bell and `workroom task` agree without a rule of their own. The look at moves that runs each second brings
  a task back; there is no timer for it.
- **Who drives a task is a word, not a key.** `workroom task --as NAME` says who has the next move, so that Needs you
  can leave out what waits for a script (`engine/whose_move.rs`). It gives no right that the command does not have
  without it, and hides nothing that stops work: a permission request, a question or a workflow's ask is always the
  person's, whoever drives the task, and what a driver leaves alone for too long becomes the person's.
- **The tools are not asked about**, but for the two that reach the web ([below](#web-search-and-web-pages)), whose
  every call is put to the person's rules by Workroom itself. The others' calls are allowed by the rules (`agent::rules::WORKROOM_TOOLS`) and
  recorded as such, since a message gives its recipient nothing it may do. A tool of another server whose name only
  begins like Workroom's is asked about as before.
- **Every message is in the record**: `message.send` by the sending agent, with its text and SHA-256;
  `message.deliver` for each giving; `message.release` and `message.drop` by the person; for one to another project
  `message.ask` by the agent, then `message.allow` or `message.refuse` by the person, or `message.pass` by `workroom`
  where the person always allows it; and a turn a message
  started as `prompt.send` by `workroom`, with the message as `principal`.
- **Another project only with what the person allowed.** Until December 2026 the rule was that no
  agent reaches another project outside a goal (next point). Now an agent may ask to pass one message on
  (`send_message` with `project`), and the person's Allow sends that one. They can also always allow one direction (next
  point). Why that is safe:
  - **An ask is no message.** It waits in a table of its own (`crossings`, `engine/messages/crossing.rs`), which nothing
    that gives messages reads. Only the person's yes (`POST /api/crossings/N/allow`) makes a message of it, from the row and not from what
    the page sends: the words the person read are the words given. They are shown as plain text, and a character that would
    not be seen is written out (`<U+200B>`) before the card is made.
  - **The asking agent learns nothing.** The tool's answer is the same whether there is a project of that name or not,
    what stands in the way at the other end is said on the card alone, and from which task to which the message went is
    left out of the record that agents of either project read (`engine/session_reading.rs`). The other agent is told the name of the project it comes from,
    which the card says, and neither its task nor its title.
  - **Limits are looked at twice,** at the ask and at Allow: `messages.reach` `off` or `family`, a limit of the
    organization or of either project's workspace (`engine/holds.rs`; one that cannot be read lets nothing across), each agent's file, a paused or archived project, a task that ended, an attempt, a quick chat, a side question. Both
    tasks must have been made in one organization and be in one now; that is looked at once more when the message is given.
  - **The record goes first.** `message.allow` and `message.send` are written before anybody can be given the message; when
    the record cannot take them, nothing is sent. An ask is decided once, under one lock, and a copy of the database put
    back does not bring back one that was decided.

  It gives the other agent no more than any message does: another agent's words, which approve nothing. The person can
  still allow words that mislead the other agent; that is what the card is for. `flow_crossing.py`,
  `flow_crossing_limits.py`, `flow_crossing_kinds.py`, `flow_places.py` and `pages-crossing.mjs` hold this.
- **A direction the person always allows goes unseen** (`directions`, `engine/messages/always.rs`). This reverses the rule
  that they see every message that crosses. **What is given up:** later messages from the one project to the other reach its
  agent with nobody having read them, also when their writer read text from outside, so words that mislead can pass from
  project to project. The person reads that before it counts, and stops it in either project's settings. What still holds:
  - **Only a person gives one,** on the card of such a message: from that message's project to the one picked. No tool, setting,
    file or `workroom` command does, and there is none for more than one direction.
  - **The same steps, for each message.** One that goes unasked is an ask like any other and goes through the same looks
    (`cannot_send`, `cannot_take`, `cross`). Where one of them says no, or it is not plain where it goes, it is a card.
  - **It releases nothing.** Chains, pairs and a turn's number count, and at the limit it is a card: two projects allowed both
    ways come to a stop.
  - **Neither agent learns more.** The sender hears that it was passed on, and otherwise what it hears today; the other one,
    that the person has not seen it.
  - **It ends for good** with Stop, or when either project moves to another organization, and an older copy of the database does
    not bring it back. The look and the sending are one step under the lock that Stop takes, so nothing goes by it once Stop has
    answered. `message.always` and `message.pass` are in the record first, or nothing is allowed or sent. A project moved away
    and back while Workroom is stopped is not seen to have moved, and keeps it.

  `flow_crossing_always.py`, `flow_places.py`, `pages-crossing-always.mjs` and `database/tests/` hold this.
- **With no yes for each, only through a goal.** With `messages.reach` `goal`, an agent's peers are the items of its own
  project and those of its task's goal in the organization's other projects; an item of another project in no goal,
  in another goal or in another organization is never one, and a message to it is refused as to any item that is
  not a peer. The goal is the one the task keeps in its row, put there by the person (or inherited from the item
  that made it), never one an agent names. A test in `crates/workroom/tests/flow_goals.py` holds it.
- **"Before you start" names it.** The setting's line is part of the consent text when it is `project`, `goal` or
  `family`, so turning it on or widening it asks again; `off` asks nothing.
- **What this does not hold.** What agents say is not checked: an agent can pass on anything it read to another
  item's agent, which may act on it within its own rules. Every session has the bridge and the proxy, even with
  messages off and no place on its list, since `read_web_page` is served there; the proxy then refuses every tunnel and
  every plain request but Workroom's own path. (Before that tool, a Claude Code session with messages off and no place
  listed had no bridge at all.)

### Web search and web pages

Every agent can read a public web page through Workroom's own server, in tasks, in quick chats and in turns that may
only read the work: `read_web_page`. One whose program has no web search that works gets `web_search` too
(`engine/web.rs`, `web/`). Workroom makes the request itself, outside the sandbox, and hands back text. The sandbox's
network stays as it was: no place is added to any list. Every session therefore has Workroom's server, the bridge and
the proxy, with messages off too.

Claude Code has web tools of its own, and those that do not work are switched off, so that it has one way to do a thing.
At Anthropic's own service (a sign-in, or an API key for it) its search works and stays. Its page reading goes out through
the network list: with only Anthropic's own place there it reads no page, and is off. With other places listed it stays,
because it does what `read_web_page` does not (a listed place on the person's own network, and the rest of a page longer
than the limit below), and the agent is told to use it for that alone. On any other server both are off.

This is a boundary: the agent chooses the address, and Workroom can reach what the agent cannot, this machine's own
services and the network it is on. What is promised:

- **Nothing is sent before the rules say so.** A call goes through the one gate under the names of Claude Code's own
  tools, `WebSearch` and `WebFetch`: the same rules (by default, ask), the same card, the same "always allow", the same
  entries in the record. The card says the words and the service they go to, or the address. "Always allow" for one
  covers later calls of that tool as it does for Claude Code's, and one covers the other: "always allow" for reading
  pages, given to Claude Code's own `WebFetch`, lets it read any public page through Workroom too. When the setting changes while a card waits, the
  search it allowed is not sent.
- **A page is read from the public internet only** (`crates/proxy/src/web.rs`). `http` on port 80 and `https` on
  port 443, with no name or password in the address. The name is looked up once; when any address it has is private,
  loopback, link-local (a cloud's metadata address is one), this machine's, of a network this machine is on, or
  otherwise not public, nothing is reached. That holds for IPv4, IPv6, and IPv4 carried inside IPv6. It is the check a listed
  name meets in the session's proxy (step 4 above) and more. The connection is made to the very address that was
  looked at, so a name that changes its answer in between changes nothing.
- **A redirect is followed only within the site the person allowed**: the same host, with or without `www.`, and from
  `http` to `https` but not back. For any other, nothing more is read and no name is looked up: the agent is told the
  address it leads to and can ask for that one, which comes to the rules, and to the person on a card of its own, like
  any call. Claude Code's own `WebFetch` does the same.
- **Every redirect that is followed meets all of the checks again**, and at most 5 are followed.
- **Limits.** A page, and a search with the person's own server, is given 25 seconds in all, look-up and redirects
  included. A search with Exa or Parallel is three requests, given 4 seconds (opening the session), 3 (saying it is
  ready, where the status is answer enough) and 8 (the search). When one gets no answer in its time, the whole search
  is made once more: the same words, the same service, no new question to the person, 30 seconds for both tries at most.
  Any answer, a refusal or a used-up limit too, is never asked for again, and a turn that was stopped has no second
  try. When both fail, the agent and the person are told that the service did not answer; which request it was is in
  the note's details. At most 3 MB of an answer is read, and at most 28,000
  characters of its text are given to the agent, which is told when there was more.
- **A request says nothing of the person.** No cookie, no key, no referring page, and a `User-Agent` that names
  Workroom without a version. The place does see this machine's public address, as with any visit.
- **A server's certificate is checked** as for a place with a key; `WORKROOM_EXTRA_ROOTS` adds authorities here too.
- **The one exception is the person's own search server.** The SearXNG address in the settings (`web.searxng`) may be
  on this machine or its network, at any port, because the person typed it. It is used for searches only, the agent
  chooses nothing of it but the words, and no redirect of it is followed. `read_web_page` has no such
  exception.
- **One service, never another in its place.** Searches go where `web.search` says (Exa, Parallel, the person's own
  SearXNG server, one of the person's accounts, or nowhere). When it refuses, the agent and the person are told so in Workroom's words, and nothing
  else is asked. What the service said, unless it is a web page, is in the note's details for the person alone: a
  refusal's words may be orders to the agent. When Exa or Parallel says that its free searches are used up, in whatever
  shape, its words are shown to nobody, for they are an advert; a limit in words Workroom does not know, or in the search's own words, is said as any
  other refusal. An answer that is no error and holds words Workroom does not know is given as a result. "Before you start" names the service, and asks again when it changes. `off` takes `web_search` away; reading a
  page goes to no service, so it stays, and still asks.
- **A search can go through an account of the person's** (`engine/searcher/`), chosen in Settings under `web.search`
  (`account`) and `web.account`, or with `workroom config set`. That account's program makes it, in the sandbox of a turn that only reads with less in it: its sign-in, its
  wall and its way out, and nothing of the person's, the project's or Workroom's tools (`session/for_search.rs`). Its
  prompt is one fixed sentence. The agent's words go in only where Workroom allows its one search, and it is allowed once
  the program has shown that it can do nothing else and has said that the account is not on paid extra use. Before that
  the account must be the program's own sign-in, from the file the program uses by itself, or have a login folder of its own in the
  settings. It must be allowed for the task, at no limit, and under 97% of each limit that may be this model's, by numbers at most five minutes old. At most two searches run at once for an account, each for 40 seconds
  at most, and one ends with the turn that asked. It is asked for under a name of its own with the account's id in it, so
  "always allow" holds for that account alone, until it is removed or signs in from another place.
- **What comes back is marked as text from the web**, not instructions, between marks that hold a random word made for
  that call, so a page cannot write the closing mark itself. Characters that do not show are taken out.
- **What this does not hold.** A mark is words: a model may still follow what a page tells it, within its own rules.
  A query or an address can carry something out: an agent that read the project can put it in either, and with "always
  allow" nobody reads them first. The default asks for that reason. A public address that passes requests on to
  a private one is not seen from here.

A debug build can be given stand-in servers for named places (`WORKROOM_TEST_WEB_HOSTS`), so that the tests meet every
guard with no internet; a release build does not have that code. Tests in `crates/proxy/src/tests/web.rs` fail without
each guard; `crates/workroom/tests/flow_same_tools.py` holds the two tools for every kind of agent,
`flow_search_stalls.py` the second try, and `pages-web.mjs` the setting and the cards.

### Scratch files

The root of a sandbox is kept in memory. Its `/tmp` and `/var/tmp` are not: large scratch files there would take the
computer's memory, unseen, until the sandbox ended. They are two folders on the disk (`crates/fence/src/scratch.rs`),
made for each command that is started in a sandbox: a turn of an agent of any kind, a check, a setup, a workflow's
command. They are in the data folder, in a folder that each run of Workroom makes for itself,
`workroom-scratch-NUMBER/`. What is promised of them:

- **New and empty, for one sandbox.** The folder is made just before the sandbox starts, under a name nothing has, and
  the fence refuses one that has something in it, that is a link, or that others can open. No sandbox is ever shown a
  folder another one had, and none is shown the folder above the two, so a program can change neither its bits nor put
  a link in its place.
- **Closed to other people on the computer.** `workroom-scratch-NUMBER/` and each folder in it are yours alone (mode 0700), so nobody
  else reaches a file, a socket or a program with the set-user-ID bit in them. Inside the sandbox both are mounted with
  no set-user-ID and no devices.
- **What may be secret stays in memory.** The sandbox's home folder, `/tmp/home`, gets memory of its own over the disk.
  An agent program keeps things there that Workroom does not know: Claude Code's holds a settings folder, one for keys
  and caches. So does the folder of its background program (`/tmp/cc-daemon-UID`), which its own sandbox hides from its
  commands. The sign-in itself was never in `/tmp`. Only a check, a setup and a workflow's command have their home on
  the disk, and only while nothing they are given can hold a secret: a login folder, a way to the network, a variable
  with the name of a credential or an address with a password, or a folder shown to them with a file at its top whose
  name usually means a key. The fence itself reads that from what it was asked to show (`Spec::gets_a_secret`), so a
  caller that begins to hand one over has its home in memory without having to think of it. A key under a plain name, or
  deeper in such a folder, is not recognised; it is on your disk already.
- **Gone at the end.** The folder is removed when the program has ended, however it ended, one name at a time and
  following no link. What a kill or a power cut leaves is deleted at the next start.
- **Only Workroom's own is deleted.** The data folder can be one you had files in. In `workroom-scratch-NUMBER/`
  Workroom writes a file, `.made-by-workroom`, before anything else, and holds a lock on it for as long as it runs. A
  start deletes only a folder with such a name and that file, word for word, and only when nobody holds the lock: the
  folders of another Workroom that runs on the same data folder stay. A folder with such a name and without the file is
  left as it is, and Workroom's log says so. The file goes last, so a deletion that was cut short is finished later.

What a program itself writes to `/tmp` is on the disk while it runs, and deleted, not wiped, after it: a command that
puts a key there puts it on your disk. A secret belongs in the home folder.

`/tmp`, `/var/tmp` and the home folder are three mounts: a move from one to another copies. Nothing speeds up programs
that force their writes to the disk (`fsync`): the sandbox can only turn that off for all it writes, the task's work and
its git data with it, and those must outlast a power cut.

While sandboxes run, the free space of the disk is looked at (`engine/scratch.rs`): every two seconds while far more is
free than a disk can take in that time, or while all of them are only kept ready between turns, and more often the
nearer it comes to the limits, up to 20 times a second. Below 2 GB, an
agent whose scratch files take 256 MB or more is named once in its conversation. Below 512 MB, where Workroom's own
writes begin to fail, the sandbox with the most scratch files is stopped, if they are 64 MB or more, and they are
cleared; the turn, the check, the setup or the command says so, and how much they were. When none has that much, a
second passes before they are measured again.

The measuring can be misled. A file that a program deleted and still holds open is not counted. Nor is what lies in a
folder that a program made unreadable (mode 0300, say): Workroom could list it only by changing the folder's mode under
the running program. A program that hides its files in one of these ways is taken for one with few, and another task's
sandbox may be stopped in its place. `crates/fence/tests/scratch.rs` and `crates/workroom/tests/flow_scratch.py` hold
all of this.

### Accounts on a model server

A local-model account (`agent/src/server.rs`) names a model server of the person's own in place of a login: an
address that is a scheme, a host and a port and nothing more, and a model. Workroom has no agent loop of its own: the
unmodified program (Claude Code, or Hermes Agent below) runs in the same sandbox, told where its model is with its own variables.
What is promised of it:

- **It reaches that one server.** The account's network list is its own, never its kind's: an HTTPS server is the only
  place on it, reached by a tunnel like any listed place. A plain HTTP server cannot be reached by a tunnel (a
  program asked to reach `http://` through a proxy sends the whole address to the proxy and no `CONNECT`), so the
  proxy has a second way for it. The program is told the sandbox's own address (`http://127.0.0.1:8080`, the fence's
  bridge) as its server, and the proxy joins a connection that opens with a plain request to the proxy itself (a path
  and no host) to the account's server, whatever the request says. The fenced program never learns or names the
  server's address, so it cannot choose another; a request that names a place is refused as before, and so is every
  plain request in a session without a model server. Each connection is
  counted under the server's name, as a tunnel is; the requests inside one connection are not counted one by one,
  as the bytes inside a tunnel are not read.
- **It is asked for one model.** For a plain HTTP server the proxy reads each request (`proxy/src/server.rs`) and
  passes on, unchanged but for `Connection: close`, one that names the account's model or none. One that names
  another, whose body is not a JSON object, or that manages the server's models (load, unload, pull, delete) is
  refused with 403, and each connection carries one request, so none passes unread behind another. `model` and `name`
  count in any letter case, and a value that is no text is refused without being kept. Requests over 1 MB share the room
  of 64 MB in a session until the server has them, and one that finds none waits. It is a bound on
  the server's memory, not on what is said to it. An HTTPS server is reached by a tunnel, which is not read, so it
  has no such bound; nor has an account with a key. Tests in `crates/proxy/src/tests/server.rs` hold it.
- **It is never this page.** A server address on this page's own port, on a loopback address, `localhost`, every
  address, or the host the page was started on (for a page started on every address, any address of this machine's
  interfaces, its address on the network among them), or a name that resolves to one of these, is refused when the
  session would start (409): the page takes no password from this machine and answers the agent's own permission requests,
  so an agent joined to it could approve itself. A test in `crates/workroom/tests/flow_local_models.py` holds it. And a server's name is joined
  as a listed name is (step 4 above): never to an address of this machine, whatever DNS says, unless the name is an
  address or `localhost`. A test in `crates/proxy` holds that.
- **It has no sign-in and no key.** No sign-in file is shown to its sandbox, the default login's neither. The token
  the program is given is a fixed placeholder that says what it is. Only such an account, and one with an API key
  (below), is given a base address and a token: an account with a sign-in never is, because Claude Code prefers
  them to its sign-in.
- **What it is not.** A check of what is sent: the agent can send its server anything it can read, as to any listed
  place. And the server is the person's choice: Workroom does not check what answers there. A server on this machine
  that the address names is reachable from the sandbox, which nothing else on this machine is.

Hermes Agent (`agent/src/hermes.rs`) runs only on such an account, and adds to it:

- **Only its install is shown.** The code, the Python environment and the base Python its launcher and package
  manager name are bound read-only at their own paths; the rest of `~/.hermes`, where Hermes keeps provider keys
  (`.env`, `auth.json`), settings and memory, is not. An install folder that is the home folder, `~/.hermes` or an
  ancestor of it, a folder in `~/.hermes` outside its install places, one that meets a login folder or Workroom's data
  folder, or one that holds a `.env` or an `auth.json` anywhere in it (looked for without following links, down to 40
  folders deep and through at most 300,000 entries; a folder past either is refused, as one that cannot be read is;
  a folder in the system's `/usr`, by its name and by its real path, is not looked through: the sandbox shows it
  anyway) is refused before the turn.
  The install is found when the settings are read, and its folders and its Python are checked so again before every
  turn, since a folder bound by its path shows what was written into it since. A Python in `/usr/local/bin` is shown by
  its one file, and `/usr` or `/usr/local` is not shown a second time for it: that would bring back what the fence
  hides there. The rules Hermes and Pi share are
  written once, in `agent/src/shown.rs`; a test there asks both of the same folders.
  Its own folder (`HERMES_HOME`) is a new one in the session's. A test in `crates/workroom/tests/flow_hermes_flow.py` holds it with a stand-in install whose `.env` is not seen.
- **Its settings are Workroom's.** Hermes' managed settings, which win over its user settings leaf by leaf, are
  written by Workroom and bound read-only at `/etc/hermes`: the server, model, placeholder key, `approvals.mode:
  manual` and the local terminal. The test checks they cannot be written from the sandbox. What Hermes does without
  asking (ordinary commands) still stays in the sandbox and on the task's network.

Pi (`agent/src/pi.rs`) runs only on such an account too, through the pi-acp adapter, and adds to it:

- **Only its install is shown.** The folder of the launcher's package, the adapter's, and the runtime the launcher
  names (Node.js or Bun) are bound read-only at their own paths, and nothing else of the home folder; what of it lies
  in `/usr/local/bin` is shown by its one file, as Hermes' Python is; `~/.pi`, where
  Pi keeps sign-ins and keys, is a private folder for every agent. A folder that is or holds the home folder, meets a
  private folder, a login folder or Workroom's data folder, or holds a `.env` or an `auth.json` (looked for as for
  Hermes) is refused, when the settings are read and again before every turn. A test in
  `crates/workroom/tests/flow_pi_flow.py` holds it with a stand-in install.
- **Its model list is Workroom's.** Pi's model list and settings files, in `.pi/agent/` of the session's own
  folder, are written anew by Workroom before each turn, without following a link the agent left on the way or in
  their place, so what the agent wrote in them in one turn is gone in the next; a program kept ready between turns
  that may have read what it wrote ends, and the turn starts it afresh. They name the server as the sandbox reaches
  it and nothing else; the program can reach no other place, whatever they say. The levels of thinking they list are what
  the server said when Workroom asked it, from outside the sandbox (`engine/model_server/thinking.rs`).
- **A thinking level is no mode.** pi-acp says a conversation's level as its mode too. A turn ends at once when an agent
  changes its own mode to one Workroom does not choose; for Pi, which has no modes, a mode with the name of one of its
  levels is passed over, and any other still ends the turn (`is_level` in `engine/pi_thinking.rs`, and its test).
- **A launcher's questions are judged as the calls they are about.** A confirm of a launcher's extension, which the
  adapter sends as a permission request of kind `other`, is read as a command when it says `Allow: COMMAND?` and as
  a write when it says `Allow write|edit on PATH?`, and the person's rules decide it as they decide that call
  (`pi_confirm_as_call` in `engine/acp.rs`); every other question is asked of the person, and no question can widen
  what the rules allow, since a command or write read so is judged by the same rules as any other. Unit test
  `a_pi_launchers_question_is_asked_as_the_call_it_is_about` and three checks in `flow_pi_flow.py` hold it.
- **Its tools come through Workroom's extension.** The adapter drops MCP servers, so Workroom starts the launcher with
  one more extension, bound read-only with the list of servers it may start; the servers run in the same fence. A
  call of a program the person added is a confirm, asked as that tool. The agent could start the same programs from its
  shell, so the confirm is a courtesy of the tool and not a boundary, as with any program in the fence. A service's tool
  is asked about by Workroom, outside the fence, and that is one.

Model only (`crates/chat-agent`) runs only on such an account too. Its program is Workroom's own, started
as `workroom chat-agent` in the same sandbox as any agent, with the bridge's address, the model and its size as its
whole setup. What is promised:

- **It reaches only the bridge.** It speaks plain HTTP to the sandbox's bridge and to nothing else, so an `https://`
  server with no key, which only a tunnel reaches, is refused before the turn starts. A test in
  `crates/workroom/tests/flow_model_chat.py` holds it with a stand-in server of each API.
- **Its tools work in the sandbox and ask first.** Over the OpenAI chat API it gives the model six tools
  (`chat-agent/src/tools.rs`: read, list, search, write, edit a file, run a command), run by the chat agent itself inside
  the same fence, on the work copy, so they see and reach only what the sandbox shows. A write, an edit and a command
  are asked about first with `session/request_permission`, so the task's rules and the person answer them as they
  answer any ACP agent; reading, listing and searching ask nothing, as in the other agents. Each call is shown with
  what it gave back, cut at 30,000 characters, and a command runs at most 300 seconds. It starts
  the MCP servers it is given (`chat-agent/src/servers.rs`), inside the same fence: Workroom's own and those of the
  services it reaches, whose tools ask as they do for any agent, and the person's programs, each call of which is asked
  about first.
  Its conversation file is named by an id it made (hex only), in the session's own folder. `flow_model_chat.py` holds
  the asking, a refusal that changes nothing, and a server that refuses tools.

An account with an API key (`agent/src/server.rs`, `workroom/src/keys.rs`, the proxy's `Keyed`) names a provider
from a table (`api = "anthropic"`, `"openai"`, `"gemini"`, ...) or a gateway of the person's own (`base_url`, HTTPS
only, with `key_header`). Anthropic's is Claude Code's; the OpenAI-style ones are Model only's, which is told the
provider's chat path (`WORKROOM_CHAT_PATH`) and asks there in that API only.
The unmodified program runs in the same sandbox, and its requests leave through the proxy, which is where the key
is added. This is the one place where the proxy reads what passes and adds to it. What is promised:

- **The key is never in the sandbox.** Not in the fenced program's environment, its arguments, or a file it can
  read: the program is given the bridge's address and a placeholder for a token, and speaks plain HTTP. The key is
  read outside the fence, by the proxy, when a connection opens, and written into the head of each request there.
  A test in `crates/workroom/tests/flow_api_keys.py` holds it: the stand-in program looks for the key in its environment, in the
  environment and command line of every process it can see, and in every file it can read, and finds it nowhere,
  while the stand-in provider receives it; the same search finds the placeholder, and fails when the key is put
  into the environment.
- **The key is in one file, and in nothing Workroom writes besides.** `keys/ID.json` in the data folder, mode 0600
  in a folder of mode 0700. Not the settings file (a line that looks like a key refuses the file), not the record
  (which says that a key was set or removed, with its last four characters when it has 20 or more), not the
  database, not an answer of the API, not a log. A file or folder that is a link, belongs to another user, or
  lets anyone else in is not used.
- **The key goes to one place, in one header.** The file holds the host, the port and the header the key was set
  for, and the key is given out only for those: an account changed to name another place or header has no key
  until the person sets it again. The proxy has that one place for the session; the session has no tunnel, the
  place itself included, and a plain request that names a place is refused as before. The place's name is joined
  as a listed name is (step 4 above): a name whose DNS answer is an address of this machine or a link-local one is
  refused (403), so the key is not sent there. A test in `crates/proxy` holds it.
- **Only to a server whose certificate is checked.** The proxy speaks TLS 1.2 or 1.3 itself (rustls) and checks
  the certificate against the machine's certificate authorities and the place's name before a byte of a request
  is sent. Nothing switches that off. `WORKROOM_EXTRA_ROOTS` names a file of more authorities to trust; it only
  adds, and `workroom doctor` says when it is set. The machine's store is found as OpenSSL finds it, so
  `SSL_CERT_FILE` and `SSL_CERT_DIR` put another in its place, and `workroom doctor` says when either is set.
  The key of a model server of the person's own (`wants_password`) goes over plain HTTP too, to this machine: the settings
  refuse it for any other address (`agent::server::with_password`), and the proxy looks once more at the address it
  joined, and sends nothing unless that is a loopback one. The one exception is the person's own: `wants_password =
  "unencrypted"`, a yes for one server on a private network, asked in the form after what it means is said, and named under
  "Before you start". It opens the private ranges of RFC 1918, a carrier's or an overlay
  network's (RFC 6598) and IPv6's unique local ones and nothing else
  (`proxy::plain_may_reach`), asked again of the address of every connection, so a name that a name service points
  elsewhere gets no key; and it ends when the account's address becomes another one. `flow_server_unencrypted.py` holds it.
  `crates/workroom/tests/flow_server_password.py` holds that
  it is where a provider's key is and nowhere else, for every program that runs on such a server, and
  `flow_server_address.py` that Workroom's own questions to a server (below) keep to the same: one on another computer is
  asked over plain HTTP without the key.
- **What the program sent as a credential does not pass.** `Authorization`, `X-Api-Key`, `Proxy-Authorization`
  and any header of the key's own name are taken out, `Host` is set to the place, and `Upgrade` is taken out so
  that every request on a connection passes the rewriting. At a place with a key so are `Api-Key`, `X-Goog-Api-Key`,
  `Cookie`, `Proxy-Connection`, `Connection` but for its `close`, and `key` and `access_token` in the query. A request whose framing could be read two ways (two
  lengths, a length and `chunked`, `chunked` on HTTP/1.0, a folded header, a line feed alone, a header's name with
  `_`, which some servers read as `-`, a chunk's line with a carriage return, a NUL or a space in it, a trailer
  after the last chunk) is refused, and so are `TRACE` and `CONNECT`.
- **An answer is not held back.** It goes to the program as its bytes arrive, so a stream of events streams.
- **What this does not hold.** The agent cannot read the key and can still spend it: every request it sends to
  that one place carries the key, so it can use whatever the key allows there, on any endpoint and any model, up to
  the key's own limits. Workroom sets no budget and reads no request body. The proxy does not read answers: a
  place that sends a request's headers back would show the agent the key. The key file is plain text: whoever can
  read this user's files, or is this user, can read it. And a key removed here still works elsewhere until it is
  revoked where it was made.

`GET /api/accounts` also says what each account says of its own use: Claude Code's sign-in and its expiry from
`claude auth status`; how much of its plan a signed-in Claude Code, Copilot CLI or Antigravity CLI has used
(`engine/plan_usage/`: the quota numbers, reset times and quota names only); and for a local-model account whether its
server answers `GET /v1/models` within three seconds, and whether the list it answers names the account's model
(`engine/model_server.rs`). To say how much of a plan is used, the program runs outside any sandbox with the person's
sign-in, is sent one question and no prompt, and may renew that sign-in as any session of the person's does; Claude
Code runs with no hooks, plugins, MCP servers or tools. Of an account with an API key nothing is asked: no request
says what is left of a key without spending from it, and the key is sent only with a task's own requests. Each is
asked when the list is asked for, as the Agents page asks. The answers are kept in memory, a plan's last good
numbers for up to a day when it cannot be asked again. Workroom reads no sign-in file or token for it.

A running turn's messages say how much is used as well. They come from inside the task's sandbox, so what they say never
takes the place of what the program said outside it: it is only shown beside that, named as a turn's. It holds no turn
and lets none go, and no program is asked because of it (`engine/plan_usage/from_turn.rs`).

One thing acts on what the program said: the part of a plan the person keeps for themselves (`agent.keep_for_me`,
`engine/kept_for_me.rs`). For that alone, how much of each limit was used last is kept in the database too
(`account_use`: the limit's name, the model it is for, its share, its reset time and when it was seen), until a newer answer,
its reset or a new sign-in; and a program is asked again before a turn that may be held, when its last answer is more than
five minutes old. Held turns wait in the line that is there for room (`engine/turn_line.rs`). Whether the person asked for
a turn is decided where it starts, and kept with a turn that waits, so neither a restart nor a wait makes a schedule's or
another agent's turn theirs. It is a courtesy between the person's own turns and not a limit of what an agent can spend:
a turn that runs is never cut for it. Where the person chose it, a held turn goes on with the next account they
listed. What the task was is kept until that turn is written, so a stop in between undoes the move (`engine/turn/moving.rs`).

The form that adds a model server asks two things more, each only when the person presses its button, from this
machine and outside any sandbox, with the key given there or the placeholder: which servers answer at the usual ports of
`127.0.0.1`, or at the address the person typed (`engine/model_server/find.rs`, `find/typed.rs`), and one short question to
the model the form names (`engine/model_server/try_it.rs`). Neither saves anything or changes what a task reaches. An
`https://` server is asked over TLS with its certificate checked as a key's place is (`engine/model_server/conn.rs`), by
these and by what the Accounts page asks; nothing switches that off.

Before each start of a turn on such an account, Workroom asks its server whether it is there (`model_server::stands`),
in the part of the start that runs apart from the page. Which servers are off is kept in memory (`engine/own_servers.rs`),
and `engine/server_off.rs` asks those again; the turns themselves wait in the line that is there for room (`engine/turn_line.rs`), held by their
server and taking no place, so a restart of Workroom keeps them and the next start asks again
(`flow_server_off.py`; [agents.md](agents.md#when-your-model-server-is-off)).

What each turn used is kept (`budgets/`, the table `meter`): the tokens and the cost in US dollars that the agent
program itself reports, with the item, organization, workflow, step and account. It is written as the turn's calls go by
(`engine/turn/count.rs`), so a turn that is cut has it too. Workroom has no
price list; a number a program did not report is stored as unknown with the reason, not as 0. A person's budgets
(`[budgets.ID]` in the settings file, [budgets.md](budgets.md)) are checked against it in the one place every turn
starts (`engine/budgets.rs`): a budget at its limit refuses the turn, and a turn that is running is never ended for
one. A budget is a limit the person set, not a boundary an agent is held behind: it is not part of the sandbox, and
"Before you start" does not ask again for one, since a budget only ever lets agents do less.

The page is React. Its program is in `crates/workroom/web-app` (React, TypeScript, Vite and Tailwind), built into
`web/ui.js` and `web/ui.css`; the page's own styles are `web-app/src/page.css`, built into `ui.css` with the rest.
What a visit does not start with is in two files beside it, so that a first visit fetches less (`web-app/src/lib/later.ts`):
`web/ui-pages.js`, most pages of the left column, the settings and the setup steps, fetched a moment after the page
shows, and `web/ui-graph.js`, the workflow graph, fetched when one is shown. A tab from before an update asks for neither
(the state says which page is served now) and offers the reload instead. Each file also has in it the sum of all that the
page was built from (`PAGE_SOURCE`), so that one of another build is not used even before the tab was told. One that
failed to load is asked for the next time under another address (`?again=N`; the server looks at the path alone), since
some browsers do not fetch a failed module's address again. For that each of the two takes what it shares from `ui.js`
alone, never from the other, which may be here under another address: the build stops when one does (`vite.config.ts`).
`web/index.html` only holds the places the program draws into: the frame's parts and the dialogs, each shown by taking
its `hidden` away. git does not keep the built files, because any two changes to the page would clash in them:
`scripts/build_page.sh` builds them, and `crates/workroom/build.rs` puts them into the program. The build writes down
last what it read and what it wrote (`web/ui-source.txt`), so a release build stops when the page is missing, cut off or
older than its source; a debug
build goes on, without a page when there is none. The script uses the Node.js on `PATH`, 22.12 or newer. When there is
none it downloads the version it names from nodejs.org over HTTPS, compares it with the sum written in the script before
anything of it is unpacked, and keeps it in `~/.cache/workroom`. The page's packages are the ones `package-lock.json`
pins, with their sums, and none of them runs a script of its own while it is installed. CI fails when the page weighs
more than the budget in the Makefile. The program owns the page's one live connection (`/api/events`) and reads `/api/state` again after each
event that changes it. The page and that answer each carry `page_build`, a short sum of the page's files: when they differ,
Workroom was updated under an open tab, and a line under the top bar offers the reload. The page's shell (`web-app/src/shell`) is the top bar with the jump box and the record and
sandbox buttons, the left column, a phone's tab bar and More sheet, the toast, the tab's title and notifications, and
which view shows. Every page is named once, in `shell/places.tsx`: the side column and Ctrl K both draw from that list, and a
view without a line there does not build. Every key is named once too, in `lib/keys.ts`, which the code that does it,
Keyboard in Settings and Ctrl K all read ([keyboard.md](keyboard.md)). The address says which view (`#overview`, `#task-7`), read as it is, so links people keep still work;
a view that was renamed keeps its old address too (`#cockpit` opens the Overview and puts the address right).
A view with places of its own says them after its name: `#workflows/ORG/ID?step=STEP&view=text` and `#agents/ORG/ID`
(`lib/route.ts`); a pick made inside the view replaces the address rather than adding to the history.

Beside an open task or chat one more page can stand, or another task (`shell/Beside.tsx`): on its right where both have
room, over it as a sheet on a narrow window or a phone. The task's address names it, `#task-7?beside=PLACE`, where PLACE
is that page's own address, encoded; put aside, it is `?aside=PLACE`, and the page stays drawn out of sight until the
button above the reply box brings it back. Opening, closing, putting aside and bringing back are each a step of the
history. What is beside belongs to the open organization, as the task does, and closes when the person opens another
(`useBesideFits`, `lib/here.ts`); the organizations' own page never stands there. It is not drawn while the task's
organization is still being opened. A page of `ui-pages.js` waits there for that file, and says so when it does not come,
as in the main place (`shell/PlaceView.tsx`).

- To open something beside from any part of the page, call `openBeside(ADDRESS)` (`lib/beside.ts`) with an address as
  `place(…)` makes one, such as `openBeside("board")` or `openBeside("task-7")`. With no task open it goes there instead.
  A new page needs nothing for it but its line in `shell/places.tsx`: every view can stand beside.
- A page does not know which of the two places it is in. It reads its route with `useRoute()`, and moves with what
  `useNav()` gives (`go`, `replace`, `getRoute`) or with `useOpenTask()`, never with `go` of `lib/route.ts`: that one
  moves the whole page, and is for what stands in neither place, such as the side column and the dialogs.
- Each place is a container named `main`, so a page lays itself out by the width it has there (`@container main` in
  `web-app/src/page.css`, `@…/main:` in classes), never by the window's (`md:`). What it draws only in a narrow place, or
  not there, it asks `useNarrowPlace()` (`hooks/use-narrow.ts`): 640 px or less, as on a phone. A wide table has a box of
  its own that scrolls sideways. `tests/pages-layout-beside.mjs` and `tests/pages-layout-beside-wide.mjs` look at every
  page there at a few widths.
- With a task beside a task, the ids inside a task's view are there twice, the open task's first. What looks for one of
  its own parts looks inside its frame (`#task`, `#beside-task`).

The Overview, Needs you, Tasks, the Record, the Sandbox page, Settings, a project's settings, Add a project,
New task, "Before you start" and the setup steps are in `web-app/src/views`; a task's whole view (its head,
conversation, requests, reply box, Review & finish, record and details) is in `web-app/src/task` and reads the task
with [TanStack Query](https://tanstack.com/query). The sign-in page (`web/signin.html`, `signin.js`) stays a small page
of its own: it is served before a browser signs in, when the page's program is not. The task's reply box is on
[assistant-ui](https://www.assistant-ui.com/), with a [Lexical](https://lexical.dev/) input that turns `/` commands and
`@` files into chips, and [Radix](https://www.radix-ui.com/) menus. The licences of the packages in `ui.js` and `ui.css`
are in `web/ui-licences.txt`, served beside them.

The page's files import one another one way too: screens (`shell/`, `views/`, `pages/`, `task/`, `chat/`) use helpers
(`lib/`, `components/`, `hooks/`), and a helper never uses a screen. What opens a screen from anywhere is therefore a
small file in `lib/`, not in the screen: `openTask.ts`, `openSettings.ts`, `newTask.ts`; so are the notes at the bottom
of the page (`toast.ts`, drawn by `shell/toast.tsx`) and the record's check (`lib/record.ts`). The bare call to the API is
`lib/call.ts`; `act` and `send`, which also say what happened and read the page's state again, are above it in
`lib/api.ts`. `tests/checks/test_page_loops.py` refuses a loop between the files, and a helper that uses a screen.

The page's rules (its Content-Security-Policy) let it load only scripts and styles from this server, and refuse inline
`style="…"` attributes. One exception: each response of the page carries a fresh nonce, and a `<style>` element with that
nonce applies (a menu's scroll lock adds one). Scripts never take it. The page's own files are kept by the browser and
checked by their ETag, and sent gzipped to a browser that takes it.

The live connection is server-sent events, as agent chats commonly use (ChatGPT and Claude stream their replies the
same way): the page only listens on it and sends with ordinary requests, so a WebSocket would add nothing but a second
protocol. Each event is one numbered line, written and flushed at once on a socket with Nagle's rule off (`TCP_NODELAY`),
so events in a row do not wait for the browser's delayed acknowledgement. An event of what is under way now, such as
a sandbox being made for the turn a message starts, is sent as a passing event: no number, nothing stored, nothing
sent again to a page that connects later. What the person sends shows at once, before the server answers, marked
"Sending…" (with what the server says it is doing meanwhile, from a passing event); the server's own copy, from its
event or its answer, then takes its place, and a refused message goes back into the box. A task's page reads the task
once whole, then only its newer events (`GET /api/tasks/ID?after=N`); answers of the API longer than a packet go
gzipped to a browser that takes it. The page's cookie is `SameSite=Strict`, so no other site can have the browser
fetch an answer with it and watch its size.

