- A new setting, `rules.project_allow_days`, gives an "always allow" for a whole project an end: after that many
  days it lapses, the record says so (`project.rule_lapsed`), and the agent's next such request asks again. The
  answer card says "for N days", and the project's list shows when each one lapses. 0, the default: until taken back.
