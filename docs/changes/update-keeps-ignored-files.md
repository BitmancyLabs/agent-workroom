- An update no longer writes over a file that is only in the task's own copy. A file that an ignore rule leaves out (an
  `.env`, local settings) is in no commit, and when the project began to keep one of the same name, Update put the
  project's in its place for good and said nothing. Now Update stops before anything changes and names the file; so do a
  start that is pressed again and a task that is taken up again. Where the copy only moves on to the project's files, as
  in those two, a file with the same content stops nothing; a merge may be taken back, and would take the file with it.
