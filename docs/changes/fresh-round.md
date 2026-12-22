- In a workflow with a limit on tries (`max_visits`), your decision starts a fresh round. An item that had used up its
  tries came to you, and "build again" built it once and brought it straight back, untested, because the steps after
  the build had no tries left. Now an outcome you choose, a move by hand (Run this step again too) and a message that
  reopens a finished item give every step its full number of tries again; a comment, a schedule and anything the
  workflow or an agent does do not. The limit holds inside each round, and the limit of 100 moves in an item's life
  is as it was. When a limit brings an item to you, it says in plain words which step it kept coming back to, how
  many tries that had, and what went wrong the last time: what the test wrote, or what the checker wrote. The record
  keeps counting every time a step ran, and says which moves and reopenings began a round (`fresh_round`).
  A message that reopens a finished item also no longer takes it back to a step that only runs a command, such as the
  tests, where nobody took its work further: it goes to the step where an agent does the work.
