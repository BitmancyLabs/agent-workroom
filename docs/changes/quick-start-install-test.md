- Added `tests/install/quick_start.sh` to run the README's Quick start lines inside a bare `ubuntu:24.04` Docker
  container as a newcomer with Ubuntu's default login mask (`0002`), with `--published` to check GitHub's `main`
  and `--lines` to print the lines without Docker, and `tests/install/test_quick_start.py` to test it without Docker.
