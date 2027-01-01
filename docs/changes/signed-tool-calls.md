- Model only keeps its tools on a provider that signs its tool calls, as Google does for Gemini 3 and newer. What the
  server puts beside a call (`extra_content`) is kept with the conversation and goes back unchanged, to the same API path
  only; before, the second request was refused, and the conversation went on without tools and gave a wrong reason.
  Calls that come without a number are told apart, and thinking that a server has only in its total is counted as
  tokens out. A streamed piece of 1 MB or more, passed over in silence before, now ends the turn, which says so.
  A conversation that lost its tools this way before stays without them: start a new task for it.
