- A project's check in its own CI goes on after Workroom was restarted in the middle of one. The cut-off check left its
  branch on the remote, and the next one wrote over it, which a push check that refuses to rewrite branches stopped:
  the task was left with no result. The runs of the same files are now read on instead of started again; a left-over
  branch with other files is deleted first, and nothing is ever written over.
