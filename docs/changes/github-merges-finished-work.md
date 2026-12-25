- Where finished work goes online as a pull request, GitHub can merge it by itself once the rules of the repository are
  met: checks that have to pass, an approval, its own merge queue (project settings, How finished work goes in; off
  unless you choose it, and only where the repository allows auto-merge). The setting says what GitHub waits for there,
  and warns where there is no rule, as GitHub merges at once then. Finish says who merges before it sends. Writing to
  the task's agent stops it, and one button lets it go on. `workroom task finish` names it as `--online REPOSITORY:rules`.
