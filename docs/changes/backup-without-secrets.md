- The daily backup no longer holds what is secret in the settings folder: Workroom's own https keys (the `https`
  folder), the page's password, its kept sign-ins, the key `https.key` names, agents' sign-in files and account login
  folders, and any other file that is a private key or a sign-in by its name or by what it holds. The backup's
  `README.txt` says what to do without them, and the `workroom.backup` entry names them under `never_in_a_backup`,
  apart from what was left out for a fault. Backups made before this still hold them until newer ones take their place
  (`backup.keep`): treat a copy of one kept elsewhere as you would the keys, or delete it.
