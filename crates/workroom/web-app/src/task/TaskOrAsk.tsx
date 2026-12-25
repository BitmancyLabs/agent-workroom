// A task's own page, wherever it is drawn. That of an attempt says in many places which agent did it, so where the person
// had that hidden until they choose (docs/agents.md, "One task for several agents"), it asks first, whatever led here.
import { useState } from "react";
import { EyeOff } from "lucide-react";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/workbench/empty-state";
import { useAppState } from "../lib/appState";
import { hiddenIn, placeOfAttempt } from "../lib/attempts";
import type { Want } from "../lib/openTask";
import { useNav } from "../lib/route";
import { TaskView } from "./TaskView";

/** The attempts whose page the person opened all the same: they are not asked again until the page is loaded anew. */
const opened = new Set<number>();

export function TaskOrAsk({ id, frame, want }: { id: number; frame: HTMLElement; want?: Want }) {
  const st = useAppState();
  const { go } = useNav();
  const [anyway, setAnyway] = useState(() => opened.has(id));
  const t = hiddenIn(st, id);
  // Until it is known whether it is such an attempt, nothing of it is shown.
  if (!st) return null;
  if (anyway || !t) return <TaskView id={id} frame={frame} want={want} />;
  return (
    <div id="t-hidden" className="kit">
      <EmptyState icon={<EyeOff className="size-5" />} title="This attempt’s own page says which agent did it" body="You asked to have that hidden until you choose."
        action={<div className="flex flex-wrap justify-center gap-2">
          <Button type="button" variant="outline" id="t-hidden-open" className="wb-press h-10 rounded-full px-4" onClick={() => { opened.add(id); setAnyway(true); }}>Open it anyway</Button>
          <Button type="button" variant="ghost" id="t-hidden-cancel" className="wb-press h-10 rounded-full px-4" onClick={() => go(placeOfAttempt(t))}>Cancel</Button>
        </div>} />
    </div>
  );
}
