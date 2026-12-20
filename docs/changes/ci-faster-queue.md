- CI is faster for contributors: the merge queue no longer tests again a tree that already passed every job in its
  pull request's CI (`scripts/ci_tested_tree.py`), the flow checks run in two shares and the page checks in three, on
  runners of their own, longest first (`FLOW_SHARD`/`PAGE_SHARD`, timed in `crates/workroom/tests/durations.json`), and CI no longer reads
  packages.microsoft.com, whose refusals failed jobs. AGENTS.md now asks for the checks a change touches before a push,
  not the whole of `make ci`, which CI runs anyway.
