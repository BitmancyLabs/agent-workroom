- For contributors: the flow check no longer waits without end. A Workroom that prints a warning before the line
  for its page ends that start at once, with the words it printed (only the warning of a busy machine is let through,
  and said); before, the part waited for the end of that Workroom's output and the run said nothing until it was
  cancelled. Each part, and the first walk, also has a time limit, at which it says where it stood and clears away
  what it started (`FLOW_PART_LIMIT=SECONDS` sets another one for a slow machine).
