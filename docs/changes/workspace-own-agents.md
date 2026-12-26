- A named agent or a workflow can be for one workspace, with `workspace: ID` in its file: it is then offered only in that
  workspace's projects. A workspace can say what its projects' new tasks get, with `agent: ID` and `workflow: ID` in its
  `workspace.md`; what a task or its project says itself comes first. Tasks under way go on as they are. Moving a project, a webhook's form and
  "Use for a project…" offer only what the project may use, and a move that is refused leaves the project as it was. You write these words
  in a text editor for now, and nothing on the page writes them: an earlier Workroom shows a file that has one as wrong and
  does not use it, so take them out before you go back to one ([docs/agents.md](docs/agents.md#a-workspaces-own)).
