- A project's check, its prepare step, its setup, the command after Finish and an agent's `run_check` now run with bash
  when the machine has it, and with sh when it has not, so a command that begins with `set -o pipefail` works on
  Debian and Ubuntu too. A few lines written for sh now do something else (`{a,b}` is expanded, `cmd &> file` sends
  both outputs to the file): docs/architecture.md lists them.
