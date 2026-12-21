- When a project asks for a newer Python or Node.js than agents have (its `requires-python`, `.python-version`,
  `.nvmrc`, `.node-version` or `engines.node`), Workroom says so: when you check the folder before adding it, with the
  setting that shows the newest one on this machine (uv's or pyenv's Pythons, nvm's Node.js); once, when the project's
  first task starts, naming that folder; and to the agent, which says first that those tests cannot run instead of
  trying to install one.
