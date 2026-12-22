- An agent on a model server of your own, run by a launcher built on Pi, may write a reply of up to 16,384 tokens, or a
  quarter of the account's `context_tokens` when that is less. Before, it was left to the launcher, and one that stops
  at 4,096 cut a thinking model off, often before it had written a word
  ([docs/agents.md](docs/agents.md#pi)).
