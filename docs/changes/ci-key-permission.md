- When GitHub will not let Workroom run a job again or stop a run of a project's check in its own CI because the key
  that gh uses may only read runs, the check now says which permission the key needs ("Actions: Read and write" for
  that repository) and that it is set in the key's settings on GitHub. Before, it only repeated GitHub's "Resource not
  accessible by personal access token", or said that the run could not be stopped.
