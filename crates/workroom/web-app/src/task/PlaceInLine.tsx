// One thing's place in a line: what it waits for, how many are ahead of it, and what the person can do about it. It
// knows nothing of what stands in the line, so every line of Workroom's is shown and worked the same way.
import type { ReactNode } from "react";
import { Button } from "@/components/ui/button";

export function PlaceInLine({ words, why, onFirst, onOut, children }: {
  /** Where it stands, as "Waiting for room: 2 ahead of it". */
  words: string;
  /** What it waits for, named. */
  why?: string;
  /** Let it go first; left out where that changes nothing. */
  onFirst?: () => void;
  /** Take it out of the line. */
  onOut?: () => void;
  /** What else can be done with it, as buttons. */
  children?: ReactNode;
}) {
  return (
    <div role="status" data-place-in-line className="my-2 flex flex-wrap items-center gap-x-3 gap-y-2 rounded-xl bg-muted px-3 py-2 text-sm">
      <span className="min-w-0 basis-60 grow"><b className="font-semibold">{words}</b>{why ? <span className="text-muted-foreground">{` · ${why}`}</span> : null}</span>
      <span className="flex flex-wrap items-center gap-2">
        {onFirst ? <Button size="sm" variant="outline" data-line="first" onClick={onFirst}>Let it go first</Button> : null}
        {children}
        {onOut ? <Button size="sm" variant="ghost" data-line="out" onClick={onOut}>Take it out of the line</Button> : null}
      </span>
    </div>
  );
}
