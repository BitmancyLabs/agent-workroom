- A check in the project's CI is **no longer out of time while its jobs only wait for a free machine**, or for other
  runs to go first. The limit (`machine.command_minutes`, an hour unless you change it) is now for the time the jobs run.
  The wait has a limit of its own, six hours in all; the error then says that the check waited there, and for what.
  When nothing of a check has run for 4 minutes and something is left, its task says once that it waits.
  When either time runs out, Workroom asks GitHub to cancel the jobs that are left, so that they hold no machine.
