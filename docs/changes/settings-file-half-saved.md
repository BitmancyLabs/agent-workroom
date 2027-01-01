- A **settings file that an editor or a script is just saving** no longer counts as an empty one. Many empty the file before
  they write it, and Workroom could read it in that moment: for an instant there were no spending limits and no accounts,
  and every "always allow" for a tool was taken out for good. Now an empty or missing file counts only once it has stayed
  so for two seconds, and a change on the page in that moment is refused in place of writing over
  the rest. `workroom config` and `workroom setup` look at an empty file again for two seconds before they go on. What only
  reads the file (`workroom doctor`, `workroom usage`, whether Workroom looks online for a newer version of a project)
  still sees it as it is at that moment.
