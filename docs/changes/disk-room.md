- Workroom keeps room free on the disk. While less than `machine.free_disk` is free (a tenth of the disk when not set, at
  least 5 GB and at most 50), it removes what its own test runs built for tasks nobody works on, the one that has been
  still the longest first, and stops when there is enough. What a task keeps goes after `machine.builds_days` days without
  anything in it (7), and what ended or archived tasks and cut-off runs left goes at the daily look. The build files in the
  copy of a finished task that stays for an unsaved file go too, and the task says where that copy is. Nothing a person or
  an agent wrote is touched. When there is still too little room, a new task says how much is free and which tasks hold the
  most, with a button for each.
