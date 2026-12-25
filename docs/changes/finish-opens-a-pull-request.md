- A project with a copy on GitHub can have its finished work go in through a pull request (project settings, How finished
  work goes in; off unless you turn it on). Finish shows the repository, the title and the change, and sends what you
  read as one commit in your name. The project folder stays as it is until somebody merges the pull request there; then
  the work comes in, the command after Finish runs, and the task is finished by itself. The next task does not wait
  for it. The task says when a check fails there, changes are asked for, newer work is in its way or it is closed, and
  finishing it again adds to the same pull request. Workroom never merges anything online. `workroom task finish` says
  what it would send first, and sends it with `--online REPOSITORY`.
