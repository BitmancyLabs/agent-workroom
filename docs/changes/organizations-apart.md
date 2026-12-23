- With several organizations, the page shows the open one and nothing of the others, everywhere: Needs you, notifications,
  the search, quick chats, team chats and what an agent asks for were still listed whichever was open. What waits elsewhere
  is a number that names nothing, with a way to switch. Accounts, Usage, Tools, Schedules and webhooks and the Record start
  with the open organization's part, and show all when asked. `GET /api/notices`, `/api/record`, `/api/budgets` and
  `/api/usage` take `?org=ID`. Tasks of different organizations can no longer be linked, a quick chat does not run as an
  account that only another organization may use, and an agent that asks for a folder is not told of another's.
