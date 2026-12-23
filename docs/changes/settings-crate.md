- Contributors: the settings are a crate of their own, `crates/settings`, with the few small helpers they share with the
  rest in `crates/basics`. Both can be built and tested without the program (`cargo test -p settings`), which reads them
  as before. Nothing about how Workroom behaves changes.
