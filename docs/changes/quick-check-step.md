- A step of a workflow can wait for the project's quick check: `run_quick_check`, alone in a step or beside an agent that
  only reads (`beside: [run_quick_check]`). The item goes on by `nothing-found`, `found` or `not-run`, and the next agent is
  told what was found. The step takes the quick check that ran after the turn, so nothing runs twice. It never stands for
  the project's check, which runs when the project's settings say ([docs/workflows.md](docs/workflows.md#the-quick-check-in-a-step)).
