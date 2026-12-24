// The page that was put aside (shell/Beside.tsx), as a small button above the reply box: it brings the page back as it was
// left, and its × closes it.
import { X } from "lucide-react";
import { logAction } from "@/components/workbench/log";
import { bringBack, closeBeside } from "../lib/beside";
import { useHere } from "../lib/here";
import { useBeside } from "../lib/route";
import { nameOfPlace } from "./places";

const PART = "wb-press inline-flex h-8 items-center rounded-none border-0 bg-transparent transition-colors duration-(--wb-dur-micro) hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring max-[640px]:h-10";

export function AsideButton() {
  const beside = useBeside();
  const here = useHere();
  if (!beside?.aside) return null;
  const { icon: Ic, words } = nameOfPlace(beside.route, here);
  return (
    <div className="kit mt-2 flex flex-none">
      <div className="inline-flex min-w-0 max-w-full overflow-hidden rounded-full border border-border bg-card text-[13px] text-foreground">
        <button id="t-aside" type="button" className={`${PART} min-w-0 gap-1.5 pl-3 pr-2`} title={`Bring back ${words}, as you left it`} aria-label={`Bring back ${words}`}
          onClick={() => { logAction("beside.back"); bringBack(); }}>
          <Ic className="size-3.5 flex-none text-muted-foreground" /><span className="truncate">{words}</span>
        </button>
        <button id="t-aside-close" type="button" className={`${PART} flex-none border-l border-border pl-2 pr-2.5 text-muted-foreground hover:text-foreground`} title={`Close ${words}`} aria-label={`Close ${words}`}
          onClick={() => { logAction("beside.close"); closeBeside(); }}><X className="size-3.5" /></button>
      </div>
    </div>
  );
}
