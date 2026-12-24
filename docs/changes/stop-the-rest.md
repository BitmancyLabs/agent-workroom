- A workflow step whose agent reads while the project's check runs can stop the other one once one of them has settled where
  the item goes: `stop_rest_on: [failed, changes]`, or the words picked under "Stop the other one after" in the step's panel.
  A failed check then ends the agent's turn, and an agent that wants changes ends the check. Off until you pick a word.
