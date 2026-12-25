// A project's Settings tab, beside Tasks and Files: first where its values come from (views/Levels.tsx: what is changed
// from Workroom's defaults, and by whom), then every part of its settings in one list, each opening the project's
// settings at that part, and the Python packages to download when the project lists some. The project's settings window itself is the one place they are changed.
import { useQuery } from "@tanstack/react-query";
import { ChevronRight, Settings2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { api } from "../lib/api";
import { hasWorkspaces, useHere } from "../lib/here";
import { PROJECT_PARTS } from "../lib/projectParts";
import { place, useNav } from "../lib/route";
import { workspaceForm } from "../lib/workspaces";
import { openProjectSettings, openSettings } from "../lib/openSettings";
import { finishByShown, useFinishBy } from "../views/settings/ProjectFinishBy";
import { ProjectPackages } from "../views/settings/ProjectPackages";
import { WhereFrom } from "../views/Levels";

export function ProjectSettingsTab({ p }: { p: any }) {
  const { go } = useNav();
  const q = useQuery({ queryKey: ["project-settings", p.id], queryFn: () => api("GET", `/api/projects/${p.id}/settings`) });
  // Python packages is a part only for a project that lists some, as its window shows it only then.
  const pk = useQuery({ queryKey: ["project-packages", p.id], queryFn: () => api("GET", `/api/projects/${p.id}/packages`) });
  // How finished work goes in is a choice only where the project has a copy online.
  const by = useFinishBy(p.id);
  // A workspace is one only where the organization has some, and projects changed together only where there are some to choose.
  const here = useHere();
  const parts = PROJECT_PARTS.filter(([id]) => id === "packages" ? pk.data?.lists?.length : id === "finish-by" ? finishByShown(by.data) : id === "workspace" ? hasWorkspaces(here) : id !== "together" || p.together);
  return (
    <div id="pp-settings-tab" className="flex min-w-0 flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="text-pretty text-sm text-muted-foreground">Everything this project's agents start with. Each part opens the project's settings there.</p>
        <Button id="pp-settings-all" variant="outline" className="wb-press rounded-full" onClick={() => void openProjectSettings(p.id)}><Settings2 />Open project settings</Button>
      </div>
      {q.data ? <WhereFrom lv={q.data.levels} prefix="pp" open={(level, row) => {
        if (level === "computer") void openSettings(row?.section ?? "agent");
        else if (level === "org") go(place("orgs"));
        else if (level === "workspace") go(workspaceForm(q.data.levels));
        else void openProjectSettings(p.id, row ? undefined : "new-tasks", row?.key);
      }} /> : null}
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
    </div>
  );
}
