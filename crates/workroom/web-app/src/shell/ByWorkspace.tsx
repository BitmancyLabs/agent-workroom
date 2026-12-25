// The projects of the side column under their workspaces' names, those in none last. While no project is in one, the
// list is as it is without workspaces: one with nothing in it is on the Organizations page only.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useId, type ReactNode } from "react";
import { byWorkspace, type Here } from "../lib/here";

function Part({ id, name, children }: { id: string; name: string; children: ReactNode }) {
  const at = useId();
  return (
    <div role="group" aria-labelledby={at} data-workspace={id} className="flex min-w-0 flex-col gap-2 not-first:mt-2">
      <div id={at} title={name} className="workspace-name truncate px-2 font-mono text-[11px] text-muted-foreground">{name}</div>
      {children}
    </div>
  );
}

export function ByWorkspace({ here, projects, children }: { here: Here; projects: any[]; children: (p: any) => ReactNode }) {
  const parts = byWorkspace(here, projects);
  if (!parts.length) return <>{projects.map(children)}</>;
  return <>{parts.map(({ id, name, its }) => <Part key={id} id={id} name={name}>{its.map(children)}</Part>)}</>;
}
