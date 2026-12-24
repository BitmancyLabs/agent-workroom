- While a model server of your own is off or still loads its model, tasks and quick chats that need it wait in line, say
  so, and start by themselves once it answers. A turn that the server cut starts again with its request, three runs at
  most; with `agent.fallback` the task goes on elsewhere meanwhile ([agents.md](../agents.md#when-your-model-server-is-off)).
