- Where GitHub merges finished work by itself and throws it out of its merge queue a second time, the work now joins the
  queue once more by itself if nothing that failed there names a file the task changed. Its agent is sent nothing,
  `workroom task wait` keeps waiting, and the conversation says what failed, with the lines under Details. A third time it
  goes back to the agent, or waits for you, as it did the second time before. This is part of **Run what failed in CI once
  more**, which is off unless you turn it on. Work whose checks did not end in the time the queue allows now joins it
  again as well: the first time always, the second time with that switch on.
