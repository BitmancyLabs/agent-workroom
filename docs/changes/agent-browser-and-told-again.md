- When a project's check uses a browser, the task's agent gets this machine's Playwright browsers in its own sandbox
  too, so it can drive a page as the check does, and an agent working in an older conversation is told what changed
  in how the project's work is checked (such as the run_check tool). The page tests pass over Ubuntu's stand-in for
  the chromium snap, which cannot start in a sandbox, and say what to install instead.
