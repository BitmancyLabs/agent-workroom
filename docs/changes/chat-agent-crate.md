- Contributors: the program behind Model only is a crate of its own, `crates/chat-agent`, the first part to leave
  `crates/workroom`. It can be built and tested without the rest (`cargo test -p chat-agent`), and Rust itself keeps the
  two from reaching into each other. Nothing about how Workroom behaves changes.
