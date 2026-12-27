- Where GitHub merges finished work by itself, a check that fails in its merge queue now goes back to the agent by itself
  once GitHub took the work out of the queue a second time, as a check that fails on the pull request does. The agent gets
  what the failed check wrote, and is told that the work was tested together with the newest version of the project. Where
  others' work was tested with it, the task waits for you as before, and now says so. And a task no longer says for a
  moment that GitHub does not merge it, just before GitHub does.
