- A check that runs in the project's CI **waits while GitHub has not begun its run**. GitHub makes a commit's run at
  once and begins it when a machine is free and no earlier run of the same branch goes first; until then the commit
  has no check. On a busy day that took longer than the 4 minutes Workroom gave a check to start, and the check ended
  with "no check of the project's CI started", as if the CI did not run on the branch at all, and the task waited for
  a person. Now a check that finds none after 4 minutes asks GitHub for the commit's runs. With one that has not
  ended it waits on, for as long as a check may take, and its task says that the check has not begun yet and what it waits
  for; the time a run may take counts from when its first check is there. With no run at all the check says, as
  before, that the CI must run on pushes to the branch. A wait for a machine that runs out ends with an error that
  says so, and Workroom asks GitHub to cancel the run, so that it does not hold a later check of the same task. A run
  that ended without a check (cancelled before it began) and a GitHub that does not say which runs there are each
  end the check with an error of their own, not with "no check started".
