- While Claude Code works, no empty `.claude` folder appears inside a project's own folders any more. After a command that
  ended in another folder (`cd crates`), Claude Code made one there before its next command, and a build that takes
  every folder there for a part of the project stopped. Each of its commands now starts at the top of the task's copy.
