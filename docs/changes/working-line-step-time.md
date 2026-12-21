- The line that says what the agent does now also says how long the step still running has taken, beside the
  turn's time, so a long turn is not read as one step's time; Workroom's run_check reads as running tests in the
  check's sandbox, and a tool name in capitals (MCP) keeps them. A test that prints a lint's finding (`FAIL
  docs/a.md:1: ...`) no longer has it named as a failed test.
