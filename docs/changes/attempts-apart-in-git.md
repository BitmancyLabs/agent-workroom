- Where one task is given to two or three agents, git keeps the attempts apart too. Until you have chosen one, no agent's
  git and no check's shows an attempt's branch but its own; after that the kept one is seen like any other task's. An
  agent that searches the raw git objects could still find another attempt, and one that runs without a sandbox can read
  whatever you can ([docs/agents.md](docs/agents.md#one-task-for-several-agents)).
