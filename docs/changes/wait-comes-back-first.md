- An agent that waits for one of its runs (`wait_for`) now also gets its answer when another run it asked for in the same
  turn has ended without passing, and is told which one. So a run that fails while several waits are open no longer stands
  unread until the longest of them is over. A run that passed, or a quick check that found nothing, wakes no other wait.
