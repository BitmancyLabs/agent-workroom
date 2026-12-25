- A turn that is stopped while it still starts no longer leaves its empty systemd scope behind in the list of what runs.
  On a busy computer systemd could set the scope up only after the stop, for a program that had just ended, and then kept
  it as active for good.
