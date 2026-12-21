// A tab left open while Workroom is updated goes on running the page it was loaded with: it reads the new program's
// answers and may count or show them as the old page did. The page carries which one it is (index.html's
// `page-build`), and the state, read again as soon as the connection is back, says which one is served now. When they
// differ, a line under the top bar says so and offers the reload. It never reloads by itself: words the person has
// typed and not sent are only in this tab, and Reload asks first when there are some.
import { RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { useConfirm } from "@/components/workbench/confirm";
import { logAction } from "@/components/workbench/log";

const loaded = () => document.querySelector<HTMLMetaElement>('meta[name="page-build"]')?.content ?? "";

// Whether a box of the page that shows holds words: a reply, a new task, a note.
const typed = () => [...document.querySelectorAll<HTMLElement>("textarea, [contenteditable=true]")]
  .some((e) => e.getClientRects().length > 0 && !!(e instanceof HTMLTextAreaElement ? e.value : e.innerText).trim());

export function Updated({ now }: { now: string | undefined }) {
  const [dialog, confirm] = useConfirm();
  if (!now || !loaded() || now === loaded()) return null;
  const reload = async () => {
    logAction("page.reload_updated");
    if (typed() && !(await confirm({ name: "reload-updated", title: "Reload now?", body: "What you typed here and have not sent will be lost.", yes: "Reload", no: "Not yet" }))) return;
    location.reload();
  };
  return (
    <div id="page-updated" role="status" className="flex flex-none flex-wrap items-center gap-x-3 gap-y-1 border-b bg-muted px-4 py-2 text-sm">
      {dialog}
      <span className="min-w-0 flex-1 text-pretty">Workroom was updated. This tab still shows the version from before, so some of it may be wrong.</span>
      <Button id="page-updated-reload" size="sm" className="wb-press rounded-full" onClick={() => void reload()}><RefreshCw className="size-3.5" />Reload</Button>
    </div>
  );
}
