- The line under the conversation no longer says the model is "reading the conversation so far" from the start of an
  ordinary wait: a model with the conversation in its cache answers in seconds. It says the turn waits for the model,
  and only on a model server of the person's own, after half a minute on a long conversation, adds that one no longer
  in its cache takes a while. A hosted model keeps the conversation cached, so a long wait there is not called a re-read.
- When the model thinks with its words hidden (Claude Code says only how much it has thought), the line says
  "thinking" as soon as it starts, so a long think no longer looks like a stalled wait.
- An agent kept ready from the last turn no longer shows "Agent started … resumed" with every message: nothing started.
