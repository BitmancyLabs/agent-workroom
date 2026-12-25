- A workflow step can show its agent what changed since the step last looked at the item: `show: [since_last]` gives it
  the step's own last note and a patch of what the item changed since then, so an agent that reads the work a second time
  need not read all of it again. Newer work of the project that came in meanwhile is left out of the patch. No workflow
  has the word unless you write it ([docs/workflows.md](docs/workflows.md#what-a-step-shows-its-agent)).
