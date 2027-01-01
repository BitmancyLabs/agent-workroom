// What the page's keys do, wherever the person is in it. Which keys they are is in lib/keys.ts; the side column's are
// heard by the column (components/ui/sidebar.tsx) and the details' by the task (task/useDetails.ts).
import { useLayoutEffect } from "react";
import { logAction } from "@/components/workbench/log";
import type { Here } from "../lib/here";
import { useKey } from "../lib/keys";
import { newTask } from "../lib/newTask";
import { openNext } from "../lib/nextNeeds";
import { byId } from "../lib/overlay";
import { toReplyBox } from "../lib/replyBox";
import { keepKeysInWindows } from "../lib/windowKeys";

/** `strip`: the toast's, which stays in reach while a window is open. */
export function usePageKeys(here: Here | null, strip: HTMLElement | null) {
  useLayoutEffect(() => (strip ? keepKeysInWindows(strip) : undefined), [strip]);
  useKey("jump", () => byId("jump")?.focus());
  useKey("new", () => { logAction("key.new"); newTask(); });
  useKey("next", () => { logAction("key.next"); openNext(here); });
  useKey("reply", () => { logAction("key.reply"); toReplyBox(); });
}
