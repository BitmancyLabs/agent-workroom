- A restart of Workroom waits longer for a command that an earlier restart cut. A restart waits some minutes for
  running checks and other long commands and then cuts them, so a check longer than that wait was cut by every
  restart, and never ended where Workroom was updated often. The commands a restart cuts are now remembered: the
  next restart waits for the task's next command of that kind until it has ended by itself, up to 45 minutes from
  that command's start, and says so on the page and in `workroom service restart`. Only that command is waited for
  longer, and no new turn or long command starts meanwhile, as in any wait. A check as long as the cut one that
  ends, or a restart that waited that long in vain, ends the longer waits for that task. "Restart now", `--now` and
  `--at-most MINUTES` hold as before. `GET /api/restart` gives the later time as `until` and the usual one as
  `usual`, with `cut_before` on the item it waits longer for; the record's `workroom.restart` names in
  `waited_longer_for` the tasks it waited for past its time.
