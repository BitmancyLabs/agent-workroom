- A project's own tests that make a git repository of their own (a `git init` in a temporary folder) now work in an
  agent's sandbox. The read-only view of the task's history is named by a `.git` file at the top of the work copy,
  as a check's already was, instead of a setting that sent every git command in the sandbox to it.
