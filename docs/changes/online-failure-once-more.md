- **Run what failed in CI once more**, in a project's check settings, now also holds for a check that fails later, on the
  pull request that finished work went online in. When none of its lines names a file the task changed, GitHub is asked
  once to run what failed again, and until that has ended the task says so and waits: its agent is sent nothing, and
  `workroom task wait` waits too. If it passes then, the work goes on as if it had passed at once, and the conversation
  says that it was the second time. If it fails again, or GitHub refuses, it goes back to the agent as before. The switch
  is off unless you turn it on, and needs the check to run in the project's CI.
