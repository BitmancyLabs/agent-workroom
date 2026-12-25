- A workspace can ask for more than its organization does. Its `workspace.md` may have an organization's limits (all but
  `sandbox.off`) and standing notes: `rules.commands: ask` there has the agents of its projects ask before each command, from
  the next request on, and the notes are told to the agent of each new task after the organization's. A limit only makes
  things stricter, and a project's settings show which one holds a value back. If a project names a workspace that is not
  there, cannot be used or is reached through a link, the strictest limits hold until that is mended: every rule is at least
  "Ask", and its agents reach no other item. An `org.md` may mark a limit as set for everyone (`rules.commands: only ask`).
  For now you write all of this in a text editor: the page does not set it yet.
