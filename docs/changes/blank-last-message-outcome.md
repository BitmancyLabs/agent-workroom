- A workflow step no longer stops with "the agent's last message was empty" when a model (local models through
  Claude Code especially) writes its answer and its `OUTCOME:` line and then ends its turn with an empty message:
  the outcome is read from the last words the model wrote. A turn with no words at all now says what the model did
  instead (only thinking, a tool call last, nothing), and a step asks its agent once more for its outcome before it
  waits for you (`ask_again` in the step, 1 when not said, 0 to turn it off).
