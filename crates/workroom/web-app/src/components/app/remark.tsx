// The box for a remark on marked words (task/RemarkBox.tsx), which is fetched after the page shows: drawn over the page
// once it is here.
import { useEffect } from "react";
import { createPortal } from "react-dom";
import { laterPages, useLater } from "@/lib/later";
import type { RemarkProps } from "@/lib/marks";
import { toast } from "@/lib/toast";

export function Remark(p: RemarkProps) {
  const pages = useLater(laterPages);
  const missing = pages === "missing", { onClose } = p;
  useEffect(() => { if (missing) { toast("This part of the page did not load. Reload the page to go on.", true); onClose(); } }, [missing]); // eslint-disable-line react-hooks/exhaustive-deps
  return typeof pages === "object" ? createPortal(<pages.RemarkBox {...p} />, document.body) : null;
}
