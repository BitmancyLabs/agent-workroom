- A restart of Workroom, such as for an update, now waits for running commands and not for turns. It waits for the
  checks and the build or test commands that run when it is asked for, 10 minutes at most (the setting
  `restart.wait_minutes`, on the page "How long an update waits for running commands"; `--wait MINUTES` for one restart,
  `--at-most MINUTES` as a cap; 0 does not wait). Until then no new turn starts and no new command that takes long: an
  agent that asks for one stands in line and is told why. When the last such command has ended, Workroom restarts; a
  turn that still runs is cut then and goes on by itself, as before. With no such command running it restarts at once.
  A workflow's own command is the exception: nothing of a workflow is run again after a restart, so one that comes due
  during the wait still starts and is waited for. The result of an agent's check or quick check that ended just
  before the restart is not lost: `wait_for` gives it afterwards, from what the conversation kept of it.
  The page's line, `workroom service restart` and `workroom task show` say which tasks' commands are waited for and
  which tasks at work are not. This reverses two earlier choices: that a restart waits for running turns, and that a
  turn cut before is waited for longer. Long turns made that wait cost every update up to an hour and still cut the
  commands inside them, which is where the lost time was. The setting `restart.wait_longer_minutes` is retired: a
  settings file that still has it is read, and it does nothing.
