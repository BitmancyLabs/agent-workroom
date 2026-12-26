- Workroom's database grows more slowly. The raw lines it keeps of agents' programs for 30 days, to look into a turn by
  hand, now keep a long text (the file as it was before an edit, a file that was read, all that a command printed) by
  its first and last 2 KB. On a busy install those texts were most of the database, and every backup held them again.
  A task's conversation and the record are as before, and lines kept earlier are not touched.
