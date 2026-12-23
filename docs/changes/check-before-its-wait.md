- An item whose workflow waits for the project's check (`run_check`) is no longer told "Not sent to the agent" beside a
  failed check, nor is its project's coordinator told of it, when the check was so quick that it ended before the item
  had come into the step that waits for it.
