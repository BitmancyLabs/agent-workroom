- CI checks the private-name list in a job of its own, "private names", which runs main's copy of the text check on a
  pull request's files, commits, title and body and runs none of the pull request's code. No other job gets the list
  or any other secret, so code an agent or a contributor wrote cannot read it. A test fails when a job that holds a
  secret runs a file that is not main's.
