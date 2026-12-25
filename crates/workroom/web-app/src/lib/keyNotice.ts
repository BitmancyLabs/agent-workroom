import { useRef, useSyncExternalStore } from "react";

// A message that looks like it holds a key was not sent: the server says so (api/key_notice.rs), and the call that
// carried it (lib/call.ts) waits here for what the person chooses in shell/KeyNotice.tsx.

/** What the server found: each key, with the attached file it stands in; and whether one is an agent program's sign-in. */
export type KeyFound = { found: { key: string; file: string | null }[]; accounts: boolean };
/** Take it out, send it anyway, or neither ("": the message stays as it is, not sent). */
export type KeyChoice = "out" | "anyway" | "";

let up: { words: string; at: KeyFound; done: (c: KeyChoice) => void } | null = null;
let taken: string[] = [];
const fns = new Set<() => void>();
const set = (now: typeof up) => { up = now; for (const fn of fns) fn(); };
/** Says whether the notice is up, now and each time that changes, until what it gives is called. */
export function onKeyNotice(say: (asking: boolean) => void) {
  const fn = () => say(!!up);
  fns.add(fn); fn();
  return () => { fns.delete(fn); };
}
export const useKeyNotice = () => useSyncExternalStore((fn) => { fns.add(fn); return () => fns.delete(fn); }, () => up);

// One notice at a time: another waits for its turn.
let last: Promise<unknown> = Promise.resolve();
export function askAboutKey(words: string, at: KeyFound): Promise<KeyChoice> {
  const mine = last.then(() => new Promise<KeyChoice>((ok) => {
    taken = [];
    set({ words, at, done: (c) => { if (c === "out") taken = at.found.map((f) => f.key); set(null); ok(c); } });
  }));
  last = mine;
  return mine;
}

/** A new send begins: what was taken out of an earlier one is not taken out of it, should it fail for another reason. */
export const nothingTaken = () => { taken = []; };

/** After a send that was refused: what takes the key out of the box's words, once the person chose that; else it leaves
 *  them as they are. */
export function takenOut(): (words: string) => string {
  const keys = taken;
  return (words) => keys.reduce((now, key) => now.split(key).join(""), words);
}

/** For a button that sends words no box shows: what was taken out of them stays out at the next press. */
export function useKeptWords() {
  const kept = useRef({ from: "", to: "" });
  return async <T,>(text: string, send: (words: string) => Promise<T>): Promise<T> => {
    const words = kept.current.from === text ? kept.current.to : text;
    try { return await send(words); } catch (e) { kept.current = { from: text, to: takenOut()(words) }; throw e; }
  };
}
