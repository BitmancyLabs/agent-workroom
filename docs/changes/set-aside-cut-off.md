- Git commands no longer work in a task's folder that was set aside. Once the task was taken up again, a commit typed in
  the old folder landed on the task's branch, and `git add` there changed the new folder. What the folder's `.git` file
  held is beside it, in `.git-was`. Folders set aside before are cut off at the next start too, but for the submodules in
  them. A submodule with commits of its own no longer holds Discard back each time: its history is moved into its folder,
  where git goes on working. Where the project is on another disk that can't be done, and Discard is still refused until
  the commits are pushed. A folder that git can't read no longer loses such commits either: where they can't be moved they
  stay in the project's git folder, and the conversation says where.
