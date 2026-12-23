- The sandbox now closes a side door for every agent with a way out to the network: a program written with Node opens a
  debugger on `127.0.0.1:9229` when it gets the signal SIGUSR1, which any command of the same person could send and then
  use to have the agent itself make a request with its sign-in. Workroom now holds that port inside the sandbox before
  the agent begins, so the debugger cannot open there and a command cannot free it. It is harmless where the program is
  not Node or ends at the signal ([architecture.md](../architecture.md), [agents.md](../agents.md#who-gets-to-the-network)).
