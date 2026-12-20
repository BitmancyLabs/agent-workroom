- Fixes for what stopped an agent from finishing real work: a folder the person shares while a turn runs is said to
  the agent when that turn ends and starts the next one, never into the running turn whose sandbox does not hold it;
  Claude Code is given `/opt/ref` as a working folder, so its file tools read shared folders; every sandbox has
  an empty `/var/tmp` of its own, as `/tmp`; and the agent is told what the project's setup, check and Finish do, that it
  does not push or open pull requests itself, and that a command or test that makes a git repository of its own runs
  without `GIT_DIR`.
