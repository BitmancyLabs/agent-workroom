- The limits on checks and agents follow your computer and your projects, not one kind of project. A check, its setup and
  a check an agent asks for may take an hour, where a check had 15 minutes and a setup 10, and
  `machine.command_minutes` says another time or none; a check in the project's CI is waited for as long. An agent with
  its commands, or a check, may hold half of the computer's memory, where it was 4 GB on every computer, and
  `machine.sandbox_memory` says another number or none. A workflow's command may be given up to a day. A clone and a
  download of packages have an hour for a slow line, where they had 10 minutes. Workroom now looks after a twentieth of
  the disk, 5 to 20 GB (it was a tenth, up to 50), so a laptop that is nearly full keeps its builds
  ([docs/agents.md](docs/agents.md)).
