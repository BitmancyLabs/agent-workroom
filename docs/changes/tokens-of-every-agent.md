- The tokens of Antigravity, Copilot, Hermes and Pi are counted, as Claude Code's are, with those read from and written to
  the cache kept apart, and also in a turn that was cut where the program had said them by then. A model asked with no agent
  program has its cached tokens counted, and on Anthropic's Messages API all it wrote. Usage and budgets shows tokens in and
  cache written too, and lists which turns' tokens or cost are not known and why, as `workroom usage` and `GET /api/usage`
  (`not_known`) do ([docs/budgets.md](docs/budgets.md#the-meter)). A budget in tokens now counts these agents' turns. A turn
  of Claude Code that was stopped or cut just after its answer keeps the exact cost, not the rounded one.
