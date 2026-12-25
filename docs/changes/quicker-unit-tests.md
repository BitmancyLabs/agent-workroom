- For contributors: the unit tests take about a third of the time they took, and every one still runs. Most of the time
  went into waiting for a lock around SQLite's count of its memory, which nothing here reads: SQLite is now built
  without it, for the installed program too, and optimised in a development build. `make test-checks` runs its files side
  by side. CI's run on `main` after a merge no longer tests again what the merge queue has just tested, unless the
  cache of built crates has to be filled anew.
