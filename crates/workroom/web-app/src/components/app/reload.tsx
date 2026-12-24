// Loading the page again, which loses words typed and not sent: asked first when there are some.
import { useConfirm } from "@/components/workbench/confirm";
import { logAction } from "@/components/workbench/log";

// Whether a box of the page that shows holds words: a reply, a new task, a note.
const typed = () => [...document.querySelectorAll<HTMLElement>("textarea, [contenteditable=true]")]
  .some((e) => e.getClientRects().length > 0 && !!(e instanceof HTMLTextAreaElement ? e.value : e.innerText).trim());

/** Load the page again, once the person agreed to lose the words typed in it. The dialog that asks is drawn beside. */
export function useReload() {
  const [dialog, confirm] = useConfirm();
  const reload = async () => {
    logAction("page.reload_updated");
    if (typed() && !(await confirm({ name: "reload-updated", title: "Reload now?", body: "What you typed here and have not sent will be lost.", yes: "Reload", no: "Not yet" }))) return;
    location.reload();
  };
  return [dialog, reload] as const;
}
