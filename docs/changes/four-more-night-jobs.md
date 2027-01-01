- Contributors: the nightly workflow also runs the Rust, sandbox, install and flow tests on ARM64, tries the newest agent
  programs, rehearses the update from older builds, and looks for packages that were given up. Its clean container no
  longer gets all rights of the machine (`--privileged`).
