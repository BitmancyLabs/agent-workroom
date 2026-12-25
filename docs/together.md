# A task that changes several projects

Some work belongs in two places at once: an app and the login it uses, a price list and the offers made from it. One
task can change both. It has one conversation, one check and one Finish, and nothing goes into any project unless it
fits into all of them.

## Say which projects belong together

In a project's settings, under **Projects changed together**, switch on the other projects a task there may change too:
at most five, of the same organization. It holds in that direction only. For tasks of the other project to change this
one as well, switch it on there too.

Only you choose this, never an agent, a workflow or a schedule. Over the API: `POST /api/projects/ID/together` with
`{"projects": [N, ...]}`, all of them, or an empty list for none.

## Make the task

**New task** then has **Also changes**. Choose the projects for this task; none is chosen for you. It can't be changed
later: make another task for that. Over the API, `"also": [N, ...]` when the task is made.

The agent gets its own copy of each project, as it does of the task's own, and is told where each is, what the project
says of itself and how it is checked. The task's Details name the projects under "Also changes".

## What holds for it

It has to keep to the rules of every project it changes, so the stricter one counts:

- An agent that one of the projects doesn't offer can't be given the task.
- What one project refuses is refused, and where one of them asks you first, you are asked.
- Its agent reaches only the places on the network that all of them allow.
- It always works in a sandbox, also where its own project has that switched off.
- While one of the projects is paused, it waits.

If you take the choice back in the settings, or a project is archived or goes to another organization, a task that is
under way starts no turn and finishes nothing there any more, and says why. A project in which it changed nothing does
not hold it.

## Look at the work and finish it

- **Changes** lists the files project by project.
- **The check** runs the check of each project the task changed, one after the other. It passes when all of them do, and
  a failure says in which project. Where one of them has its check run at Finish, nothing goes in anywhere before it has
  passed.
- **Update** brings every copy up to date with its project. Where the two clash, the agent combines them.
- **Finish** first tries, aside, whether the work fits into every project. If it doesn't fit into one, nothing goes into
  any, and you are told where. If it does, it goes into one after the other, as one commit in each, the task's own
  project last. Then each project's own command after Finish runs. Where only other projects changed, the task's own
  still gets a commit, without files, that says the task is finished.

If Workroom or the computer stops in the middle of a Finish, one project can have the work before another. The task says
so, stays unfinished, and Workroom puts in the rest when it is back.

**Discard** throws the work away in all of them.

## What it can't do yet

- Send the task's work online as a branch or a draft pull request: finish it, then push each project.
- Take a Finish back in a folder without git. Undo it by hand, or ask for the change back in a new task.
- Run one other project's command after Finish again by itself.

How it works inside: [architecture.md](architecture.md#the-path-of-a-task).
