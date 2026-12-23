- A check or a test run that an agent asks for is no longer ended after 9 minutes: it may take as long as the project's own
  check (15 minutes, 45 when the check may start sandboxes or browsers), so a busy computer no longer throws away a run
  that was nearly done. One that prints nothing for 10 minutes is ended as stuck, and the agent is told so and why. Stop,
  Finish and Discard now end such a run too, instead of leaving it to hold a place on the computer.
