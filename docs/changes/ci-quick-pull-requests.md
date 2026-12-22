- For contributors: a pull request now runs only the quick part of CI (the text and secret checks, lint, the unit
  tests, licences: one job, about three minutes), and the merge queue runs every check once, on the pull request
  merged with `main`. Until now a pull request ran everything on every push and the queue ran it again whenever `main`
  had moved, so one change was tested in full three times and more, and with many pull requests open every job waited
  for a free runner. `gh workflow run ci.yml --ref BRANCH` starts a full run on a branch by hand; a repository
  without a merge queue sets the Actions variable `CI_PULL_REQUESTS` to `full` (docs/publishing.md). The queue no
  longer leaves out a tree its pull request's run had passed (`scripts/ci_tested_tree.py` is gone): no pull request
  run tests in full any more, so none can vouch.
