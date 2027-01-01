import { useEffect, useMemo, useState } from "react";
import { api } from "../lib/api";
import type { Place } from "../lib/openTask";
import { toast } from "../lib/toast";
import type { Ev } from "./conversation";

// A long conversation is read from its last events only. A place asked for that lies before them (`first`: the first event
// there is) is read with what was said around it, and shown above the rest.
type EarlyPart = { events: Ev[]; earlier: boolean; speaker: string };
export function useEarlyPart(id: number, place: (Place & { n: number }) | undefined, first: number | undefined): EarlyPart | undefined {
  const [part, setPart] = useState<EarlyPart>();
  const missing = !!place?.entry && first !== undefined && place.entry < first;
  useEffect(() => {
    if (!missing) return;
    let on = true;
    api<EarlyPart>("GET", `/api/tasks/${id}/around?entry=${place.entry}`)
      .then((r) => { if (on) setPart(r); }, (e: Error) => { if (on) toast(`That part of the conversation could not be read: ${e.message}`, true); });
    return () => { on = false; };
  }, [id, place, missing]);
  return useMemo(() => {
    const events = part?.events.filter((e) => first !== undefined && e.id < first);
    return part && events?.length ? { ...part, events } : undefined;
  }, [part, first]);
}
