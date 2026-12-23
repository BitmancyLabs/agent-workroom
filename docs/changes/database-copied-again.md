- After `workroom database put-back`, a Workroom that waited for it goes on by itself every time. On a slower computer it could
  stay on its waiting page, because the command wrote its step to the record while the database was being copied. Now the
  copy is made again, up to five times, before Workroom says that another program is in the way.
