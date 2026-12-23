// The words a person types, looked for in what was said in every conversation of the open organization (GET /api/find). Typing stays smooth:
// nothing is asked until the typing pauses, and an answer shows only while its words are the ones typed. A search whose
// words have changed since is ended by the next one, so the server does not go on with what nobody waits for.
import { useEffect, useState } from "react";
import { api } from "./call";
import { newest } from "./newest";

/** A place where the words were said: by the person, by the agent of that name, or in a task's own text that somebody
 *  else wrote (a schedule, a coordinator). `entry` is 0 for a task's own text that no message shows. */
export type Hit = {
  task: number; title: string; project_id: number; entry: number; ts: number; by: "person" | "agent" | "task"; agent: string | null; role: string | null;
  before: string; match: string; after: string;
};
export type Found = { state: "off" | "looking" | "found" | "failed"; hits: Hit[]; why?: string };

/** The pause in typing that asks. */
const PAUSE_MS = 200;
/** Fewer characters are in nearly every text; the server refuses them (MIN_FIND in engine/find_said.rs). */
const FEWEST = 2;
const OFF: Found = { state: "off", hits: [] }, LOOKING: Found = { state: "looking", hits: [] };

/** This page's own name for its searches, and their number: another page, of this browser or another, has another name. */
const PAGE = `${Date.now().toString(36)}-${Math.random().toString(36).slice(2)}`;
let asked = 0;

type Answer = { q: string; org: string; hits: Hit[]; why?: string };

/** `org` is the open organization; nothing is asked before it is known, for the answer would be of all of them. */
export function useFound(typed: string, org: string | undefined): Found {
  const words = typed.trim();
  const q = org !== undefined && [...words].length >= FEWEST ? words : "";
  const [reads] = useState(newest);
  const [last, setLast] = useState<Answer | null>(null);
  useEffect(() => {
    if (!q || org === undefined) { reads.passed(); setLast(null); return; }
    const ask = () => api<{ hits: Hit[]; ended?: boolean }>("GET", `/api/find?q=${encodeURIComponent(q)}&org=${encodeURIComponent(org)}&page=${PAGE}&n=${++asked}`)
      .then((r): Answer | null => (r.ended ? null : { q, org, hits: r.hits }), (e: Error): Answer => ({ q, org, hits: [], why: e.message }));
    // One that was ended has no answer: the newer one's is on its way.
    const pause = setTimeout(() => void reads.read(ask, (a) => { if (a) setLast(a); }), PAUSE_MS);
    return () => clearTimeout(pause);
  }, [q, org, reads]);
  if (!q) return OFF;
  // An answer for words typed before, or for the organization that was open then, is not these words' answer: until
  // theirs comes, it is still looked for.
  if (last?.q !== q || last.org !== org) return LOOKING;
  return last.why ? { state: "failed", hits: [], why: last.why } : { state: "found", hits: last.hits };
}
