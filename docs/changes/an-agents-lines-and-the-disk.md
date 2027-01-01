- Saving, starting and finishing no longer wait behind every line a working agent writes, which took long on a slow or
  busy disk. What an agent says and does on its way is in the database at once, and on the disk with the next change
  that waits for it. If the computer loses its power, the last of such lines may be missing; answers, settings
  and the record still wait for the disk.
