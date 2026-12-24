// In the New task form: which other projects the task changes too, of those the person let this project's tasks change (its
// settings, "Projects changed together"). None is chosen for them.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { ChevronsUpDown, FolderPlus } from "lucide-react";
import { DropdownMenu, DropdownMenuCheckboxItem, DropdownMenuContent, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { Button } from "@/components/ui/button";

/** Those that can be chosen now for a task of `project`: a paused or archived one takes no new work. */
export const alsoOf = (projects: any[], project: any): any[] => projects.filter((p) => project?.together?.includes(p.id));

export function AlsoChange({ others, picked, onPick }: { others: any[]; picked: number[]; onPick: (ids: number[]) => void }) {
  const names = others.filter((o) => picked.includes(o.id)).map((o) => o.name).join(", ");
  return (
    <DropdownMenu>
      <DropdownMenuTrigger render={<Button id="task-also" type="button" variant="outline" size="sm" className="h-8 max-w-full min-w-0 rounded-full px-3 text-sm font-normal"
        title="Other projects this task changes in the same piece of work: it gets its own copy of each, and one Finish puts the work into all of them" />}>
        <FolderPlus className="size-4 shrink-0 text-muted-foreground" aria-hidden="true" /><span className="text-muted-foreground">Also changes</span><span className="truncate">{names || "no other"}</span><ChevronsUpDown className="size-3.5 shrink-0 text-muted-foreground" aria-hidden="true" />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start">
        {others.map((o) => (
          <DropdownMenuCheckboxItem key={o.id} data-project={o.id} checked={picked.includes(o.id)}
            onCheckedChange={(on) => onPick(on ? [...picked, o.id] : picked.filter((id) => id !== o.id))}>{o.name}</DropdownMenuCheckboxItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
