- A new version that has to change Workroom's database keeps a copy of it first, and the page says so while it does.
  `workroom database copies` lists the copies, and `workroom database put-back NAME` goes back to one, after saying what
  would be lost. An older Workroom no longer opens a database that a newer one changed. Without room for the copy nothing
  is changed, and Workroom goes on by itself once there is room.
