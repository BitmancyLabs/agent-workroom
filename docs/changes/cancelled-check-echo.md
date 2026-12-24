- A check that runs in the project's CI: when a job was cancelled (by a time limit or by a person) and a job that only
  reports whether all the others passed failed because of it, the check is no longer a failed check that an agent is
  sent to repair. It is an error for the person, as a cancelled job alone always was, and says which job did not run
  to its end and which failed once the others were over. A job is taken for such a report when it belongs to the same
  run of the workflow, began when the cancelled one and all the others were over, and failed within two minutes; its
  page is shown, in case it has a reason of its own. A failure of the code's own decides the check as before, and
  only its log goes to the agent.
