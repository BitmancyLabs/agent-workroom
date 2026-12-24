import { createContext, useContext, useLayoutEffect, useState } from "react"

// Whether a part of the page is too narrow for two things side by side (a task's details beside its conversation, another
// page beside a task): 760 px, as page.css's container rule says, or a phone's 640 px window. What lies beside opens over
// it then.
const isNarrow = (el: HTMLElement | null, px: number) => window.innerWidth <= 640 || (!!el && el.clientWidth <= px)

export function useNarrow(el: HTMLElement | null, px = 760) {
  const [narrow, setNarrow] = useState(() => isNarrow(el, px))
  useLayoutEffect(() => {
    const look = () => setNarrow(isNarrow(el, px))
    const ro = new ResizeObserver(look)
    if (el) ro.observe(el)
    window.addEventListener("resize", look)
    look()
    return () => { ro.disconnect(); window.removeEventListener("resize", look) }
  }, [el, px])
  return narrow
}

/** The widest place a page lays itself out in as on a phone: a page asks `useNarrowPlace`, never how wide the window is.
 *  The main place (shell/Shell.tsx) and the one beside a task (shell/Beside.tsx) each say it for the page in them. */
export const PHONE_PX = 640
export const NarrowPlace = createContext(false)
export const useNarrowPlace = () => useContext(NarrowPlace)
