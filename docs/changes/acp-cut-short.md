- An agent over the Agent Client Protocol whose model ran out of room for its answer (`max_tokens`), or that reached
  its own limit of requests in a turn (`max_turn_requests`), no longer shows its turn as finished with only "Thought
  it over" and no reply: the turn fails and says why, and asks for a follow-up such as "go on". The record keeps it
  as `agent.cut_short`.
