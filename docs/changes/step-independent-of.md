- A workflow step can say `independent_of: [build]`: the agent that takes a turn in it must be another named agent
  than the one whose turn last ended in `build`, on another model where both are known, so one agent or one model
  does not check its own work. A refused start leaves the item waiting for you with why. Nothing is checked in a
  workflow that does not say it.
