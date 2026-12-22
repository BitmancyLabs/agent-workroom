/* eslint-disable @typescript-eslint/no-explicit-any */
import { useAppState } from "../../lib/appState";

// What each account a task on a project with no settings of its own can run reaches now, as the server builds its
// sandbox (`kinds` of the state): what new work runs as first. The network list is what an account with no server of
// its own reaches; one on a model server reaches only that server, and one with an API key only the key's place.
const placesOf = (k: any) => ((k.network ?? []).length ? k.network.map((x: string) => x.replace(/:443$/, "")).join(", ") : "nothing");
export function reachLines(st: any): { word: string; text: string }[] {
  const kinds: any[] = st?.kinds ?? [];
  return kinds.map((k) => ({ word: k.word, text: k.default ? `New work runs as ${k.name}, which reaches ${placesOf(k)}.` : `${k.name}, in a task you choose it for, reaches ${placesOf(k)}.` }));
}
export const REACH_WORDS = "What each account reaches now";
export function ReachRows() {
  const st = useAppState();
  const lines = reachLines(st);
  if (!lines.length) return null;
  return (
    <div className="setting-extra" id="settings-reach">
      <div className="setting-label">{REACH_WORDS}</div>
      <div className="setting-help">The list above is for an account with no server of its own. An account on a model server reaches only that server, and one with an API key only the key's place.</div>
      {lines.map((l) => <div key={l.word} className="setting-note" data-word={l.word}>{l.text}</div>)}
    </div>
  );
}
