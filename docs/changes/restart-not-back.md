- When Workroom does not come back after `workroom service restart`, the command now says what to do next, with the
  service's own name: look with `workroom service status`, and, if it was restarted many times within a few minutes so
  that the system has stopped starting it, the two commands that let it start again (`systemctl --user reset-failed`,
  then `workroom service start`). Before, it said only that Workroom had not answered for 120 seconds.
