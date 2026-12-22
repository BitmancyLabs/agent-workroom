# The entries of What's new

A change that someone who used Workroom yesterday would notice on the page today adds **one new file here**:
`YYYY-MM-DD-SHORT-NAME.json`. The program gathers every `.json` file in this folder when it is built, so there is no
list to add it to, and two pull requests never touch the same lines.

```json
{
  "date": "2026-12-21",
  "time": "23:19",
  "title": "What is new, in a few words",
  "body": "What a person can do now, and where, in a sentence or two.",
  "open": "accounts",
  "moved": []
}
```

- The file's name without `.json` is the entry's id. Workroom remembers by it what it has told, so an entry already
  merged is never renamed: it would be told again.
- `date` and `time` are when you write the entry, in UTC: `date -u '+%Y-%m-%d %H:%M'` prints both. The page shows the
  date.
- `body` is also the text of a notification, which has a longest length; the check says when it is passed.
- `open` is the page address its "Open it" button goes to, or `""` for no button.
- `moved` says where things people knew have gone, each `{"was": "...", "now": "..."}`, or is `[]`.

## The order

Newest first: by `date`, then `time`, then id for two entries of the same minute. An entry says its own place, so the
order needs no shared list or number, and is the same in a build with no git history. An entry that is merged late
stands where its time puts it, which may be below one that was merged before it; it is still told after the update,
because that goes by id.

Entries up to 2026-12-21 were one list before they were files. They have the time of the commit that added them, or
a somewhat later one where the list's order needed it.

`cargo test -p workroom news` checks every entry (`engine/news.rs`).
