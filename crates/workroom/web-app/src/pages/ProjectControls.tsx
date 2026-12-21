// Helpers for a project's held state (paused / archived), used by the project page and project settings.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { logAction } from "@/components/workbench/log";
import { act, api } from "../lib/api";
import { loadState } from "../lib/appState";
import { toast } from "../shell/toast";

// Whether a project is held, and how: archived comes before paused, as the server says it.
export const heldOf = (p: any): "" | "paused" | "archived" => ((p?.archived_ts ?? 0) > 0 ? "archived" : (p?.paused_ts ?? 0) > 0 ? "paused" : "");

// Pause the project or archive it, and bring it back, as a Claude project's Pause and Archive do.
export async function setProjectHeld(p: any, what: "pause" | "archive", on: boolean): Promise<boolean> {
  logAction(`project.${what}`, { id: p.id, on });
  const r: any = await act(() => api("POST", `/api/projects/${p.id}/${what}`, what === "pause" ? { paused: on } : { archived: on }), null);
  if (!r) return false;
  const stopped = r.stopped?.length ? ` ${r.stopped.length === 1 ? "One turn was" : `${r.stopped.length} turns were`} stopped.` : "";
  toast(what === "pause" ? (on ? `Paused: nothing starts in ${p.name} until you resume it.${stopped}` : `Resumed: write to a task to go on with it.`)
    : on ? `Archived: ${p.name} left the side column, with its tasks.${stopped}` : `${p.name} is back. Its tasks stay archived until you open one.`);
  await loadState().catch(() => {});
  return true;
}
