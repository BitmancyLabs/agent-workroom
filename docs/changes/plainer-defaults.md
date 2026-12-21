- A new agent, and an example workflow's agents, run as your default login when it is signed in (or is the account you
  named for new work), else as the first login you are signed in to; Claude Code is no longer picked only because it
  is Workroom's starting kind.
- Reading other sessions (`sessions.reach`) now defaults to `project`: agents read their own project's tasks only.
  Reading across a goal's projects (`goal`) is something you turn on. Narrowing from `goal` to `project`, for messages
  or for reading, does not ask "Before you start" again.
- A project's check settings say right under the command what a failure leads to ("Agent tries up to 2 more times
  (the default)"), that each try uses your agent's usage, and the project page's check card says it too.
- A plain folder kept by Workroom never looks at a remote: `base.check_remote` applies to git projects only, and
  Update from the base is refused for a plain folder in plain words.
