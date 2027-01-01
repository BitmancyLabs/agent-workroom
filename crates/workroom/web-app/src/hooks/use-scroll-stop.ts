import { useEffect, useState } from "react"

/** For a box that scrolls on its own: while its content is larger than it, the box is a stop of the Tab key, so that the
 *  arrow keys scroll it; while all of it shows, it is none. Give the box the props and a name of its own (aria-label).
 *  Its size and its children's are followed; a child that comes is seen when the part that calls this is drawn again. */
export function useScrollStop<T extends HTMLElement>() {
  const [box, ref] = useState<T | null>(null)
  const [scrolls, setScrolls] = useState(false)
  useEffect(() => {
    if (!box) return
    const look = () => setScrolls(box.scrollHeight > box.clientHeight + 1 || box.scrollWidth > box.clientWidth + 1)
    const ro = new ResizeObserver(look)
    for (const e of [box, ...box.children]) ro.observe(e)
    return () => ro.disconnect()
  })
  return { ref, tabIndex: scrolls ? 0 : undefined }
}
