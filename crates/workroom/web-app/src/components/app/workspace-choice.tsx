// Which workspace of the open organization a page looks at (Tasks, Overview, Board, Usage, Agents, Workflows): one control
// on all of them, there only where the organization has a workspace. What was chosen is in the page's address, and
// lib/here.ts reads it and gives the lists. A workspace sorts projects and keeps nothing apart, so where a part is shown
// the page says so, with one press to all of it.
import type { ComponentType } from "react";
import { Layers } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Choose } from "@/lib/Choose";
import { NO_WORKSPACE, offersNone, type LookedAt } from "@/lib/here";
import { cn } from "@/lib/utils";
import { workspaceOptions } from "@/lib/workspaces";
import { NothingYet } from "./nothing-yet";

/** `onChoose`: for a page that has more to change with it. `none`: what the page shows where no workspace is chosen. */
export function WorkspaceChoice({ look, onChoose = look.choose, none = "Projects in none, and your quick chats", className }: { look: LookedAt; onChoose?: (word: string) => void; none?: string; className?: string }) {
  if (!look.whole?.workspaces.length) return null;
  const options = workspaceOptions(look.whole.workspaces, null, "All workspaces");
  if (offersNone(look.whole)) options.push([NO_WORKSPACE, "No workspace", none]);
  return (
    <div className={cn("kit workspace-choice flex max-w-full min-w-0", className)}>
      <Choose name="workspace" label="Workspace" icon={Layers} options={options} value={look.word} onChange={onChoose} />
    </div>
  );
}

export const SHOW_ALL = "Show all workspaces";

/** One line that says what is not shown here, pressed to show all. */
export function ShowAllLine({ id, look, children, className }: { id: string; look: LookedAt; children: string; className?: string }) {
  return (
    <div className={cn("kit", className)}>
      <Button id={id} variant="link" onClick={() => look.choose("")}
        className="h-auto min-h-10 max-w-full flex-wrap justify-start gap-x-2 gap-y-0 px-0 text-left font-normal whitespace-normal">
        <span className="min-w-0 text-muted-foreground wrap-anywhere">{children}</span><span className="font-medium">{SHOW_ALL}</span>
      </Button>
    </div>
  );
}

/** A list with nothing of the workspace in it: `what` it is a list of, and why it is empty. */
export function NothingThere({ look, what, icon }: { look: LookedAt; what: "tasks" | "project"; icon: ComponentType<{ className?: string }> }) {
  const body = !look.here?.projects.length ? "No project is in this workspace. You choose a project's workspace in its settings, or on the Organizations page."
    : look.word === NO_WORKSPACE ? "The projects in no workspace have no task, and there is no quick chat." : "The projects of this workspace have no task.";
  return <NothingYet icon={icon} title={`No ${what} ${look.at} yet`} body={body} label={SHOW_ALL} run={() => look.choose("")} />;
}
