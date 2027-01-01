- Where your rules let agents run no commands, that holds for a command an agent hands to Workroom's `run_check` too; the
  project's own check still runs. Where a project's agents run with no sandbox and commands are on "ask", such a command
  is asked about like the agent's others: "Always allow" for the project lets commands that begin with the same words
  through from then on, and without an answer the agent goes on after nine minutes without it.
