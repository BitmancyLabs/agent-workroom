- Opening a task, the Overview or the record no longer takes the whole record into memory. Each of those looks read
  the whole record and unpacked every entry of it, and the memory was kept, so a busy computer came to more than a
  gigabyte within half an hour. The record is now read a line at a time and only what was asked for is kept. What
  the page shows is the same, and a damaged record is refused where it was refused before.
