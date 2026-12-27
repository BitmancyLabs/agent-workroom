- Finish and Discard no longer delete work in a task's folder that git doesn't save. That is a folder nobody may open, and
  a git repository somebody made or cloned in there with commits or changes that are nowhere else: the project would have
  got only a link to it. Finish brings the work in as before, leaves the task's folder where it is, and names what is in it
  and why; once that is taken out, the folder is removed as usual. Discard is refused with the same reason, and pressed
  again it sets the folder aside with everything in it. For a submodule with commits of its own it is refused each time,
  as their history is not in that folder: push them, or take the folder out. Workroom's own git also no longer starts
  anything that the settings of a repository inside a task's folder name. So a changed file inside such a repository is no
  longer counted as a change of the task's; a new commit in it still is.
