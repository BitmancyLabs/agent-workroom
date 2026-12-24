// A part of the page that is a file of its own (lib/later.ts), drawn once it is here. One that did not come is said in
// plain words, with a way to reload the page: after an update only that brings it.
import type { ReactNode } from "react";
import { RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { ErrorState, LoadingRows } from "@/components/workbench/load-state";
import { hide } from "@/lib/overlay";
import { useLater, type Later } from "@/lib/later";
import { useReload } from "./reload";

export function Fetched<T>({ part, children }: { part: Later<T>; children: (part: T) => ReactNode }) {
  const now = useLater(part);
  const [dialog, reload] = useReload();
  if (now === "coming") return <LoadingRows rows={3} />;
  if (now !== "missing") return children(now);
  return (
    <div data-not-fetched className="kit">
      {dialog}
      <ErrorState name="page" title="This part of the page did not load"
        body="Workroom may have been updated since you opened this page, or the connection dropped. Reload the page to go on. Your work is kept."
        action={<Button id="part-reload" variant="outline" className="wb-press h-10 rounded-full" onClick={() => void reload()}><RefreshCw className="size-4" /> Reload the page</Button>} />
    </div>
  );
}

/** In a dialog's place (`id`, its element in index.html) while it, or what it shows, is not here yet. */
export function WaitingDialog({ id, children = <LoadingRows rows={3} /> }: { id: string; children?: ReactNode }) {
  return (
    <div className="panel" role="dialog" aria-modal="true" aria-label="A part of the page that is not here yet">
      <div className="kit">{children}</div>
      <div className="row"><span className="grow"></span><button data-close className="primary" type="button" onClick={() => hide(id)}>Close</button></div>
    </div>
  );
}
