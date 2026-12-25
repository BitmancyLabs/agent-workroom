- A check that runs in the project's CI **says that it reads on** after a restart of Workroom, and shows the whole
  run's time. The CI does not stop when Workroom does, and the check that begins afterwards only reads what is there;
  its task said "it runs again" all the same, and showed the time since the restart as the check's time (a minute for
  a run of eighteen). The task now says that Workroom reads on and does not start the check a second time, the
  check's output says that an earlier check pushed the commit it read, and, where the runs came to an end, the time
  shown counts from when that commit was made to when they ended, after several restarts too. Where the pushed commit
  is gone from the remote, or the work has changed, the check runs again and says so, as before. A task that changes
  several projects still says "it runs again". The record keeps what the check that read on itself took.
