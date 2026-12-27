- **Every agent that may write and starts on files with two versions is told of both**, before what its turn is for, and
  one turn makes one of the two and does its step. Before, Workroom's request to combine them was lost when its turn
  waited and the step was run again, or the item was moved: the next agent knew nothing, and its paid turn could only
  end as not done. A message, yours or another agent's, need not combine them; a note then names the files that still
  wait, and the item stays in its step until they are combined. Where an agent
  only reads, the combining goes first. And a move by the API to the step the item is in, with a `message` and without
  `"again": true`, is answered 409 instead of dropping the message.
