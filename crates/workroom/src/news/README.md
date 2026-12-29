# The entries of What's new

A change that someone who used Workroom yesterday would notice on the page today adds **one new file here**:
`YYYY-MM-DD-SHORT-NAME.json`, in lower-case letters, digits and dashes. The program gathers every `.json` file in this
folder when it is built, so there is no list to add it to, and two pull requests never touch the same lines.

```json
{
  "date": "2026-12-21",
  "time": "23:19",
  "kind": "new",
  "title": "What is new, in a few words",
  "body": "What a person can do now, and where, in a sentence or two.",
  "open": "accounts",
  "moved": []
}
```

- The file's name without `.json` is the entry's id. Workroom remembers by it what it has told, so an entry already
  merged is never renamed: it would be told again.
- `date` and `time` are when you write the entry, in UTC: `date -u '+%Y-%m-%d %H:%M'` prints both. The page shows the
  day it was where the reader is.
- `kind` says what kind of change it is, for the person who reads it. Every entry has one:
  - `"new"`: something you could not do before
  - `"improved"`: something you had, now better
  - `"fixed"`: something that was broken
- `"highlight": true` marks one of the few big changes most people would want to read about. Leave the key out
  otherwise, which is nearly always. A day has at most three, and a day of small things has none; when yours would be
  the fourth, take it out of the smallest of them.
- `body` is also the text of a notification, which has a longest length; the check says when it is passed.
- `open` is the page address its "Open it" button goes to, or `""` for no button.
- `moved` says where things people knew have gone, each `{"was": "...", "now": "..."}`, or is `[]`.

## Versions

A new entry goes at the top of this folder: it is in no version yet. When a version is made, the entries that are here
move into a folder named for it, such as `0.0.1/`, with a `release.json` that says when it was made (UTC):

```json
{
  "version": "0.0.1",
  "date": "2026-12-22",
  "time": "09:30"
}
```

`version` is the folder's name. A moved entry keeps its file's name, so it keeps its id and is not told again. Two
entries of one name, wherever they lie, stop the build. So do a version's folder with no `release.json` and a folder
inside one.

## The order

Newest first: by `date`, then `time`, then id for two entries of the same minute. An entry says its own place, so the
order needs no shared list or number, and is the same in a build with no git history. An entry that is merged late
stands where its time puts it, which may be below one that was merged before it; it is still told after the update,
because that goes by id. Versions are ordered by their numbers, not as text: 0.0.10 is newer than 0.0.9.

Entries up to 2026-12-21 were one list before they were files. They have the time of the commit that added them, or
a somewhat later one where the list's order needed it.

`cargo test -p workroom news` checks every entry and every `release.json` (`engine/news.rs`), and says what to add
where one has no `kind`.
