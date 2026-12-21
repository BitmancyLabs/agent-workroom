- An "always allow" given for one task can be taken back: the task's details list what was allowed for it alone, each
  with Take back, and the next such request asks again (`POST /api/tasks/ID/rules/RULE/remove`, `task_rules` in the
  task's view, `task.rule_removed` in the record).
