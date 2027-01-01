- `install.sh --uninstall` says what stays on the computer, how big it is and how to remove it: your data and settings,
  and what Workroom was built with (`~/.cache/workroom`, often more than 2 GB). `--uninstall --purge-cache` removes the
  latter too, and an install from source says at its end how much the build keeps. With `--dry-run`, `--uninstall` no
  longer says that it removed the programs.
