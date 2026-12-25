- For contributors: this repository's own quick check (`scripts/quick_check.py`) runs what failed once more by itself and
  calls it a failure only when it fails again; what passes is named as a test to mend. What its sandbox lacks is no
  failure. It takes the tests nearest to a change, runs the slow unit tests of `workroom` only for what changed and what
  uses it, and names what it left for the full check: a change of one file ends in about a minute and a half instead of
  four ([docs/quick-check.md](docs/quick-check.md#this-repositorys-own))
