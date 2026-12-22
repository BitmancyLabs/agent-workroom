- Claude Code can run commands again where bubblewrap is 0.8.0 or newer, such as on Ubuntu 24.04. It puts each command in
  a sandbox of its own, and Workroom's sandbox did not let it make one. Claude Code's sandbox, and no other agent's, is
  now started without bubblewrap's `--disable-userns`; `docs/architecture.md` says what that gives up. `workroom doctor`,
  `workroom setup` and the page's setup try such a sandbox when Claude Code is on offer. Where it cannot start, they say
  that Claude Code can't run commands on this computer, and what to do, also when Ubuntu's own AppArmor profile for
  bubblewrap is what stops it. It stops setup only where Claude Code is the only agent on offer.
  The trials of a sandbox that `workroom start` makes have a time limit now, so one that hangs no longer keeps the page
  from opening without a word.
