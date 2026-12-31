- `scripts/install.sh` now checks the install folder before fetching, downloading, building, unpacking or making a
  temporary folder (also with `--dry-run`), and still checks it again in `put` in case it changed during the build.
