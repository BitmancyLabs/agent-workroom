- A project can name the files that a command writes (a built page, a lock file, a picture made from a drawing) and that
  command, in its settings under Files a command writes. When a task and the project both changed one of them, Update
  and Finish combine everything else and Workroom runs the command itself, in a sandbox with no network, and takes
  those files from it: no agent turn, and one sentence in the conversation. When other files clash too, the agent is
  asked about those only. Files the command changes beside the named ones are left out, and the conversation says so.
  When the command fails, nothing is half done: it goes on as before, and says why.
