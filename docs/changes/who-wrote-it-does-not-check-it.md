- **Who wrote the work does not check it, also when their turn was stopped.** A workflow's step with `independent_of: [build]`
  refused the agent whose turn was last done in `build`. An agent you stopped after it had written, or whose turn failed or
  was cut, could then approve its own work. Now every agent that changed the work in that step counts, however its turn
  ended, also where more than one wrote there and where the work could not be committed yet.
