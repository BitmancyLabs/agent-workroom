- Antigravity CLI turns that end because the account's plan is used up (a single short `end_turn` line starting with
  `⚠`) now rest the account until its limit resets, just like Claude Code: Workroom checks `agy usage --json` anew
  (resting the whole account when a limit the turn's model draws on is at least 98% used and has not reset), or falls
  back to "quota reached" and the line's "Resets in ..." time. The warning line is kept out of the agent's last reply
  and the turn's result, no outcome is asked for, and the cut turn goes on by itself after the reset.
