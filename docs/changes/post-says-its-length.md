- A POST that does not say how long it is, or that names `Transfer-Encoding` (a body sent in pieces), is refused with
  411 and the connection is closed. It was read as if it were empty, so its body was lost without a word. A length of 0
  is fine: the page, `workroom task` and `workroom service restart` send one. A script that calls `curl -X POST` with
  no `-d` sends no length: add `-d '{}'`. A webhook refused this way is counted on Schedules and webhooks, which says
  what its sender must change. The sign-in is now checked on every pull request with Latchwise's own check, which
  drives a running Workroom as a stranger would and found this.
