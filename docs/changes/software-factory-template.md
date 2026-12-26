- New workflow offers one more template, **Software factory**: an agent sorts each request, small ones are built at once and
  big ones are planned for your approval first, the project's check runs, and another agent tries the work out before it
  comes to you. Like every template it is written into your organization as ordinary files to change
  ([docs/workflows.md](docs/workflows.md#templates-to-start-from)). For it, a step that waits for the project's check
  (`run_check`) and names an outcome `not-run` now follows it in a project that has no check. Before, the item stopped
  there. A step that does not name it stops the item as before.
