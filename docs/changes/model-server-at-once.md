- A model server of your own (llama.cpp's) is asked how many requests it answers at once and the room each gets
  (`GET /props`: `total_slots`, `n_ctx`). Accounts says so on its row, and warns when an account's `context_tokens` is
  more than that room. An agent on it is told whether helpers it starts run beside it or take turns, and a task that
  starts while other tasks' turns already use all of it tells its person it will be slower, naming them (once a task).
  The server is now asked with `autoload=false`, so a llama.cpp router answers only of a model it has loaded instead of
  loading one to answer.
