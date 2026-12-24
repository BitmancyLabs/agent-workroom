- For a task Pi runs on a model server of your own, you can choose how much the model thinks, among the levels that server
  really takes: Workroom asks llama.cpp and vLLM for them without loading a model or having an answer written. When you
  choose nothing, the server's own default holds as before. Where there is nothing to choose, the menu says why. This
  needs Pi 0.79.9 and pi-acp 0.0.33, or newer. A launcher of your own is told the same in `PI_LOCAL_MODEL_JSON`.
