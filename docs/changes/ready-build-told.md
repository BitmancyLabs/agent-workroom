- **Agents are told to build from the project's ready-made build:** in a project that has a ready-made build, turns that
  may change files in a sandbox now learn that runs through `run_check` (or `run-check`) start from the ready-made
  build while builds in their own shell start from nothing and replace it, and a run that leaves the ready-made or kept
  build out because the work copy has its own build folder now says which folder it is in the conversation.
