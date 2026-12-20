- A failed check goes back to the agent by itself: Workroom sends it the command, the tests the output names as
  failed (cargo, pytest, Go, Jest and Vitest, TAP, RSpec, or a compiler's errors) and the end of what it printed, and
  the agent fixes the work; the check runs again on its next commit. Up to the project's number of times in a row (2
  unless set; 0 never); your message starts the count again. A failed check's line in the conversation names the
  failed tests, says where the check is set, and has Send it to the agent to fix when Workroom did not send it.
- A project's check may use sandboxes of its own and this machine's Playwright browsers, each when you turn it on in
  the project's settings (`needs` in `POST /api/projects/N/check-command`). It still has no network and no sign-in.
- Agents are told that the check verifies the work and not to ask you to run tests or checks.
