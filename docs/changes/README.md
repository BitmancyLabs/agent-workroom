# Changes not yet in the changelog

Each pull request that a user or contributor would notice adds **one new file here**, instead of a line at the top
of `CHANGELOG.md`: `docs/changes/SHORT-NAME.md`, holding one Markdown list item (`- What changed, for whom, ...`),
wrapped as the changelog is. Two pull requests then never touch the same lines, so neither has to merge `main` in
again because of the other's note.

When a version is made ([versioning.md](../versioning.md)), `python3 scripts/version.py next` moves every note here
into that version's section of `CHANGELOG.md`, newest first (by the commit that added it), and removes the files.
`python3 scripts/changelog.py check` says what is wrong with a note, and `fold` only moves the notes into the
"Unreleased" section. `make test-checks` runs the check on the notes here, and the scripts' own tests.
