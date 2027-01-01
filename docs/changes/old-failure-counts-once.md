- A check that failed by chance no longer sends the same work back again and again. Where a workflow has followed a check or
  a quick check that did not pass, and the item comes to such a step again with nothing changed, the check runs once more
  and what it says then counts. The conversation says so, and names both results; after a second failure the next agent is
  told that it failed twice, and the same work is not checked again by itself
  ([docs/workflows.md](docs/workflows.md#the-projects-check-in-a-step)).
