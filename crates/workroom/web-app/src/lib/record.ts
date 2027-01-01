import { useQuery } from "@tanstack/react-query";
import { api } from "./call";
import { queryClient } from "./query";
import { later, readsOf } from "./soon";

// Whether the record checks out. The server answers again from its last check while the record has not changed;
// a fresh check reads the whole record anyway (the first one, and "Check it all again"). It is asked again every 20
// seconds and when the page comes back into view, but not while nobody can see the page, and a few seconds after a
// step that writes to the record.
let fresh = true;
/** Steps that happened and are not in the record yet: `words` says so to a person, and `only_in_memory` why they are not
 *  even on the disk ("" when they are, safe until the record takes them). */
export type Waiting = { steps: number; since: number; why: string; only_in_memory: string; words: string };
type Verified = { ok: boolean; waiting?: Waiting | null; entries?: number; anchored?: number; problems?: { problem: string }[]; checked_ts?: number; command?: string };
export function useVerified() {
  return useQuery<Verified>({
    queryKey: ["verify"],
    queryFn: () => { const f = fresh; fresh = false; return api("GET", `/api/record/verify${f ? "?fresh=1" : ""}`); },
    refetchInterval: 20000, refetchOnWindowFocus: true, retry: false,
  });
}
export function checkRecord(whole = false) {
  if (whole) fresh = true;
  return queryClient.invalidateQueries({ queryKey: ["verify"] });
}
export const recordSoon = later(() => checkRecord(), { ms: 3000, mode: "throttle" }, readsOf([["verify"]])).soon;
