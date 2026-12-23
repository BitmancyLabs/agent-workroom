- Restarts and updates no longer make Workroom give up on a long turn. A turn cut by a restart that was asked for, or
  by a stop Workroom was told of (its service stopped, a reboot), always goes on by itself; only three ends in a row
  that nobody asked for (a crash, a kill, a power cut) leave it to you, and then the page, the notification and
  `workroom task show` say that it needs you and why. A turn that a restart already cut is waited for longer, an hour
  at most in all (the new setting `restart.wait_longer_minutes`; 0 turns it off); new turns start as usual meanwhile,
  until the last `restart.wait_minutes`. `workroom service restart --at-most MINUTES` is the most one restart may take
  whatever runs; `--wait` stays the time in which no new turn starts. While a restart waits, each task it may cut says
  when, how often it was cut, and that it goes on by itself; the page and the command name the tasks waited for and
  until when. A turn that waits for your answer is not waited for longer; its agent is told after a cut which question
  went unanswered. An agent cut while it answered its team chat is asked again there. The project's command after
  Finish may run for an hour and twice the longest wait of a restart (three hours by default), not one hour, so that
  one that updates Workroom is not ended while it waits.
