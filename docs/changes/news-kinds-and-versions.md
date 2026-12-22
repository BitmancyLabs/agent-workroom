- What's new entries say what kind of change each is: `kind` is `new`, `improved` or `fixed`, and `"highlight": true`
  marks the few big ones, at most three a day. They can lie in a folder for their version
  (`crates/workroom/src/news/0.0.1/`, with a `release.json`), and keep their id there, so none is told again.
  `GET /api/news` adds `kind`, `highlight`, `version` and `unseen` to each entry, and the list of `versions`, newest
  first. The window looks as before. A new entry needs a `kind`; the tests say what to add where it is missing.
