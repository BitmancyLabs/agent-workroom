// The projects of the side column under their workspaces' names, those in none last. While no project is in one, the
// list is as it is without workspaces: one with nothing in it is on the Organizations page only.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useId, type ReactNode } from "react";
import type { Here } from "../lib/here";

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
  const parts = here.workspaces.map((w) => ({ w, its: projects.filter((p) => here.workspaceOf(p) === w) })).filter((x) => x.its.length);
  if (!parts.length) return <>{projects.map(children)}</>;
  const rest = projects.filter((p) => !here.workspaceOf(p));
  return (
    <>
      {parts.map(({ w, its }) => <Part key={w.id} id={w.id} name={w.name ?? w.id}>{its.map(children)}</Part>)}
      {rest.length ? <Part id="" name="Other projects">{rest.map(children)}</Part> : null}
    </>
  );
}
