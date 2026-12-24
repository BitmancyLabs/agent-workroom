- **Run what failed in CI once more** no longer takes an ordinary word in a test's line for a changed file. A task
  that changed `docs/record.md` was refused its second run because a line of a test that had passed held the word
  "record", and the check said the lines named that file. A file is now named by its whole name, or by its name
  without the ending when that has six letters or more and is a made-up name (`check_ci`, `pages-task`, `TaskView`)
  or is joined to another name, as in a path (`engine::restart::tests`, `app.restart`, `restart.test.ts`,
  `src/restart`). Found at the first real checks with the setting on.
