- The install line works on a fresh Ubuntu, where a person's own group can write in each new folder: `scripts/install.sh`
  makes its folders closed to others whatever the shell's mask is, and it and `scripts/build_page.sh` take a folder that
  only the person's own group can write in. A folder they refuse because others can write in it is named with the
  command that closes it. The README's Quick start names all that a build needs and goes straight to `workroom start`.
