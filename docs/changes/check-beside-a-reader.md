- A step of a workflow can do two things at once: while its agent reads the work, the project's own check runs on the
  same commit (`beside: [run_check]`, or the switch "Run the project's check at the same time" in the step's panel, for
  a step whose agent only reads, which has a switch now too). The item goes on once both have ended, by the check where
  it did not pass and by the agent's word where it did, and whoever works on it next is told both. The item's page says
  that both run, or that the check waits for room on the machine, and can stop the check alone ("Stop the check"), while
  Stop ends the agent's turn alone. Workflows that do not ask for it run as before.
