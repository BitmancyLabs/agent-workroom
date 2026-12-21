// A project's Settings tab, beside Tasks and Files: every part of its settings in one list, each opening the project's
// settings at that part, the Python packages to download when the project lists some, and where each of its values
// comes from (views/Levels.tsx). The project's settings window itself is the one place they are changed.
import { useQuery } from "@tanstack/react-query";
import { ChevronRight, Settings2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { api } from "../lib/api";
import { go, place } from "../lib/route";
import { openProjectSettings, openSettings, ProjectPackages } from "../views/Settings";
import { WhereFrom } from "../views/Levels";

// The parts of a project's settings, in the order its window shows them.
const PARTS: [string, string, string][] = [
  ["levels", "Where these settings come from", "What is changed from Workroom's defaults, and by whom"],
  ["instructions", "Instructions", "Told to every agent of this project each turn, after its organization's notes: they add to them"],
  ["new-tasks", "New tasks", "Which agent and model new tasks start with"],
  ["coordinator", "Coordinator", "An agent that turns what you say into tasks"],
  ["rules", "What agents may do", "Changing files, running commands, other tools"],
  ["network", "Internet", "The places agents may reach"],
  ["agent", "Tools and folders", "Tool folders and more read-only folders"],
  ["setup", "Setup before the agent starts", "A command run in each task's copy first"],
  ["packages", "Python packages", "Download what the project lists, once, for agents and checks"],
  ["check", "Check after each turn", "A command run on the work after each turn"],
  ["shares", "Shared folders", "Folders every task of this project may read"],
  ["after", "After Finish", "A command run once a task is finished"],
  ["pause", "Pause or archive", "Stop new work, or put the project away"],
];

export function ProjectSettingsTab({ p }: { p: any }) {
  const q = useQuery({ queryKey: ["project-settings", p.id], queryFn: () => api("GET", `/api/projects/${p.id}/settings`) });
  // Python packages is a part only for a project that lists some, as its window shows it only then.
  const pk = useQuery({ queryKey: ["project-packages", p.id], queryFn: () => api("GET", `/api/projects/${p.id}/packages`) });
  const parts = PARTS.filter(([id]) => id !== "packages" || pk.data?.lists?.length);
  return (
    <div id="pp-settings-tab" className="flex min-w-0 flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="text-pretty text-sm text-muted-foreground">Everything this project's agents start with. Each part opens the project's settings there.</p>
        <Button id="pp-settings-all" variant="outline" className="wb-press rounded-full" onClick={() => void openProjectSettings(p.id)}><Settings2 />Open project settings</Button>
      </div>
      <ul id="pp-settings-parts" className="grid gap-2 @2xl/main:grid-cols-2">
        {parts.map(([id, name, what]) => (
          <li key={id}>
            <button type="button" data-part={id} onClick={() => void openProjectSettings(p.id, id)}
              className="wb-press flex w-full min-w-0 items-center gap-3 rounded-xl border bg-card px-3 py-2 text-left hover:border-primary/40 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
              <span className="flex min-w-0 flex-1 flex-col"><span className="text-sm font-medium">{name}</span><span className="text-xs text-muted-foreground">{what}</span></span>
              <ChevronRight className="size-4 flex-none text-muted-foreground" />
            </button>
          </li>
        ))}
      </ul>
      <div className="settings-body"><ProjectPackages p={p} /></div>
      {q.data ? <div className="settings-body"><WhereFrom lv={q.data.levels} prefix="pp" open={(level, row) => {
        if (level === "computer") void openSettings(row?.section ?? "agent");
        else if (level === "org") go(place("orgs"));
        else void openProjectSettings(p.id, row ? undefined : "new-tasks", row?.key);
      }} /></div> : null}
    </div>
  );
}
