- Switching organization switches the whole page. The side column, the Overview, Tasks, the board and the project menus of
  New task and of a new webhook listed every organization's projects whichever was open; now they list the open one's,
  and a project added while an organization is open is put in it (`"org"` in `POST /api/projects`). What waits on you
  still shows from all of them and says whose it is, the switcher counts it, and opening a task or a project of another
  organization opens that organization. With one organization there is no switcher; Settings says where to add another.
