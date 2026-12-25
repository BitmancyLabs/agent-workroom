- When the project's check fails at Finish, an item on a workflow of your own can go back through its steps, so that a
  review sees what was mended before you finish again. Name an outcome `failed` on the workflow's last step
  (`outcomes: {failed: build}`): the item goes there, the agent of that step gets what failed, and the conversation says
  why it moved. Without that outcome the agent mends the work in place, as before.
