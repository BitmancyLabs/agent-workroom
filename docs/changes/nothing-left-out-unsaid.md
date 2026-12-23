- In a plain folder (one whose history Workroom keeps), a folder of yours called `target`, `node_modules` or
  `__pycache__` is no longer left out of Workroom's history and of agents' copies without a word. What is in a folder now
  decides, not its name: only what a tool made (cargo's and Maven's builds, installed packages, Python's compiled files)
  stays out, now also in a program further down in the folder. Files that were left out so far come in with the next
  task, with nothing for you to do, and an older task's Update or Finish removes none of them. What is still left out is
  named on the project's page, also what a `.gitignore` of the folder's own leaves out and a git repository inside it
  (`GET /api/projects/ID/left-out`), with a word on what to do about a file of your own in a tool's folder. A program
  built inside a `target` of your own is left out by itself, not your folder with it. A tool's folder in which the
  history holds a file already stays out as well, but for that file, whose changes are still saved. A task's commits, the search of a model with Workroom's own tools and the look for
  pinned parts go by the same rule, and the count shown when a folder is added is of what is really taken in.
