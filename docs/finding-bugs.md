# Finding bugs and handing them on

How bugs are looked for, written down and fixed here, so a review produces fixes and not a pile of issues. These rules
came from one long review session by an agent that read an old copy of the project: more than fifty issues were filed
in an hour, a third were already fixed on `main` or were duplicates, and the real bugs in them were ones the tests
could not see.

## 1. Check the copy before looking at it

A review, a bug hunt or a dogfood session starts by saying which commit it reads, and that commit is the newest `main`
(`git fetch` first). A copy that is behind is updated before the review starts, never after.

Workroom says in a task when its project's base is behind the remote it follows; take that note seriously.

## 2. Check before filing, and file only what is new

That session's trouble was not that an agent filed issues: it filed them without the checks a careful contributor makes
first. So an agent may open an issue itself (`gh issue create`, or a GitHub tool it is given), when it has made those
checks:

1. **Still there.** The bug is seen again on the newest `main`, not only on the copy the review read.
2. **Not already filed.** Open *and* closed issues are searched for the same bug, by its message, the file and what goes
   wrong. When one has it, the agent adds what it found there as a comment instead of opening another.
3. **Sure of it.** The agent saw it happen, or the code leaves no doubt. A finding it is unsure of is not filed.

An issue an agent opens says so in its first line, with the agent and the commit it was checked on; it says where the
bug is, what goes wrong, how to see it and how sure the agent is; and it has the label `found-by-agent`, so a person can
look through such issues together.

One session opens **at most five** new issues. Everything else, and everything it did not file, goes in one sorted list
in its reply: one group per cause, duplicates marked, each with the commit it was checked on, and a ranked top 5. A
person (or a session acting for one) files from that list after the same checks. The **Bug review** example workflow
writes such a list and files nothing; an agent with no way to reach GitHub writes the list too.

## 3. Tests do what a person does

Most bugs that reach a person are in a step no test takes the way a person takes it: a test that calls the API or a
handler directly passes while the button, the menu or the paste does nothing.

- A change to something a person does on the page (click, type, pick from a menu, attach, paste, drag) comes with a page
  test that does it through the browser, with the events a person's browser sends, and checks what the person would
  see.
- When a bug is found by hand, the fix's test reproduces the person's steps, and fails without the fix.
- A step that uses something browsers keep for secure pages (the clipboard, random ids, the microphone, notifications)
  is also checked at a plain-http address that is not this machine's own name, as another computer on the network
  sees the page. Every other check opens the page at 127.0.0.1, which browsers count as secure, so they cannot see
  what breaks there.

The person actions covered so far, and their tests:

| Action | Test |
| --- | --- |
| Attach a file from the reply box's + menu | `crates/workroom/tests/pages-reply-box.mjs` (reply box attachments) |
| Paste a picture into the reply box | `crates/workroom/tests/pages-reply-box.mjs` (reply box attachments) |
| Attach, paste or drop files in New task | `crates/workroom/tests/pages-attach.mjs` |
| Write a key into a task, a message or an answer: take it out, or send it anyway | `crates/workroom/tests/pages-key-notice.mjs` |
| Make a task from a chat without saying what to do | `crates/workroom/tests/pages-more-tasks.mjs` (carried chat) |
| Pick a model from the reply box for a local account | `crates/workroom/tests/pages-local-models.mjs` |
| Hand a past task on with @ | `crates/workroom/tests/pages-past-task.mjs` |
| Finish a task when newer work changed the same file: let the agent combine the two, then finish | `crates/workroom/tests/pages-base.mjs` |
| Finish several at once, two of them on the same file: the agent combines them by itself, and you look at the result | `crates/workroom/tests/pages-finish-combine.mjs` |
| Finish a task when another task changed the same Word document: choose which version to keep, and get the other one back | `crates/workroom/tests/pages-versions.mjs` |
| Find with Ctrl K what was said in any conversation, open it at that place, and reach every page | `crates/workroom/tests/pages-find-said.mjs` |
| Open a page or another task beside the conversation, make it wider, put it aside, bring it back, close it, reload and go Back | `crates/workroom/tests/pages-page-beside.mjs` |
| The same by the keyboard alone, from Ctrl K, on a narrow window and on a phone | `crates/workroom/tests/pages-beside-small.mjs` |
| Go to the next one that needs you, to the reply box and to New task by keys; bring the last message back with the up arrow | `crates/workroom/tests/pages-keys.mjs` |
| Change a key, switch it off and set it back in Settings, Keyboard; type a character that is a key | `crates/workroom/tests/pages-keys-settings.mjs` |
| Switch tasks quickly from the side column | `crates/workroom/tests/pages-task.mjs` |
| Copy a task's work copy folder; push its branch or open a draft PR | `crates/workroom/tests/pages-task.mjs` |
| Preview a changed Markdown, CSV or picture file in Review & finish | `crates/workroom/tests/pages-task.mjs` |
| Add a network place bare or from a preset; pick a read-only folder | `crates/workroom/tests/pages-network.mjs` |
| Add a folder of documents in a synced folder | `crates/workroom/tests/pages-folders.mjs` |
| Attach files and press Copy at a plain-http network address | `crates/workroom/tests/pages-plain-http.mjs` |
| Open the page from another computer over Workroom's own HTTPS, trust its authority at `/https` | `crates/workroom/tests/pages-https.mjs` |

Add a row when you add such a test.

## 4. Stand-in agents copy real agents' habits

The flow and page tests run stand-in agents (`fake_claude.py`, `fake_acp.py`) instead of real ones. When a real agent
turns out to behave differently (sends its model list late, writes an empty settings file, reads `AGENTS.md`), the fix
adds that behaviour to the stand-in, behind a flag, in the same pull request, with the test that uses it.

## 5. A real agent drives the page before a deploy

Tests with stand-ins do not prove the page works with real agents. Before an update goes to a machine people use,
someone drives the built page with at least one real agent (a local model costs nothing): a new task, a reply with an
attachment, a permission asked and answered, and a finish. The deploy note says what was driven and what was seen.

## 6. A different model reviews each week

Once a week, an agent of a different model family from the one that wrote most of that week's changes runs the Bug
review workflow on the newest `main`. Its list is sorted and handled in one sitting, under rule 2.

## 7. Fewer streams at once

At most three streams of code change run at once, each owning a part of the code. When the list of confirmed bugs is
long, new features wait until it is short again.

## 8. Check what changed locally, everything in CI

An agent, a Claude session or a Workroom task, runs the quick checks and the tests of what it changed on its own
machine, then pushes and lets CI run the whole suite on GitHub's hosted runners, and reads the result back
(AGENTS.md, Commands): the quick part on the pull request, all of it once in the merge queue. Running all of
`make ci` locally first takes about ten minutes and only repeats what CI does in about four. When Workroom is used to work on this repository, the project's check command covers the whole
workspace (every crate's tests and clippy, not one crate), the long flow and page checks of the change come on top,
and commands the agent runs are asked about, not allowed by default. The check itself runs in this repository's CI on
GitHub, not on the machine: the project's check setting *Run it in the project's CI on GitHub* (`check_ci` is
`github`; `in_ci` in `POST /api/projects/N/check-command`) pushes each commit to check as `workroom-check/tN`, and
sends a failure back to the agent; for that, `ci.yml` must run on pushes to `workroom-check/**` and give those runs
no secret (the agent's code runs there). Two such checks run at once; the others wait in a line of their own, so that
the merge queue finds free runners. The agent's own runs of the tests it is fixing (`run_check`) stay on the
machine.

**A test does without a network.** Where Workroom runs a task's tests there is no network but the computer's own
loopback, and no list of certificate authorities; CI's machines have both. A test that needed one once passed in CI
and then sent back every task whose quick check picked it. So the flow parts, the page tests, the unit tests of `make
rust` and the checks' own tests (`make test-checks`) run without them everywhere, CI included
(`scripts/as_in_a_task.py`, which also runs any other command so by hand). A test talks to 127.0.0.1 and brings its
own authority (`WORKROOM_EXTRA_ROOTS`). One that cannot do without says so in its own file, with why: `# needs the
network: ...`; a flow part that only looks at something more where there is one says `# with a network too: ...` and
runs both ways (its second run fails in CI where there is no network after all).

## 9. A flaky check is a bug

A check that fails and then passes on a second run is a bug, most often in the server and not in the test: under four
jobs at once, several checks that looked flaky turned out to be races in the server (two writes not in one database
step, an event numbered outside its lock).

- Run a failed job again at most once. If it passes, add the check to the list below in the same pull request, with
  what it printed.
- Fix the cause, in the server or in what the test waits for. Never add a sleep, a retry or a longer timeout to hide
  it, and never take a check out of the run.
- CI itself runs a flow part or page test that failed once more (`scripts/second_go.py` says which), so that one does not
  hold up everybody's changes. One that passed only then is named in a warning on the run's page, and goes on the list too.
  A flow check whose words were read and are not about the sandbox, sign-in or permissions stands in
  `scripts/second_go_read.txt`.
- A flow part or page test whose own file a change adds or alters runs up to ten times on its pull request, many at once,
  and fails it when it fails even once (`make test-fresh`, `scripts/fresh_tests.py`). Find what it waits for too short or
  reads too early before you change it. The first walk is not tried so, and tests for which there is no time are named on the run's page.
- When a page test fails its job in CI, the pictures of the page it left, with a text file beside each, are at the bottom
  of the run's page on GitHub for 7 days, under `page-pictures-N` or `fresh-pictures` (`phone-pictures` has text files
  alone). To get them on your own machine, set `WORKROOM_TEST_PICTURES` to a folder when you run the test.
- Take a check off the list in the pull request that fixes it.

Flaky checks with no cause found yet:

| Check | What it printed | Seen |
| --- | --- | --- |
| `crates/workroom/tests/pages-bell.mjs` | `append failed: anchor copy: database is locked` | once, passed on a second run |
| `crates/workroom/tests/pages-reply-box.mjs`, the context ring | the ring's numbers missing or not yet `/ 400K` when read | several times; a wait was added, cause not found |
| `crates/workroom/tests/pages-more-tasks.mjs`, a quick chat answering | `page: timed out waiting for the chat to answer` (40 s); the failure now prints the task's state | twice in merge queue runs (Dec 20), never locally |
