- Only the agent program itself connects to the places on its network list now. A connection of a command an agent runs,
  or of a tool that is a program, could carry somebody else's sign-in, so it is refused, also at a remote tool's address;
  until now only Claude Code's commands were held back. What this does not stop is listed in docs/agents.md. If your work needs one of them to reach a place, such as a
  package site, add it to the new setting `agent.commands_egress` (Settings, Network: "Places commands and tool programs
  may reach"), for this computer or one project. It is empty by default, and "Before you start" asks again when you add
  to it. A place that is on `agent.egress` only for commands does nothing for them any more; the buttons for npm, Python
  and Rust packages stand under the new setting. Accounts on a model server of your own, or with an API key, are as
  before. "Before you start" says all this without asking again, since agents can only do less.
  An agent program that is only a launcher of the real one (`npx`, a wrapper script without `exec`) can no longer connect:
  Accounts says so, and so does a turn, with the program to name instead. A prompt is not sent to Copilot CLI when a file
  of the project (`.mcp.json`, `.github/mcp.json`, an HTTP hook, a custom agent) would make Copilot itself connect to a
  place on its network list: add the tool on the Tools page instead.
