import { useSyncExternalStore } from "react";

// A dialog of the page is an element of index.html (`.overlay`, shown by taking its `hidden` away), so Escape, a
// click outside it and the page's checks can close it the same way for every dialog, React's or not. React reads
// whether it is open from the element itself.
export function useOpen(el: HTMLElement | null): boolean {
  return useSyncExternalStore((fn) => onShown(el, fn), () => !!el && !el.hidden);
}
/** Calls `fn` when it opens and when it closes, until what this gives back is called. */
export function onShown(el: HTMLElement | null, fn: () => void): () => void {
  if (!el) return () => {};
  const mo = new MutationObserver(fn);
  mo.observe(el, { attributes: true, attributeFilter: ["hidden"] });
  return () => mo.disconnect();
}

// The menus and confirms that close on their own Escape. Only these: the sidebar's and a tooltip's parts are named
// "-content" too (as are tabs), and focus there must not keep Escape from closing a dialog.
const POPUP_SLOTS = ["popover", "dropdown-menu", "dropdown-menu-sub", "select", "alert-dialog", "dialog", "sheet"].map((s) => `[data-slot="${s}-content"]`);
const POPUPS = POPUP_SLOTS.join(","), OPEN_POPUPS = POPUP_SLOTS.map((s) => `${s}[data-open]`).join(",");
/** Whether a menu or a confirm is open, which takes this Escape for itself. Asked before the menus hear the key (they
 *  close on it), so while it is on its way down. */
export const popupTakes = (e: KeyboardEvent) => (e.target instanceof Element && !!e.target.closest(POPUPS)) || !!document.querySelector(OPEN_POPUPS);

// The Escape that something open over the page has taken (the shell says so as the key comes in, shell/Shell.tsx): what
// lies under it, the page beside a task, leaves that one alone.
let taken: Event | null = null;
export function takeEscape(e: Event) { taken = e; }
export const escapeTaken = (e: Event) => taken === e || e.defaultPrevented;

export const byId = (id: string) => document.getElementById(id);
export function show(id: string) { const el = byId(id); if (el) el.hidden = false; }
export function hide(id: string) { const el = byId(id); if (el) el.hidden = true; }
