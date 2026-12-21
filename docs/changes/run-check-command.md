- An agent program that takes no remote tools, such as Pi through its ACP adapter, can run the project's check or one test itself
  too: `run-check COMMAND` in its shell runs it in the check's sandbox and says how it ended, as `run_check` does for
  the others, and the agent is told of it.
