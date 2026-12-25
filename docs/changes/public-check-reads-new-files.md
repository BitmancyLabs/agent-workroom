- `make public` reads the new files of the working tree that git does not ignore, not only the files git already
  tracks: a file that was written and not yet added no longer passes unread. A list of private names that holds only
  the word `none` is refused instead of being looked for as a name, and the refusal for a missing list says how a
  copy without a list says so, also where its git settings cannot be written.
