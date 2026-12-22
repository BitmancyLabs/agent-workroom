- Every kind of agent can look things up on the web. Each gets `read_web_page` from Workroom, and one with no working
  search of its own `web_search`: Workroom makes the request outside the sandbox once you allow it, and the sandbox's
  network stays closed. Claude Code with an Anthropic sign-in keeps its own search; its own page reading, which only
  reaches its network list, is off unless you listed a place besides Anthropic's. Settings, Network says where searches go: Exa (the default), Parallel, your own SearXNG server, or off.
  A page is read from the public internet only, never from this machine or your network, and one that leads to another
  site is asked about again. "Before you start" names the service, so it asks everyone once more.
