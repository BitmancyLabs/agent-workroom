- Python packages in a project's settings now say what would be downloaded (how many packages from which list, for
  which Python) with the list of names and versions behind Which packages. A project that asks for a newer Python than
  agents have is told so before anything downloads, with a button that shows a new-enough Python already on this
  computer to agents. A failed download says what went wrong in one plain sentence; what pip printed is behind Details.
  A build tool that `pyproject.toml` names with a comma inside its version (`"flit_core >=3.12,<5"`) is read as one
  tool, and one the lists already pin is not downloaded twice. What could not be downloaded is said in plain words, and
  the section says when the packages were downloaded and that Download again is only needed after the lists change.
