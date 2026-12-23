- A new task in a Rust project can use the ready-made build also when a file was removed or a makefile changed between the
  two: what Cargo built is used then, and only that, where before everything was built from nothing. The conversation says
  so. And on a busy machine the build of a new main version is ready sooner: it lets other commands go first for five
  minutes, not for ever ([ready-build.md](docs/ready-build.md#what-cargo-built)).
