- In an agent's own `git status`, `.idea` and `.vscode` no longer show as new files while a command runs. The agent
  program's command sandbox puts something of its own at these names, and Workroom's list of them matched folders
  only, where a project without such a folder gets a file there. A check of the project that reads new files (this
  repository's `make public` does) failed on them in an agent's shell. Also, the tests of the public-text check no
  longer print their planted findings as `FAIL` lines into a test run that passed.
