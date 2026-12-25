- Restarting Workroom's service many times in a row, for example while trying settings, no longer leaves it down. The
  system stops starting a service that was started five times within two minutes, and it counted the starts you asked
  for too. `workroom service restart`, `start` and `install` now set that count back first. A Workroom that keeps
  failing at its start is still given up after five tries.
