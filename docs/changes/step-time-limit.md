- A workflow step can say `stall_after: 2h` and `on_stall: STEP`: an item that stays in the step that long with
  nothing running (no turn, no action) is moved to that step by the workflow, in the record as
  `workflow.stalled`. A running turn is never cut; the time counts from its end.
