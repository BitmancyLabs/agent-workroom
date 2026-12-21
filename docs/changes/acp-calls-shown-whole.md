- A tool call that an agent names before it knows what it does (Pi's adapter sends `bash` or `read` first and the
  command or the file in updates) is shown with the command or the file, once, and a command's answer is what it
  printed, where the agent sends that only as terminal output. Such steps read as "Ran python3" or "Read
  src/app.py", not "Bash" or "Read".
