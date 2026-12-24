- An account on a model server of your own can have the password that the server asks for (vLLM's and llama.cpp's
  `--api-key`, an API token of LM Studio). Workroom keeps it where API keys are kept and adds it outside the sandbox, so
  no agent sees it; over plain `http://` it goes to this computer alone. "Look for one on this computer" opens such a
  server with its password, "Try it" asks with it, and the account's row says when the server doesn't accept it
  ([agents.md](../agents.md#a-password-for-your-server)).
