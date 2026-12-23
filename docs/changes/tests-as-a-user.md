- For contributors: `scripts/as_user.sh COMMAND...` runs the flow and page tests as an ordinary user where the shell
  is root (a cloud workspace, a container), in a copy that user owns and with a clean environment. There root is often
  not allowed the sandbox an ordinary user is, and every test ended at its first start; a start that fails so as root
  now names the script.
