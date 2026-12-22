- Stop also ends what an agent's checks wait for: a check or quick check that waits, behind another one or for room on
  the machine, is not begun after it, and a quick check is ended from its first moment on. After a restart the runs of
  a task go on counting, so a new one no longer ends the unfinished line of an old one in the conversation. Finishing
  or discarding a task no longer holds up other tasks while the build its checks kept is deleted, and a quick check is
  not given new files in a build's folder inside `.claude/`. For contributors: `scripts/quick_check.py` names a Python
  test file whose tests were all skipped, and a change to `tests/install/service_live.py`, as not run.
