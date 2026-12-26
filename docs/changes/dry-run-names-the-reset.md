- `workroom service install --dry-run` now names every command the install would run to set up and start a service that
  does not run yet, in order. It left out the one that sets back the system's count of the service's starts. Over a
  service that runs, the install still waits for running commands before the restart, which the dry run does not say.
