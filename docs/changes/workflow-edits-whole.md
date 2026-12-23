- Changing a workflow on its picture no longer damages a file written by hand in a less usual way: a step whose first
  key is not its `id`, a list as deep as its key, a prompt with lines that start with `#`, an apostrophe before a comment,
  `steps: []`, Windows line ends, an outcome with a colon in its name, a
  prompt that speaks of `{move_to: ...}`. A step that an arrow written on one line
  (`outcomes: {ok: done}`) leads to is not removed or renamed on the picture; the page says to do it in the Text tab.
