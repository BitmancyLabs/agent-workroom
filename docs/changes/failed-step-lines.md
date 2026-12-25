- A check that runs in the project's CI on GitHub: what is kept of a failed job is now the last lines up to the end of
  the step that failed, not the clean-up after it, and a few lines around the first lines that say something failed,
  such as a Python traceback. The agent is sent this of the first failed job. A log that does not say where a failed
  step ended gives its last lines, as before.
