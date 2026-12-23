- Pi leaves an `auth.json` of `{}` in its folder at each start. Workroom still removes it before the next turn and records
  that, but no longer warns of it as a settings file the agent wrote, and no longer ends a Pi that was kept ready
  (`agent.warm_minutes`) because of it. A file that holds anything is warned of as before.
