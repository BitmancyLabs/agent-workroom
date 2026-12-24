- A task whose test run is still going when its next turn begins no longer gets a second copy of the project's ready-made
  build, which took gigabytes for nothing. And when a damaged ready-made build could not be replaced at the first try, for
  example because the disk was full, Workroom tries again an hour later instead of waiting for the project to change
  ([ready-build.md](docs/ready-build.md)).
