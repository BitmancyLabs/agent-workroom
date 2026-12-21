- A plain folder can be a project without git ever touching it: Workroom keeps its history in its own data folder
  (`history/`) and writes nothing into the folder. Your own edits are saved for you before a task starts and before
  its work is kept, so a task starts from your newest files and keeping its work never overwrites yours. Such a
  project's page says "Keep the work" and "Bring in my newest files", with no branch, commit or merge words. A new
  folder made on the page is plain too. Over the API: `POST /api/projects` with `keep_history`; the check says `keep`.
