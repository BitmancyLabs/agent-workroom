- A **settings file that an editor or a script is just saving** no longer counts as an empty one. Many empty the file before
  they write it, and Workroom could read it in that moment: for an instant there were no spending limits and no accounts,
  and every "always allow" for a tool was taken out for good. Now an empty or missing file counts only once it has stayed
  so for two seconds, and a change on the page in that moment is refused in place of writing over
  the rest. Commands that read the file for themselves (`workroom config`, `workroom doctor`, `workroom usage`) still see
  it as it is at that moment.
