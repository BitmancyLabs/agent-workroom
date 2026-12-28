- After a restart of Workroom, an agent that may not run `git diff` without asking, as in a step that only reads, is no
  longer sent the item's change a second time either: it is told a file in its working folder that holds the change as
  it was shown.
