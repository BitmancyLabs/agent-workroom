- A restart of Workroom no longer loses work under way, so an update can go out at any time instead of waiting for
  agents to be done. An agent's turn that a restart cuts (an update, a crash, Restart Workroom on the page) has its
  work brought back and committed as before, and now goes on by itself as soon as Workroom is up, in the same
  conversation, with what was asked; a turn a workflow started goes on as the workflow's, and what follows its end
  follows. A check a restart cuts runs again. The third turn in a row that restarts cut is left to you, with a
  notification, in case it is what stops Workroom. Restart Workroom is no longer refused while agents or checks run.
