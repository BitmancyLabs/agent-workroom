- Asking Workroom to restart (the page's Restart button, an update, `POST /api/restart`) could lose its answer on a
  busy computer though the restart was made: the program replaced itself a fixed moment after it took the request,
  whether its answer had gone out or not, and whoever asked saw the connection end. It now starts again only once
  that answer is written, and waits ten seconds in all for that at most.
