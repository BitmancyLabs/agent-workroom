- A project can have a setup: one command of the person's (`npm ci`, `pnpm install --offline`) that Workroom runs on a
  task's work copy before the agent starts in a new sandbox, in a sandbox of its own with the project's tools and
  read-only folders, no network and no sign-in. What it installs is in the agent's work copy from its first turn. One
  that fails is said in the conversation and the record, and the agent starts without it. Adding a project with a lock
  file names the setup to use. Set it in the project's settings, or `POST /api/projects/N/setup`.
