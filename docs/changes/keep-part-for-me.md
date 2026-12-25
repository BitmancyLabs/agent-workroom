- You can keep part of a subscription for yourself: "Keep part of it for me" on an account's row on the Accounts page
  (`agent.keep_for_me`, off until set). Once one of the plan's limits is used up to that part, turns you did not ask for
  (a workflow's step, a schedule, a webhook, another agent's message, a failed check sent back) wait in line and start
  by themselves when the limit resets; what you write or start goes ahead, and you can let one go. This reverses an
  earlier choice: until now nothing acted on how much of a plan is used
  ([docs/agents.md](docs/agents.md#keep-part-of-a-plan-for-yourself)).
