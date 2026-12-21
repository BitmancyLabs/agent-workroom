- Finish puts a task on the project's base branch as one commit, with the person's name on it and each agent
  named in a `Co-Authored-By` line, rather than merge in a commit for each of the agent's turns. What one turn
  wrote and a later one took away (a scratch folder, a file with a secret in it) no longer stays in the project's
  history. The task's own commits stay readable in Workroom and are never on a branch, so no push takes them.
