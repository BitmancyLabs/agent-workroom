- "Passed" now means that nothing in the command failed. Every part counts, each program of a pipe and each command of a
  row, in the project's check, an agent's own runs, the quick check, the setup, the command after Finish and a
  workflow's `bash -c`: `make test | tee log` fails when the tests fail, and the part that failed is named. A check that
  always passed may fail now for that reason; it says so, and `PART || true` allows a part to fail. A `grep`
  that finds nothing is no failure, also in `n=$(grep -c TODO *.md)`. The
  project's check goes by that alone, and what its output names as failed is told beside a pass. Where not every part
  could be judged, or an agent's own command says that nothing was tested or names a failure, the page has a mark of its
  own, "not known whether it passed". `run-check` ends with 3 for it, `workroom task` calls it `check_unsure`
  ([architecture.md](docs/architecture.md)).
