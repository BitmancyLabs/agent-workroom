- Add account finds the model servers that run on this computer: "Look for one on this computer" asks the usual addresses
  of Ollama, LM Studio, llama.cpp and vLLM, and a pick fills in the address, the model and the context size, where the
  server says it. "Try it" asks the model one short question with a tool, so you learn before saving whether it can do
  tasks. Over the API: `POST /api/model-servers/find` and `POST /api/model-servers/try`. What a server says when you ask
  it afresh is now used by the next task at once, also after the server was started again with other settings. An
  account added without an id, whose id is made from its name, gets a number at the end when that id is taken
  ([agents.md](../agents.md#local-models)).
