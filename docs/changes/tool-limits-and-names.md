- Workroom's own tools take what an agent plainly meant and say their limits: a project's memory holds 200 files instead
  of 40 (past 40, a new file reminds the agent to keep one file per subject, and the start of a turn names at most the
  40 changed last, counting the rest), `memory_read`, `memory_write` and `memory_delete` accept `file` in place of
  `name` (refusing both when they differ), `run_check` names its 2000-byte command limit in its description and refusal
  with the way out, `wait_for` looks for up to 10 seconds (within its own `seconds`) for a run one or two above the
  newest, and the offline hint matches whole words only so Python's `FileNotFoundError` and `ModuleNotFoundError` are
  no longer mistaken for network errors.
