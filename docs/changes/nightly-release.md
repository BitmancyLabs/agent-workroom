- A nightly workflow (`.github/workflows/nightly.yml`) builds the release archive for x86-64 and ARM64 on Ubuntu 22.04,
  installs it in a clean Ubuntu 24.04 container (`tests/install/archive_install.sh`), checks the narrow AppArmor fix
  printed by `workroom doctor --json`, and runs `tests/install/service_live.py` against the installed archive. Failures
  from scheduled runs are tracked in one issue labelled `nightly-failed`.
