- A check that runs in GitHub's CI now reports as soon as one check fails, instead of waiting for every other
  check to finish. Workroom stops the CI runs that still go (they are named "stopped" in the result), so the
  agent gets the failure and its log minutes sooner.
