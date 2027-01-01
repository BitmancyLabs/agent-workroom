// The menus of the reply box's bar where it stays on one row (page.css, .cm-bar): each shows its picture, and its word only
// while the whole word can be read. How much room there is goes by what else stands in the bar and by the words themselves,
// so it is measured, and not told by the width.
import { useLayoutEffect, type RefObject } from "react";

// What gives its word up first: the agent, which is named elsewhere too, then the mode, whose picture says which it is.
const BARE = [[], ["cm-agent"], ["cm-agent", "cm-mode"], ["cm-agent", "cm-model"], ["cm-agent", "cm-mode", "cm-model"]];

// A word the bar cuts. One as long as it may ever be (the agent's, in page.css) ends in "…" at any width.
const isCut = (e: HTMLElement) => e.scrollWidth > e.clientWidth && !(e.clientWidth + 1 >= parseFloat(getComputedStyle(e).maxWidth));

export function useBarFit(bar: RefObject<HTMLElement | null>) {
  useLayoutEffect(() => {
    const el = bar.current;
    if (!el) return;
    const menus = () => [...el.querySelectorAll<HTMLElement>("#cm-agent, #cm-mode, #cm-model")];
    const fit = () => {
      const oneRow = getComputedStyle(el).flexWrap === "nowrap";
      for (const bare of oneRow ? BARE : [[]]) {
        for (const m of menus()) m.toggleAttribute("data-bare", bare.includes(m.id));
        if (!menus().some((m) => [...m.querySelectorAll<HTMLElement>(".lbl, .lbl-s")].some(isCut))) return;
      }
    };
    const sized = new ResizeObserver(fit), changed = new MutationObserver(fit);
    sized.observe(el);
    changed.observe(el, { childList: true, characterData: true, subtree: true });
    fit();
    return () => { sized.disconnect(); changed.disconnect(); };
  }, [bar]);
}
