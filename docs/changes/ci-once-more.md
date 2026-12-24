- A project whose check runs in its own CI on GitHub can have the CI run what failed once more before the check
  counts as failed: **Run what failed in CI once more** in the project's check settings, off unless you turn it on
  (`ci_again` in `POST /api/projects/N/check-command`). It is for tests that fail now and then without a fault in
  the work. A failed job whose lines name a file the task changed still counts at once. One that names none is run
  once more, once every other check of the commit has ended, and the second time decides. A check that passes then
  has passed and says "only the second time", with what failed the first time, in the conversation and in the
  check's output. One that fails again says both times. It costs time: every check of the commit is waited for
  before the ask, the second run takes its own, and a real fault that names no changed file reaches the agent
  only after it. Both runs together have the check's 45 minutes.
