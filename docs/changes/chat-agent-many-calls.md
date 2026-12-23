- Model only: a model that asks for more than 64 tool calls in one answer gets each of them answered; those past
  the 64th ran together into one broken call. A server that gives its calls no ids, and an answer stopped while it
  asked for a tool, no longer leave a conversation that a strict server refuses. The program ends when Workroom
  goes away during a turn, where it stayed behind for ever. A model server that turns a path down with status 405
  is quoted with that number, not with 404.
