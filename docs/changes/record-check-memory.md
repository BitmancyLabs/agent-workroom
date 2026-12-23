- Workroom took more and more memory while agents worked, up to a few gigabytes after an hour: each time the page or
  a monitor asked whether the record is intact, the whole record file and every entry it is compared with were read
  into memory, and the memory was kept. The record is now read piece by piece, and a check that goes on from the last
  one holds only the entries added since, so the memory such a check takes no longer grows with the record. A check
  of every entry (the first after a start, "Check it all again", any check of a damaged record) still holds the list
  it compares with. The check finds what it found before.
