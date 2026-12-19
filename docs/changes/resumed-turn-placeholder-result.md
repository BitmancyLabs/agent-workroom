- A turn that resumes a stopped conversation no longer ends on the empty result Claude Code sends for its own
  housekeeping (a result with no model turn, after its "No response requested."): Workroom waits for the answer to
  the prompt, so a workflow step on a slow local model is no longer stopped with "the agent's last message was empty"
  before the model has answered. Words Claude Code writes itself show as a note, not as the agent's.
