- Finishing a task no longer writes over a file of yours that git leaves out (an ignore rule covers it, such as `.env`
  or private notes) when the task made a file of the same name. Git does that without a word, and such a file is in no
  commit, so it was gone. Finish, Keep the work and its undo, and Update main now stop first, name the file and change
  nothing: move or rename yours, then go on. It was so in plain folders and in git projects.
