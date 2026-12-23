- When the computer runs short of memory, commands that hold a lot of it stand still where they are, the newest first,
  and go on by themselves when there is room: Workroom's own (checks, setups, workflows' commands) and what agents run
  from their shell. Nothing is ended, the oldest always goes on, agents themselves are not paused, and the task says so.
  The floor is `machine.pause_below` (a twentieth of the memory when not set, at least 1 GB and at most 4; 0: never).
