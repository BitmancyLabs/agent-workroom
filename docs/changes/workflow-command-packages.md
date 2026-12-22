- A command in a workflow (`run_command`) finds the project's downloaded Python packages, as the project's check and
  setup do, so a `pip install` of what the project's lists pin works in it without a network. A value the command sets
  itself, such as its own `PIP_FIND_LINKS`, is kept.
