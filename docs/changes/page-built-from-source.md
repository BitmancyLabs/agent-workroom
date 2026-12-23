- Building from source builds the page too, with the Node.js on `PATH` (22.12 or newer) or one that `scripts/install.sh`
  downloads, checks and keeps in `~/.cache/workroom`. The built files are no longer in the repository, so two changes to
  the page no longer clash in them. Contributors: `scripts/build_page.sh` builds the page when its source is newer.
