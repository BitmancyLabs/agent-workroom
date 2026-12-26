- A budget needs no id from you: "Add budget" asks what is counted, then how much, and Workroom makes the id
  (`marketing-month`) for the settings file and `workroom usage`; type your own under "More". `POST /api/budgets` works without
  `id` too, and its answer says which it got. The list, its menus and questions, a stop, a warning and the bell call a
  budget by what it counts and how much, with the names you gave ("the budget for the account Work ($50.00 this month) is used
  up"), and a stop says that its limit is raised under Usage and budgets. An id made from a name, of a budget, an
  organization, an agent and the like, has the plain letter for an accented one: "Müller" gives `muller`, not `m-ller`.
