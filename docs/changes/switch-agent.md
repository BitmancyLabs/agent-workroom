- Every task has an Agent menu beside the model in its reply box: switch it to another agent or account whenever no turn
  runs. When a turn fails because the account is used up or not signed in, the task says so above the reply box and
  offers the switch there; "Switch and go on" hands the new agent the request at once. An agent that takes a task over
  is now told what the task is, also after a move by `agent.fallback`. A failed check is no longer sent to an agent whose
  account can do no more. A model an agent lists twice (GitHub Copilot's "Auto") is offered once.
