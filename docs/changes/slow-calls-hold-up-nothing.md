- Something slow that an agent asks Workroom for no longer holds up the quick things it asks for at the same time. A
  check of its own (`run_check`) and a wait for another agent's answer (`send_message` with `wait_seconds`) go on by
  themselves after a few seconds, and the agent gets the result with a new tool, `wait_for`. A second check asked for
  while one goes is not refused any more: it waits in line, and the agent is told so at once, and for what.
