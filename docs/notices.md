# Notifications

The bell at the bottom of the left column, above Settings, lists what happened that you may want to know about,
newest first, with a count of what you have not read. On a phone the bell is also in the top bar. Each
notification opens what it tells of. They stay until you clear them, one at a time or all at once.

A notification is a pointer, not a decision: it never answers, moves or starts anything, and reading or clearing
one changes nothing else.

## What is told

| Kind | When | Opens |
|---|---|---|
| Ready for you | An item's turn ended and nothing more runs on it now. A step that waits for you says why; otherwise the notification shows the first line of what the agent said last. A quick chat says that the agent answered. An item its workflow brought to a final `done` step says it is done in its workflow, and that Finish is left. Later, the notification says where the item stands when that changed: merged, discarded, or done in its workflow ("its work waits for you"). | The item |
| Asks you | An agent asks a permission or a question. The notification says whether it still waits. | The item |
| Failed | An item's turn failed, with why. Or its update left two versions of a file, and waits for you to choose: "choose which version to keep", with the files, also where no turn asked. One question has one notification: work in the line of finished work says only that it did not go in, and the same question asked again tells nothing while the notification is unread. Once that is read, a turn that ends well while the choice still waits, or a wait of its workflow that ends, tells of the choice again in place of "ready for you". Or GitHub refused to run what failed in a project's CI once more, as the key lacks a right: once for each key, and again only after it has worked with that key in between. | The item; for GitHub's refusal, the project |
| Interrupted | Workroom was stopped (or killed) while an item's turn ran, the third turn of its conversation in a row that a stop cut. Its work so far is kept; a follow-up goes on. A turn cut once or twice goes on by itself and tells nothing. | The item |
| Held for you | A message between agents is held for you, or one to another project waits for your yes ([messages.md](messages.md)). The notification says whether it still waits. | The item it was sent to; for one to another project, the item that asks |
| Budget | A budget passed its warning mark (once per budget and period, [budgets.md](budgets.md)). | The item whose turn passed it |
| Sign-in | The sign-in of an account that tasks can run as ends in 3 days or less, and once more when it ends in 24 hours or less: two for one end at most, and only the second where Workroom first sees it that late. Only where the account's program says when its sign-in ends. In an organization that may use the account. | The Accounts page |
| New item | A schedule or a webhook made an item ([intake.md](intake.md)). | The item |
| What's new | Workroom was updated and has changes you will notice (see below). | The What's new window |
| Team chat | A team chat's round ended by itself: settled, stopped at its limit of answers, or an agent could not answer ([team-chats.md](team-chats.md)). Its agents' own chats tell nothing of their own. | The team chat |

An item that changed no file is told as an answer that is ready to read. An item that a script, a coordinator or
another item drives tells you nothing when its turn ends or fails, for they look at it next
([task-command.md](task-command.md#whose-move-it-is)). It tells you once when it becomes yours: they gave it to you, or
have been quiet for too long. An ask always reaches you.

An item you put aside (below) tells you nothing until it is back. When its time has come, one notification says so.

Each is written once, where it happens, so a restart tells nothing again. One that tells of what is settled since
counts as read by itself: an ask answered, or cancelled when its turn was stopped or cut, a held message once you
let it go or dropped it, or its item ended, one to another project once you decided it, a choice between two versions of a
file once it is made, and an item told ready, failed, interrupted or made that has since been merged,
discarded or set to work again. So does one about a sign-in once the program names a later end (it is asked every hour
while the end is near), or once no task can run as the account, also where its program was not found as the settings were read. What was told is not told again for the same end. A turn you stopped yourself tells you nothing. A notification about what you have open in front of you (the item's page, the team chat) counts as read
at once. Workroom keeps the newest 500.

## Put aside until later

**Later**, on the cards of Needs you and with the other buttons of an item's own page, puts aside what an item waits
for: for 3 hours, until tomorrow morning or next week, until a time you pick, or until something happens. The menu says
which day and time each choice means where you are, and that moment is kept, whatever clock or device you look from later.

- **What changes:** the item leaves Needs you, its number, and the bell. It goes on standing where it stands: its
  agent works, or waits for your answer, as before. Its own page says that it is put aside and until when, and so does
  `workroom task list`.
- **It comes back** at its time, before the others of its kind, and says when you put it aside. It is back earlier
  when something new on it needs you: a new question, a turn that ended or failed, a check that failed, being sent back
  or being given to you. What it waited for already does not bring it back. Where its workflow would move it on by
  itself at a known time, it is back before that, up to an hour ahead.
- **It ends** when you do something on the item that is an answer to it: write to it, answer its agent, finish or
  archive it. "2 put aside", at the end of Needs you, lists such items, each with **Bring back now**.
- **What can't be put aside** is what holds others up: "Before you start", and an item on which the line of finished
  work stands still. Nor can one of several attempts at the same work. The menu says why.

It is for the whole Workroom, as the archive is, and the record says who did it; a list for each person comes with
sharing a Workroom.

## What's new

Workroom carries a short list of the changes a person notices, newest first, each with a date, a title, a few
words, a place to open it, and where things you knew have moved to. Each entry is a file of its own in
`crates/workroom/src/news/`, whose [README](../crates/workroom/src/news/README.md) says how to add one and how they
are ordered. The What's new window lists it; it opens from the ··· menu beside Settings, and from its notification. After an update, the
first start tells what is new since the last start with one notification (one entry by its title, several as a
count with their titles). A new install is told nothing: everything there is new to you, and the first-run steps
show it. An install counts as new only while nothing was made or set in it (no project, item, team chat, account,
setting in the file or organization of your own), so one updated from before the list is told even with no item. The window never opens by itself. A change goes in the list when someone who used Workroom yesterday would
notice it today; inner changes and fixes nobody would notice stay in the changelog. Each entry says whether it is
new, improved or fixed, and belongs to a version once one is made with it.

The window lists the versions, newest first, and by day the entries that are in none: those that wait for the next
version above them, those from before versions below. The highlights show their words in full; the others are a line
each that opens. A list beside the notes, or above them in a narrow window, goes to a version or a day and marks where
you are, and the buttons at the top show one kind of change. What the notification told of is marked "New since you
last looked". Opening the window marks the notification read once the list has come; the marks stay until the window is
closed.

Browser notifications, turned on in Settings, are separate: they announce asks and ready items while the page is
open in a tab you are not looking at.

## The API

| Call | What it does |
|---|---|
| `GET /api/notices` | The notifications not cleared, newest first (at most 100): `kind`, `title`, `body`, `ts`, `read`, `open` (the page address it opens), `waiting` (for an ask or a held message: whether it still waits; otherwise null), `now` (for a ready item: `merged`, `done` (closed with nothing to bring in), `discarded`, or `finish` with `into`, the base branch, when its workflow ended with Finish left; otherwise null); and `unread`, the count |
| `POST /api/notices/read` | Mark read: `{"ids": [N, ...]}` or `{"all": true}`. With `?org=ID`, as the page asks, `all` is that [organization](agents.md#organizations-on-the-page)'s and this computer's own, as is the list of `GET`, which then says how many are unread in the others (`elsewhere`) |
| `POST /api/notices/clear` | Clear: the same body |
| `POST /api/tasks/N/later` | Put an item aside: `{"until": SECONDS}` since 1970, at most a year ahead, or `{}` until something happens. With `waits_for`, the names an item's `move` gives for what waits on it, it is refused when something came since you looked. `{"later": false}` brings it back. An item's `move` has `later` (`since`, `until`, 0 for no time) while it is put aside, `put_aside` (since when it was) once it is back at its time, and `not_later` (why it can't be) |
| `GET /api/news` | What's new: `entries`, newest first, each with `id`, `date`, `time` (UTC), `title`, `body`, `open` (a page address, or empty), `moved` (`was`, `now`), `kind` (`new`, `improved` or `fixed`), `highlight` (whether it is one of the few big ones), `version` (empty when it is in none yet) and `unseen` (whether a What's new notification that you have neither read nor cleared tells of it); and `versions`, newest first by number, each with `version`, `date` and `time` (UTC) |
