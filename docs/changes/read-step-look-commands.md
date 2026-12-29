- A step that only reads (`access: read`) with its sandbox on now lets its agent run look-only commands (`git log`,
  `diff`, `show`, `status`, `blame`, `grep` and other read-only `git` subcommands, safe `awk`, `xargs` with plain
  reading programs, and non-option patterns, none for `uniq`) and names what stopped a refused command. Variables, assignments, `$( )`,
  escapes, comments, loops, scripts and output to a file stay refused. Under rule `ask`, `git` runs only when the work
  has no `HEAD` entry or `.git` entry below the top and no folder you shared or other part of the project is shown; with the sandbox off, only the narrower reading list
  applies.
