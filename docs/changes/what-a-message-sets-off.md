- When a workflow step's `comment` list starts no agent, `workflow.reply_to` includes `moves` where the list begins with
  a `move_to` to another step in that workflow version (`step`, `name`, `starts`, and `agent`, else `null`). The reply
  box no longer names whoever spoke last there, and when `moves` is set it says above the input where a message sends
  the item (and which agent works on it when one starts), with a button that moves the draft into a side question.
  Merged items in a plain-folder project say `Its work is in your folder. Write to keep going from there` instead of
  naming a base branch.
