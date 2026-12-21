- Accounts shows a model server that several programs run on once, with each program's account under it, so two
  accounts on one server no longer look like a copy and a leftover. Removing an account that named agents or open
  items run as lists them first and moves them to another login (the other program on the same server by default)
  before it goes; a turn still running as a removed account is stopped instead of left hanging. A named agent whose
  login is gone says so on its card, and one pick of another login on its panel mends it. `GET
  /api/accounts/ID/users` lists what uses an account; `POST /api/accounts/ID/remove` takes `{"move_to": LOGIN}`.
