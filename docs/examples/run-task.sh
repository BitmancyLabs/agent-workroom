#!/bin/sh
# Start a task, wait for it, and finish it when its work is there. Needs jq.
# usage: run-task.sh PROJECT TEXT
task=$(workroom task start "$2" --project "$1" --json) || exit 1
id=$(printf '%s\n' "$task" | jq .id)

workroom task wait "$id" --timeout 3600
case $? in
  0) workroom task finish "$id" ;;
  3) echo "Task $id needs you: workroom task show $id" >&2; exit 3 ;;
  4) echo "Task $id is not known to be done after an hour: workroom task show $id" >&2; exit 4 ;;
  *) workroom task show "$id" >&2; exit 1 ;;
esac
