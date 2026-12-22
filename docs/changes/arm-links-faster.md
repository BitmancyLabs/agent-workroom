- For contributors on ARM Linux: a build after a small change takes about half as long, because it links with the linker
  that comes with Rust instead of the system's, as x86-64 already does by itself. Nothing has to be installed; where
  that linker is not there, the system's is used as before (`scripts/cc-lld`, `.cargo/config.toml`).
