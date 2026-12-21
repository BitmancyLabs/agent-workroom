- A project whose lists pin Python packages (`requirements*.txt`, `uv.lock`) gets a Download packages button in its
  settings. Workroom downloads exactly the pinned packages once, as ready-made files with their hashes checked, and
  the project's agents, checks and setups, which have no network, install them from there with the project's own
  commands. When a task starts in such a project before they are downloaded, you are told once.
