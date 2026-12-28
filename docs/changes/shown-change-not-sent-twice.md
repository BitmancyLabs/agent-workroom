- After a restart of Workroom, an agent whose step had shown it the item's change (`show: [diff]` or `[since_last]`) is
  no longer sent that change a second time in the same conversation. It is told the command that prints it instead. Where
  the agent may not run that command without asking, as in a step that only reads, it is sent the whole request as before.
