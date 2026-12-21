- A `workroom` command run while the page's server was writing (`workroom usage`, `workroom doctor`, any command that
  opens the database) could fail at once with "database: database is locked". Opening the database read its tables
  and then wrote in one deferred transaction, which SQLite refuses without waiting when another connection wrote in
  between. It now takes the write lock first and waits its turn; so do the two other transactions that read and then
  write (a new task, a turn's start).
