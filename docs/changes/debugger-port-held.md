- For an agent with a way out to the network, the sandbox now holds the Node debugger's port (`127.0.0.1:9229`) before
  the agent starts, so a command cannot open the debugger with a signal and ride the agent's sign-in out. A side effect:
  in an agent's own shell `node --inspect` (and `--inspect-brk`, `--inspect-wait`) can no longer open the debugger on
  9229 and runs on without it; give the program another port (`--inspect=0` or `--inspect=<port>`) to debug it.
