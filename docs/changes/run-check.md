- An agent can run the project's check, or only the tests it is fixing, itself with Workroom's `run_check` tool:
  on its work copy as it is, in the check's sandbox (with the browsers and sandboxes you let the check use), and gets
  the result in the time those tests take. A failed check sends it the tests that failed, the errors and the last 30
  lines, not the whole output, and a long run's failures are named even when only its end is kept.
