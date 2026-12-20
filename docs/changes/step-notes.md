- A workflow step can say `show: [notes]`: its agent is told the last note kept in each step the item has been in,
  oldest first, each with its step and agent. A step that comes after planning, building and checking reads what
  each of them said last, not only the agent just before it.
