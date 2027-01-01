# Budgets

A budget is a limit you set on what your agents use: dollars, tokens or turns, for an account, an organization, a
workspace, a project, a workflow, or each work item. Workroom counts what the agent programs themselves report, checks your budgets before
each turn starts, and does nothing else with them: it never picks a cheaper model, never moves work to another
account, and never ends a turn that is running.

Two parts:

- **The meter**: one row for every turn of an agent, with what its program said the turn used.
- **Budgets**: tables of the settings file, each checked against the meter when a turn is about to start.

**What is built so far.** The meter, budgets in the settings file and over the API, the check before each turn,
`workroom usage`, a line for each budget in `workroom doctor`, and the page's Usage and budgets view, which shows
the meter added up and adds, changes and removes budgets. **What is not built yet:** a per-item limit written in an
organization's own files.

## The meter

Every turn of an agent gets a row when it starts: the item, its project, organization, workflow and step, the account
the turn ran as, and who started it. What the turn uses is filled in **while it runs**, as its calls to the model go
by: the model, tokens in and out, tokens read from and written to the cache, and a cost in US dollars. So a turn
counts what it used however it ends: by itself, by your stop, by a restart of Workroom, or by a crash. The same numbers
are in the record, in the `usage` of the turn's `turn.end` entry, and of `workroom.recover` for a turn a restart cut.
A [side question](agents.md#side-questions) about a task is a turn whose row names that task: every budget that counts the
task counts it, once. The task's own Cost, in its details, is that of its own conversation without them.

A web search that one account runs for an agent of another is not a turn, and has a place of its own beside the meter: the
task that asked, and the account that searched. Budgets in `usd` and `tokens` and the usage count its cost and tokens
with those of the turns; a budget in `turns` does not count it. The task's own Cost counts it too. **Nobody can choose
such a search yet.**

**Workroom has no price list and works out no price.** A number is in the meter only when the program reported
it. What a program did not report is stored as unknown, with the reason in words, and is never counted as 0.

The same rule holds wherever a cost is shown, not only in the meter: a turn's row in an item's view (`turns`), its
session, the `result` event of the conversation, `cost_usd` of the record's `turn.end` and the item's total in
`GET /api/state` are `null` when the program reported no cost that Workroom keeps, with `no_cost` beside it saying
why. The page then shows no amount: the item's details say "Cost: not known", or "$1.23, and 2 turns not known" when
only some of its turns have one. Tokens are kept as reported.

What each program reports (read from their documentation on 2026-12-15; Claude Code's measured with version 2.1.354 on
2026-12-22, the other programs' tokens on 2026-12-23):

| Program | Tokens | Cost in US dollars |
|---|---|---|
| Claude Code, signed in | Its running total: `modelUsage` of its `result` message, and while the turn runs its answer to `get_session_cost` ([below](#how-a-turn-is-counted-as-it-goes)). Its subagents' tokens and those of its own summarising of a long conversation are in it. Where that says less than the turn's messages and answers do (`usage`), the larger number stands | Its running total: `total_cost_usd` of the `result` message, and `get_session_cost` before that. The turn's share is what was added since the turn began. **It is Claude Code's own estimate**, worked out on your machine from the price list built into the program; on a subscription it is what the same use would cost at list prices, not what you are billed |
| Claude Code on a [model server of your own](agents.md#local-models) or with an [API key](agents.md#api-keys) | As above | Unknown. Claude Code's estimate is from Anthropic's price list, which says nothing about your server, so it is not kept. The same with an API key: whoever gave you the key bills you for its use |
| Antigravity CLI (1.6.2) | The turn's own numbers, which it sends with every answer of its model (`_meta.antigravity.turnUsage` of an update) and at the turn's end (`usage`). Thinking is in the tokens out | Only when the agent sends one: `cost` in a `usage_update` is optional (`amount` and `currency`, the conversation's total so far). A cost in `USD` is metered like Claude Code's total. A cost in another unit, such as credits, is unknown: Workroom converts nothing. Neither program's documentation says it sends one; Copilot's own accounting is in AI credits, and Antigravity's is a plan quota ([what each account says of its own use](agents.md#accounts)) |
| Copilot CLI (1.0.129) | The `usage` of its answer to a prompt, which is a total since the program was started: the turn's share is what was added. A turn that was cut has no such answer; Workroom then reads what the program wrote of each answer in its own notes of the session (`session-state/ID/events.jsonl`) | As above |
| Hermes Agent | The `usage` of its answer to a prompt, a total since the program was started, as with Copilot. A turn that was cut has none | As above |
| Pi, with or without a launcher | What the model server said of each answer, passed on by Workroom's [extension](agents.md#pi) as the answer ends: the agent's own, those that shorten a long conversation, and those of helper agents where the extension that runs them hands their use to Pi (some only show it: those are missing). Where the server says nothing of its use, unknown | As above |
| Workroom's own program for a model alone ("Model only") | What the model server says of each request, tokens read from its cache apart. Where its total (`total_tokens`) is more than the tokens in and out together, as with a provider that leaves the thinking out of the tokens out, the difference counts as tokens out | As above: none is sent |
| Another ACP agent | The `usage` of its answer to a prompt, when it sends one, taken as this turn's. The Agent Client Protocol leaves it optional | As above |
| Any program, in a turn cut before the program had said anything it used | Unknown | Unknown |

A turn that ran before the meter was built is not in it: the meter starts empty.

### How a turn is counted as it goes

Claude Code says a running total for the whole conversation, not what one turn used, and says it by itself only at a
turn's end. So Workroom asks it: once before the turn's prompt, to know where the total stands, and again while messages
go by, at most once a second, and a second after the last of them. The question (`get_session_cost`, what `/cost` shows)
calls no model and asks your account nothing.

Where the total stands has to be asked, because a program started anew does not always go on from where the last one
was. Claude Code writes its total down only when it ends by itself. After one that was ended for it (a stop, a restart,
one that was kept ready between turns), the next begins from an older total or from nothing. Taking the last total seen
off the new one would then count the turn too low.

The other programs' tokens are counted by the same rule, each from the numbers it sends. A program that sends a total
since it was started is asked nothing: Workroom keeps where the total stood when the turn began, and a program started
anew begins from nothing. Tokens in, tokens out, and tokens read from and written to the cache are kept apart: where a
program's tokens in have the cached ones in them, those are taken out, so nothing is counted twice. A program that
sends only zeros for a turn in which its model answered has said nothing: that is unknown, not 0. When a program kept
ready between turns said nothing of one turn, and its total the next time has both, the later turn is counted with both.
A number no turn can reach (above a million million) is taken for that one: a false line can use up a limit in tokens,
which you can then raise or allow past, but no number breaks the sums.

**When a turn is cut**, each kind has what its program had said by then: Claude Code, Antigravity, Pi and Model only
all but the answer under way, Copilot what its notes of the session hold, and Hermes and other ACP agents nothing,
because they say it only at a turn's end. The page and `workroom usage` say which turns those are.

What is still not exact:

- What a program kept ready between turns uses by itself after its answer is counted with the next turn.
- A turn that is cut does not have the call that was under way, and may lack the last second before the cut.
- While a turn runs, and in one that is cut, the cost is as exact as the words the program says it in: to a hundredth
  of a cent for a conversation of up to $0.50, to a cent above that. A turn that ends has the exact number.
- An ACP agent that sends a cost only at the end of a turn has none for a turn that is cut before it.
- With a version of Claude Code that does not know the question, a turn that is cut has the tokens its messages said
  (of what the model wrote, only the first few), and no cost.

**Earlier versions counted too low.** Until 2026-12-22 a turn that was cut, by a restart or by your stop, was in the meter
with nothing; a turn after the program was started anew could have too low a cost; and the tokens of subagents were left
out. Those rows stay as they are: what Workroom kept of a cut turn has neither its cost nor the tokens the model wrote,
so they cannot be worked out again, and the record holds the same numbers. Do not compare a month before that with one
after it: use will look as if it had grown. The same goes for the tokens of Antigravity, Copilot, Hermes and Pi, which
were not counted at all until 2026-12-23.

`GET /api/usage?by=account|org|project|workspace|item|model|day&since=DAY&tz=ZONE` adds the meter up (`since` is a day as `2026-12-01`
or seconds since 1970; without it, this month). `tz` is the time zone whose calendar the day of `since` and the days
of `by=day` are in, by its name in the system's time zone database (`Europe/Berlin`); without it, the machine's own,
and the machine's own too for a name this machine's database does not have (an older one, or none), which the answer
names as `tz_unknown`. The page sends the browser's, so its days are the person's own; the answer says the zone it
counted in (`tz`). By `project` is by the project a turn was for: a coordinator's by the one it coordinates, also after you gave that a new one;
quick chats are together under "Quick chats". By `workspace` is by where each project is now, and the rest is "No
workspace", so each has what the page shows with that workspace chosen. Both have a `name`, and in `beside` a folder where two
projects share the name (an organization, for two workspaces); asked for one organization, projects that have gone to another are
one row with no name. By `model` is by the last model: the model of the turn's last answer, as
the program said it, with the whole turn's cost and tokens under it. A turn whose answers used more than one model (a
fallback, a subagent's) is not split between them: Claude Code does name each model's share, but the meter has one row
for a turn. The page and `workroom usage` call this grouping the last model. A
turn that said none yet is under an empty name. A turn that still runs is in the sums with what it has used so far.
Each row has `turns`, `cost_usd`, the four token sums, and beside them `turns_without_cost` and `turns_without_tokens`: a sum is of what was reported, and a row where nothing was
reported has `null`, not 0. A turn whose program never started used nothing, and is in neither count. Beside the rows,
`not_known` lists why: `what` (`tokens` or `cost`), `account`, `why` in words, and how many `turns`. The page shows it
under the table as "Not known, and why". Searches are counted apart from the turns: each row has `searches`,
`searches_without_cost` and `searches_without_tokens`; each entry of `not_known`, and of a budget's `unmeasured` in
`GET /api/budgets`, has of these only `searches`, beside its `turns`. The page does not show these counts yet. `workroom usage [--by ...] [--since DAY] [--json] [--home DIR]` prints the same as a
short table, with your budgets under it; it reads the data folder and needs no running Workroom.

## A budget

Budgets are in the [settings file](first-run.md), which is your machine's and not an organization's, because they
are about your money. Each is a table named by a short id:

```toml
[budgets.claude-month]
scope = "account:claude"
measure = "usd"
limit = 50
period = "month"
tz = "Europe/Berlin"
warn_at = 80
```

| Key | Values |
|---|---|
| `scope` | `account:ID`: every turn that ran as that account (an account of the file, or a program's own login by its word: `claude`, `copilot`, `antigravity`). `org:ID`: every turn on an item of that organization (`org:default` is the built-in one). `workspace:ORG/ID`: every turn on an item of a project that is in that [workspace](agents.md#organizations) now. `project:FOLDER`: every turn on an item of the project in that folder, by its whole path. `workflow:ORG/ID`: every turn on an item that is on that workflow. `item`: each work item by itself; the limit holds for every item, and each is counted alone |
| `measure` | `usd`: the cost the program reported. `tokens`: every token it reported for the turn, in, out, read from the cache and written to it, added up. `turns`: turns of an agent, whatever they used |
| `limit` | A number above 0; a whole number for `tokens` and `turns` |
| `period` | `day`, `week`, `month` or `total`. A day starts at midnight, a week on Monday, a month on its first day. `total` has no period: everything since the meter began |
| `tz` | The time zone the calendar periods are in, by its name in the system's time zone database (`Europe/Berlin`, `UTC`). Left out: the machine's own. A day in which the clocks change is 23 or 25 hours long |
| `warn_at` | A percent from 1 to 100, 80 when left out. 100 warns of nothing before the limit |

A turn belongs to the period it started in. A file with a budget that cannot be read (a limit that is not a
number, a scope that is none of these) is refused as a whole, as with any other setting: a typo is not read as
no limit. A running Workroom that finds its file in that state keeps the budgets it had and says so.
A file caught half saved, blank for a moment, is no lifted limit either: the budgets go when it is still so two seconds after Workroom first found it.

**A workspace's budget counts its projects as they are now**, as the Usage page does when it shows one workspace: a
project you put in brings what it has used in this period, and one you take out takes it along. A project's coordinator
counts with its project, also after you gave the project a new one; quick chats are nobody's. A task that changes several
projects counts for its own. A task stays with the organization it was made in: when its project moves to another, that one's
workspace does not count it, and the project's own budget goes on doing so. A workspace whose file is wrong is still counted.

Every budget that counts a turn is asked, so a workspace's never makes room beyond its organization's: whichever is used up
first stops the turn; on the page the row says so where the organization has one of the same measure whose period begins and ends with it (a month
in another time zone does not). One that names a workspace or a folder with no project says so on the Usage page, in `workroom usage`
(the folder) and in `workroom doctor`. The folder is the project's as its page shows it: a link to it is not found.

**A budget needs no id from you.** The page's form asks what is counted, then how much. Its id is under "More", for the
settings file and `workroom usage`: left empty there, or left out over the API, Workroom makes one from what is counted and
the period (`marketing-month`, `newsletter-week`, or `claude-month-2` where the first is taken). An accented
letter gives its plain one (`muller-month` for "Müller", ß gives ss), and a letter that has none is left out; a name with
nothing left gives the kind's word (`project-month`). An id that is taken in another organization is passed over like any
other, with no word of what it is there; so is the id of a budget you removed that had warned or let turns past, because what
was allowed past that one is kept under its id. An id does not change afterwards. The page's list, menus and questions call a
budget by what it counts and how much: "the budget for the workspace Marketing, $50.00 a month".

**You set both on the page**, under Usage and budgets, picked by name; "Set a budget" at a workspace on the Organizations
page and in a project's settings opens the same form with it chosen, and both places show the budgets that count it. The API
takes them too. A new one, or one that is to count something else, has to name a workspace the organization has, or a
project that is there. One whose workspace or project is gone stays, says that it counts nothing, and can still be changed,
let past and removed: nobody but you takes a budget out. So it is with one of an organization you removed: it is listed with
the built-in organization's, and one of the organization itself or of a workflow goes on counting the tasks that were made
there. When you take a workspace away the page says which budgets counted it, and when a project goes to another workspace,
that what its tasks made in this organization have used in the period goes along; when it goes to another organization, that
its use stays with the one its tasks were made in. Workroom has no way to take a project out, only to
[archive](coordinator.md#new-tasks-pause-and-archive) it: its budget stays as it is.

A Workroom from before the two words were read does not know them, refuses the whole settings file and does not start: take
such a budget out before you go back to one.

A budget in `usd` for an account that runs Claude Code on a model server of your own or with an API key is refused when it is added or
changed, on the page and over the API: neither names a price, so no cost is kept for its turns and the budget
could never count one. Count its `turns` or `tokens` instead. (An ACP program's cost is optional, so a budget in
`usd` for one is saved, and says when it cannot count.) The page's form starts on turns for such an account.

## What happens before a turn

Every turn of an agent starts in one place, whoever asks for it: your message, a workflow's `start_agent`, or
Workroom's own second try after a lost sign-in. There, each budget whose scope counts the turn is asked:

- **At or past its limit: the turn does not start.** The request is answered with 409 and the reason: which
  budget, how much it has counted, and until when. The refusal is shown on the item and written to the record
  (`budget.stop`). When a workflow asked, its item is flagged and waits for you, as for any agent that could not
  be started ([workflows.md](workflows.md#how-a-workflow-runs)).
- **Past `warn_at`: the turn starts**, and the item is told once in the budget's period, and the record with it
  (`budget.warn`). For an `item` budget, once for each item. Each limit warns once: one you raise warns again at its own
  mark, and one you put back does not say it a second time.
- **The turn cannot be measured: it starts, and the budget says so.** A budget in `usd` or `tokens` whose turn
  runs a program that reports none (the table above) cannot count that turn. It does not refuse it, and it does
  not count it as 0: the item is told once in the period that this budget cannot count the turn and why
  (`budget.unmeasured`), and `GET /api/budgets` lists such turns under `unmeasured`. What *was* reported still
  counts: an organization's budget that is past its limit by its Claude Code turns alone refuses every turn it
  counts. To limit an agent that reports nothing, use `measure = "turns"`, which can always be counted.
- **A turn that was cut counts with what it had used.** One that was cut before its program had said anything is under
  `unmeasured`, and the page says beside the budget that more was used than it shows.

**A running turn is never ended for a budget.** The check is at the start only, and counts what the turns that run at
that moment have used so far. Ending a turn in the middle throws away work that is already paid for and can leave files
half written. So a budget can be passed: by the turn that takes it over its limit, and by
turns of other items that were running at that moment. The next turn is the one that is refused.

A command of a workflow (`run_command`) is not a turn: it calls no model. No budget counts it, not one in `turns`
either. Nor does a turn whose program never started, because the sandbox refused it or ended first: its row in
the meter has the state `not_started`.

A stop, a warning, the bell and the answer to "Allow more turns" call a budget as the page's list does, by what it counts and
how much, with the names you gave: "the budget for the account Work ($50.00 this month) is used up", "the budget for each work
item (2 turns in all) is used up". The record keeps the budget's id and what its `scope` says, and so do the answers for
programs, `workroom usage` and `workroom doctor`.

## Going on past a stop

A turn that a budget refuses is answered with 409. `error` holds the words for a person: which budget, what was
counted, and that you can raise its limit under Usage and budgets or allow more turns. The requests for a program that calls the API are
beside it, not in the words: `api.allow_more_turns` and `api.raise_limit`. The note on the item has the same
under `budget.api`.

Only you lift a stop:

- `POST /api/budgets/ID/allow {"turns": 3}` lets three more turns that the budget counts start in the period it
  is in now (for an `item` budget, add `"item": N`). It is in the record (`budget.allow`), and so is each turn that
  uses one (`budget.pass`). A turn that uses one and whose program then never starts (`not_started`, above) gives
  it back, and says so on the item and in the record (`budget.return`). Then run the item's step again. Send
  your message again only if it is back in the box.
- Or raise the limit: `POST /api/budgets/ID {"limit": 80}`, or in the file. It holds from the next turn, with no
  restart.

Turns you allowed hold for what you allowed them for. Change only the limit, and those not used yet may still start past the
new one. Make the budget count something else, in another measure or over another period, on the page or in the file, and
none of them counts past that: allow new ones if you want. Should it count the first thing again in the same period, they
are there again.

## The API

| Request | What it does |
|---|---|
| `GET /api/budgets` | Each budget with `spent`, `limit`, `percent`, `state` (`ok`, `warn`, `stopped`, or `allowed` when turns you allowed are left), `turns`, `period_start` and `period_end` (seconds since 1970, and as text), `allowed_turns_left`, and `unmeasured`: the turns it counts that reported nothing of its measure, by account, with why. `spent` and `percent` are `null` when nothing at all was reported. `cannot_measure` is there when the budget is for an account whose program is not expected to report its measure. An `item` budget has `items` instead, each item with its own numbers. Beside the list, `cannot` says for each account offered for tasks why `usd` or `tokens` cannot count its turns (`null` when they can), and `usd_refused` when a budget in dollars for it is refused. One of an account, a workflow, a workspace or a project has its `name` and `beside`, what tells it from another of that name (as in the usage; an account's or a workflow's id); one of a workspace or a project also `project` (its number) and `gone` |
| `POST /api/budgets` | Add one: `{"id", "scope", "measure", "limit", "period", "tz", "warn_at"}`. Without `id`, or with an empty one, it gets one, which the answer says (the `id` in its `budget`) |
| `POST /api/budgets/ID` | Change one; a key left out stays as it is |
| `POST /api/budgets/ID/remove` | Take one out of the file. The meter keeps what it counted |
| `POST /api/budgets/ID/allow` | `{"turns": N}`: let N more turns start past the limit in this period |
| `GET /api/usage` | The meter, added up (above). With `?org=ID`, the turns of that organization alone, and with `&workspace=ID` beside it those of one of its workspaces (`-`: of the projects in none, and of quick chats), by where each task's project is now; `GET /api/budgets?org=ID` leaves out the budgets that count another's, and says how many (`elsewhere`) |

In the record ([record.md](record.md) lists every action): `settings.budget.add`, `settings.budget.change` and `settings.budget.remove` and `budget.allow` by
`person`; `budget.warn`, `budget.stop`, `budget.pass` and `budget.unmeasured` by `workroom`, each with the budget,
what it had counted, its limit and period, the account, and who asked for the turn; and `budget.return` by
`workroom`, with the budget, its period, the turn whose program never started and the allowed turns left.

`workroom doctor` lists each budget, and warns of one in `usd` or `tokens` on an account whose program may not
report that.

## What a budget is not

- **Not a bill.** The dollars are what the agent programs report, and Claude Code's are its own estimate. What
  you are charged is between you and whoever you pay.
- **Not a hard cap.** A turn that has started runs to its end, and several items can have a turn running at once
  (as many as you allow: [agents.md](agents.md#how-many-turns-run-at-once)).
- **Not a plan's quota.** How much of a subscription is left is the program's to say
  ([agents.md](agents.md#accounts)); Workroom does not act on it.
- **Not checked for the page's own questions.** Asking a program for its version, its sign-in or its models calls
  no model and is not a turn.

## Checked so far

With stand-ins for the agent programs (`make test-flow`, the part `budgets`): the meter's rows, the warning once
in a period, the stop for a person's message and for a workflow's `start_agent`, allowed turns, a raised limit, a
budget for each item, and an ACP agent that reports no cost, a cost in another unit, and a cost in dollars. Period
arithmetic (month ends, time zones, days in which the clocks change) is in the unit tests. The part `cut_use`: a turn cut
by a stop and one cut by a restart keep their use and count against a budget, one that said nothing is not known, and a
turn after the program was started anew is counted in full. The stand-in for Claude Code counts as the real one does:
where its total begins, when it writes it down and how it answers `get_session_cost` were measured with version 2.1.354
against a stand-in for the model. Not checked: any of it with a real sign-in.
