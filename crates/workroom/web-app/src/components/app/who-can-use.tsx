// Whose a named agent or a workflow is: everybody's in its organization, or one workspace's, and then offered in that one's
// projects only. The choice in its form, the word on its card, and the line under a list that leaves some out.
import { Layers } from "lucide-react";
import { Pill } from "./pill";
import { ShowAllLine, WorkspaceChoice } from "./workspace-choice";
import { cn } from "@/lib/utils";
import { Choose } from "@/lib/Choose";
import { NO_WORKSPACE, unusableWorkspaces, usableWorkspaces, type LookedAt } from "@/lib/here";
import type { Org } from "@/lib/org";
import { plural } from "@/lib/words";
import { workspaceOptions } from "@/lib/workspaces";

export const WHO = "Who can use it";

/** A workspace by its name, or by its id where it is not there. */
export const workspaceName = (org: Org | undefined, id: string) => org?.workspaces?.find((w) => w.id === id)?.name ?? id;

/** Whether there is anything to choose: the organization has a workspace, or the file names one. */
export const canChoose = (org: Org | undefined, value: string) => usableWorkspaces(org).length > 0 || !!value;

/** The choice; nothing in an organization without a workspace. `begun`: a new one starts as this workspace's, because the
 *  person looks at that one alone. */
export function WhoCanUse({ name, org, value, begun, disabled, onChange }: {
  name: string; org: Org | undefined; value: string; begun?: string; disabled?: boolean; onChange: (workspace: string) => void;
}) {
  if (!canChoose(org, value)) return null;
  const its = value ? workspaceName(org, value) : "";
  return (
    <div className="flex min-w-0 flex-col gap-1.5">
      <Choose id={name} name={name} label={WHO} variant="field" className="w-full" value={value} disabled={disabled} onChange={onChange}
        options={workspaceOptions(usableWorkspaces(org), value, "The whole organization", unusableWorkspaces(org).filter((w) => w.id === value))} />
      <p id={`${name}-says`} className="text-xs text-muted-foreground">
        {!its ? "Offered in every project of the organization."
          : `${begun === value ? `It starts as ${its}’s, because you are looking at ${its}. ` : ""}Offered only in ${its}’s projects. It is not hidden from anyone, and what an agent may do stays the same.`}
      </p>
    </div>
  );
}

/** On a card: the workspace it is for, and nothing where it is everybody's. */
export function ForWorkspace({ org, id, className }: { org: Org | undefined; id: string | undefined; className?: string }) {
  if (!id) return null;
  const name = workspaceName(org, id);
  return <Pill icon={Layers} data-for-workspace={id} title={`Offered only in ${name}’s projects`} className={cn("min-w-0 flex-initial", className)}>{name}</Pill>;
}

/** An organization's agents or workflows as a page that looks at one workspace lists them: that one's own first, then
 *  everybody's; and how many are left out, which are for other workspaces. */
export function listedFor<T extends { workspace?: string }>(look: LookedAt, all: T[]): { shown: T[]; left: number } {
  if (!look.word) return { shown: all, left: 0 };
  const shown = [...all.filter((x) => x.workspace === look.word), ...all.filter((x) => !x.workspace)];
  return { shown, left: all.length - shown.length };
}

/** The choice of workspace at the top of such a page, and the line that says how many are left out (`one`: what they are). */
export function LookAtWorkspace({ id, look, left, one }: { id: string; look: LookedAt; left: number; one: "agent" | "workflow" }) {
  return <>
    <WorkspaceChoice look={look} none="What projects in none can use" />
    {left ? <ShowAllLine id={id} look={look}>{`${plural(left, one)} for ${look.word === NO_WORKSPACE ? (left === 1 ? "a workspace" : "the workspaces") : left === 1 ? "another workspace" : "other workspaces"} ${left === 1 ? "is" : "are"} not shown.`}</ShowAllLine> : null}
  </>;
}

/** Under a list of what may be used here: how many of the organization's are for other workspaces, so that one a person looks
 *  for is no riddle. */
export function ForOthers({ id, agents = 0, workflows = 0 }: { id: string; agents?: number; workflows?: number }) {
  const what = [agents ? plural(agents, "agent") : "", workflows ? plural(workflows, "workflow") : ""].filter(Boolean).join(" and ");
  if (!what) return null;
  return <p id={id} className="m-0 text-xs text-muted-foreground">{`${what} of this organization ${agents + workflows === 1 ? "is" : "are"} for other workspaces, so not in ${agents && workflows ? "these lists" : "this list"}.`}</p>;
}
