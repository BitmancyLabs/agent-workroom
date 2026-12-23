- An agent's test run no longer tries old code after a file was changed and put back, or changed while the run before was
  still going. In a project whose build tool goes by the times of files (`make`, Cargo and most others) such a file looked
  older than what was built, so a test could pass, or fail, on code that was not there any more. The project's own check
  was never touched by this ([ready-build.md](docs/ready-build.md#what-a-tasks-own-test-runs-built)).
