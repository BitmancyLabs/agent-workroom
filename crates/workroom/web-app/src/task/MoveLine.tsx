// Who has a task's next move, or why it is the person's now, in one line under what the task says: "Waiting for
// nightly-script, last seen 12m ago". Nothing where there is nothing to say of it.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { Hourglass } from "lucide-react";
import { Pill } from "@/components/app/pill";
import { cn } from "@/lib/utils";
import { moveOf, moveWords } from "../lib/move";

/** The same on the board, beside the kit's state badges. */
export const MakerBadge = () => <Pill tone="muted" icon={Hourglass}>Waiting for someone else</Pill>;

export function MoveLine({ task, className }: { task: any; className?: string }) {
  const words = moveWords(task);
  if (!words) return null;
  return <div data-move={moveOf(task).who} className={cn("text-xs text-muted-foreground wrap-anywhere", className)}>{words}</div>;
}
