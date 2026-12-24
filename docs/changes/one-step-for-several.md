- The project's step for several finished tasks no longer waits for one task whose own step takes long: it runs for
  those that are ready, and the others are in the next run. "Finished tasks wait while it runs" in the project's
  settings can be switched off for a command that takes a named version and not the files in the folder: others then go
  in meanwhile, and a run that fails stops nobody, as the next one is for its tasks too
  ([docs/architecture.md](docs/architecture.md#the-path-of-a-task)).
