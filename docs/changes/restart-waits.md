- A restart of Workroom, such as for an update, waits for running work. From when it is asked for (`workroom service
  restart`, `service install` over a running service, Restart Workroom on the page) no new turn starts; running turns,
  checks and workflow commands come to their end; and Workroom restarts when nothing is left, or after 15 minutes at
  most (the new setting `restart.wait_minutes`, or `--wait MINUTES`). Messages, task starts and workflow steps that
  come meanwhile are kept and start after it. The page says that an update is waiting, for which tasks and until when,
  with Restart now and Don't restart. A turn that is still cut is told why, in its conversation and to its agent, and
  goes on by itself. A turn whose files are still being copied counts as running, for a restart and for Stop, which
  used to answer that nothing was running and let it start. `workroom service restart --now` does not wait. This reverses the earlier rule that an update
  never waits for agents.
