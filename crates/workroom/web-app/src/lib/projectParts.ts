// The parts of a project's settings, in the order its window shows them: each part's id, its name, a line on what it
// is for, and other words a person may look for it by. The project's Settings tab lists them (pages/ProjectSettingsTab),
// and the search in the settings window finds a part by them (views/settings/ProjectSettingsDialog).
export const PROJECT_PARTS: [id: string, name: string, what: string, more: string][] = [
  ["workspace", "Workspace", "The part of the organization this project is listed under", "group sort move marketing research"],
  ["instructions", "Instructions", "Told to every agent of this project each turn, after its organization's notes: they add to them", "prompt rules memory guidance"],
  ["new-tasks", "New tasks", "Which agent and model new tasks start with", "account login default runs as"],
  ["coordinator", "Coordinator", "An agent that turns what you say into tasks", "lead manager wakes"],
  ["rules", "What agents may do", "Changing files, running commands, other tools", "permissions"],
  ["network", "Internet", "The places agents may reach, and which of them their commands may", "network sites websites commands"],
  ["agent", "Tools and folders", "Tool folders and more read-only folders", ""],
  ["setup", "Setup before the agent starts", "A command run in each task's copy first", "install prepare"],
  ["packages", "Python packages", "Download what the project lists, once, for agents and checks", "pip requirements wheels"],
  ["check", "Check after each turn", "A command run on the work after each turn", "tests test ci fix"],
  ["own-words", "A quick check in your own words", "Say what must always be true of the work; an agent makes a check of it", "sentences rules words documents spreadsheets brand totals dates links"],
  ["made", "Files a command writes", "Written again by Workroom itself when two tasks both changed them", "made generated built build lock file conflict clash combine merge"],
  ["same-files", "Tasks that change the same file", "Said early, to you and to their agents", "overlap both clash conflict together"],
  ["together", "Projects changed together", "Which other projects one task here may change in the same piece of work", "several more than one both other repository folder also"],
  ["shares", "Shared folders", "Folders every task of this project may read", "share read-only"],
  ["finish-by", "How finished work goes in", "Straight into the project, or online as a pull request that somebody or GitHub merges", "github pull request pr online review merge auto-merge automatic rules finish"],
  ["after", "After Finish", "Commands run once a task is finished, or once for several", "deploy build publish group line"],
  ["combine", "After a clash is combined", "Whether you see work first that its agent put together with newer work", "finish line combine merge conflict same file show me first let it go in"],
  ["pause", "Pause or archive", "Stop new work, or put the project away", "delete remove hide"],
];
