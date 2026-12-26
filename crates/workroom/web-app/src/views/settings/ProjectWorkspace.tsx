/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { ChangeThere, type Change } from "@/components/app/change-there";
import { api, type ApiError } from "../../lib/api";
import { Choose } from "../../lib/Choose";
import type { Here } from "../../lib/here";
import { queryClient } from "../../lib/query";
import { toast } from "../../lib/toast";
import { workspaceOptions } from "../../lib/workspaces";

// The workspace a project is in, a part of its organization. Shown only where the organization has one.
export function ProjectWorkspace({ v, here, onSaved }: { v: any; here: Here; onSaved: (v: any) => void }) {
  const [why, setWhy] = useState("");
  // Where what is in the way is changed, if that is one place.
  const [change, setChange] = useState<Change | undefined>();
  const put = async (value: string) => {
    if (value === (v.workspace ?? "")) return;
    setWhy("");
    try {
      const now = await api("POST", `/api/projects/${v.project}/settings`, { key: "workspace", value });
      onSaved(now);
      // A budget of the workspace it left or came to counts otherwise from now on.
      if (now.budgets) toast(now.budgets);
      void queryClient.invalidateQueries({ queryKey: ["budgets"] });
      void queryClient.invalidateQueries({ queryKey: ["orgs"] });
      void queryClient.invalidateQueries({ queryKey: ["project-workflows"] });
    } catch (e) { setWhy((e as Error).message); setChange((e as ApiError).api?.change as Change | undefined); }
  };
  return (
    <section className="settings-sec" data-section="workspace" id="ps-workspace"><h3 className="text-balance">Workspace</h3>
      <p className="dim small">The part of {here.many ? here.name : "your work"} this project is listed under. It changes where you find the project. The workspace's limits and notes hold for the project's agents too.</p>
      <div className="kit"><Choose id="ps-workspace-pick" name="ps-workspace" variant="field" className="w-full" label="Workspace" options={workspaceOptions(here.workspaces, v.workspace, undefined, here.unusable)} value={v.workspace ?? ""} onChange={(id) => void put(id)} /></div>
      {why && <><p className="del small" role="alert">{why}</p><div className="kit mt-2"><ChangeThere change={change} project={v.project} org={here.id} /></div></>}
    </section>
  );
}
