- An agent program kept ready between turns that has ended meanwhile is started again for the next message; before, the turn
  failed with "Broken pipe" (record: `agent.kept_gone`). It is looked at before the message is sent, so no message is sent
  twice. An answer that Claude Code gave by itself after a turn is no longer taken for the answer to your next message.
