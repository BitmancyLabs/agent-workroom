- Workroom's own **quick check runs nearly every unit test** in the time it has, about 1,640 of 1,800 where it was 1,200 and
  a third of those never began. Choosing them took up to 25 of their 70 seconds and takes less than one, their files are
  in memory, and those nearest to the change run first. `make rust` has their files in memory too: on a busy computer all
  of them took 254 seconds with the files on the disk and 101 so.
