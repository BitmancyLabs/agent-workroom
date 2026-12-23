- A workflow's `run_command` whose kept build output has grown past what a sandbox takes no longer stops the item with
  "could not be run": what was kept goes, and the command runs once more on the commit alone, as the project's check does.
