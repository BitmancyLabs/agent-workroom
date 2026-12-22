- A new flow part or page test is one new file, for contributors: `flow.py` finds its parts from the `flow_*.py` files,
  each test says in its own file how long it takes (`# seconds: N`) and, where its name does not, which files it fits
  (`# fits: FILE...`). Two changes that each add a test no longer meet in `tests/durations.json`, which is gone, or in
  `flow.py`. A `flow_*.py` file whose part cannot be found fails the run.
