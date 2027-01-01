// The details beside or over a task's conversation: whether they show, what opens and closes them, and their keys.
import { useCallback, useEffect, useLayoutEffect, useMemo, useState } from "react";
import { logAction } from "@/components/workbench/log";
import { useNarrow } from "@/hooks/use-narrow";
import { useKey, useKeyWords } from "../lib/keys";
import type { Tab } from "../lib/openTask";
import { DETAILS_KEY, useKeptOpen } from "../lib/panels";

// Two tasks may show, the second beside the first (shell/Beside.tsx): the details' keys are for the one the person is in,
// or else for the open one; none lies under the other then.
function forThisTask(frame: HTMLElement): boolean {
  const at = document.activeElement?.closest(".task-frame") ?? [...document.querySelectorAll(".task-frame")].find((f) => !f.closest("[inert]"));
  return at === frame;
}

export function useDetails(frame: HTMLElement) {
  // The details beside the conversation, as Claude's app has its side panel: where the page is wide enough for both,
  // they sit beside it, shown or hidden by the button in the task's head or Ctrl Alt B, and this browser remembers which.
  // Where it is not (under 760 px beside the side column, or a phone), they open over the conversation from the same
  // button and close again, and never push the conversation up or go under it.
  const [docked, setDocked] = useKeptOpen(DETAILS_KEY);
  const [info, setInfo] = useState(false);
  const narrow = useNarrow(useMemo(() => frame.closest<HTMLElement>("[data-place]") ?? frame, [frame]));
  const detailsShown = narrow ? info : docked;
  // The panel holds the task's other views as tabs, as Claude Code's panes do, beside the conversation or over it on a
  // narrow page or a phone: the conversation stays where it is while the changes, the record or the messages are read
  // in the panel. Every size has the same parts in the same places; only where the panel sits changes.
  const toggleDetails = useCallback(() => {
    logAction("task.details", { open: !detailsShown, over: narrow });
    if (narrow) setInfo((x) => !x); else setDocked((x) => !x);
  }, [narrow, detailsShown, setDocked]);
  const openDetails = () => { if (narrow) setInfo(true); else setDocked(true); };
  return { docked, info, setInfo, narrow, detailsShown, toggleDetails, openDetails };
}

/** What follows from where the details stand: the classes on the frame, and the keys, which it gives back in words. It
 *  is apart from `useDetails` so that its effects run after those of what the page reads, as they always have. */
export function useDetailsFrame(frame: HTMLElement, tab: Tab, { docked, info, setInfo, narrow, toggleDetails, openDetails }: ReturnType<typeof useDetails>) {
  // The frame around the task (#task) says whether the panel is widened for a tab and whether it is open over the page.
  useEffect(() => { frame.classList.toggle("side-wide", tab !== "session"); }, [frame, tab]);
  // Asked for a tab other than Overview (Review changes, a slash command, a link), a hidden panel opens on it.
  useEffect(() => {
    if (tab === "session") return;
    openDetails();
  }, [tab]);
  // Both before the effects of what stands in the panel: a mark's lines are brought into view there, which takes one that shows.
  useLayoutEffect(() => { frame.classList.toggle("info-open", info && narrow); }, [frame, info, narrow]);
  useLayoutEffect(() => { frame.classList.toggle("details-shut", !docked); }, [frame, docked]);
  // Opened over a narrow page, the details close when the page grows wide enough for them to sit beside it.
  useEffect(() => { if (!narrow) setInfo(false); }, [narrow]);
  useEffect(() => {
    const close = (e: MouseEvent) => { if (e.target === frame) setInfo(false); };
    frame.addEventListener("click", close);
    return () => { frame.removeEventListener("click", close); frame.classList.remove("side-wide", "info-open", "details-shut"); };
  }, [frame]);
  // Their keys show or hide them; Escape closes them where they are open over the conversation, unless a menu or a dialog
  // is open and takes its own Escape.
  useKey("details", () => { if (forThisTask(frame)) toggleDetails(); });
  const detailsKeys = useKeyWords("details");
  useEffect(() => {
    const keys = (e: KeyboardEvent) => {
      if (e.key === "Escape" && info && narrow && !frame.closest("[inert]") && !document.querySelector(".overlay:not([hidden]), [data-slot$=-content][data-open]")) setInfo(false);
    };
    window.addEventListener("keydown", keys);
    return () => window.removeEventListener("keydown", keys);
  }, [info, narrow, frame]);
  return detailsKeys;
}
