- In every template under New workflow, what you type to an item that waits for you now goes to an agent of that workflow: the
  planner, the builder, the writer, the researcher or the reviewer, with the question it answers. It went to the project's own
  agent, which could change the work with no plan and no second look. A message that moves an item this way
  (`comment: [{move_to: STEP}]`) also begins a new round of tries, as a button does, in the workflows you wrote yourself too:
  before, an item that had used up its tries came straight back and no agent saw your message. The graph calls such an arrow
  "your message". A workflow you made from a template earlier stays as it is; to change it, add a `comment` line to its
  waiting steps as the templates have ([docs/workflows.md](docs/workflows.md#templates-to-start-from)).
