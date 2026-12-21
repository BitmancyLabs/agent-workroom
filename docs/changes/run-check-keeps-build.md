- The agent's run_check keeps what a run built in a folder the project ignores (`target/`, `dist/`) for its next
  run, so a build where nothing changed no longer starts again from nothing.
