- An update no longer writes over a file that is only in the task's own copy. A file that an ignore rule leaves out (an
  `.env`, local settings) is in no commit, and when the project began to keep one of the same name, Update put the
  project's in its place for good and said nothing. Now Update stops before anything changes and names the file; so do a
  start that is pressed again and a task that is taken up again. A file with the same content stops nothing, also at
  Finish.
