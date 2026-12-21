- Model only can now use basic tools, not only chat: over the OpenAI chat API it gives the model tools to read,
  search and change the task's files and run commands, inside the task's sandbox, asking first for a change or a
  command as any agent does. A person with only a local model server, or only a key for OpenAI, Gemini or another
  provider, can have simple work done with nothing to install; it stays the bare model, not an agent program. A
  server that does not take tools (llama.cpp without `--jinja`) gets the conversation alone, and the task says so.
