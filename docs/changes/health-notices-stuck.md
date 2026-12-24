- The health answer (`GET /api/health`, `workroom service status`) now notices when a part of Workroom is stuck so
  that new tasks, starts or schedules wait for ever while the page still opens. It says so after a minute, as a
  failed check named `work:starting`, with what to do: `workroom service restart --now`. Before, such a hang passed
  every check. `workroom service status` now also prints what to do for any check that says it.
