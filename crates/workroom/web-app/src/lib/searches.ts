// What the agent's web search is called, and the words its card is made of. The tool of a search is "WebSearch", or
// "web search through the account ID" when it goes through one of the person's accounts (engine/taken_up.rs,
// SEARCH_THROUGH); the account is called by its id, which holds no space.

import { whole } from "./figures";

/** A search that goes through one of the person's accounts, or through none of them (`account: null`). */
export type Search = { account: string | null };

const THROUGH = /^web search through the account (\S+)$/;

/** What the tool's name says of the search: null where it is no search at all. */
export function searchOf(tool: unknown): Search | null {
  if (tool === "WebSearch") return { account: null };
  const through = typeof tool === "string" ? THROUGH.exec(tool) : null;
  return through ? { account: through[1] } : null;
}

/** What the agent wants, in a few words, for a card of a search: the title, and what "always allow" lets it do. An
 *  "always" of an account's search holds for that account alone, so the title names it there. */
export function searchWords(search: Search): [string, string] {
  const through = search.account ? `search the web through the account ${search.account}` : "search the web";
  return ["wants to search the web", through];
}

// ------------------------------------------------------------------ turns and searches counted together

/** So many turns and searches, in words: "1 turn", "3 searches", "1 turn and 3 searches"; "0 turns" for none of both.
 *  An answer without the fields (undefined) counts as 0. The counts keep the thousands separator, as `whole` gives it. */
export function ran(turns?: number, searches?: number): string {
  const t = turns ?? 0, s = searches ?? 0;
  if (t && s) return `${whole(t)} ${t === 1 ? "turn" : "turns"} and ${whole(s)} ${s === 1 ? "search" : "searches"}`;
  if (s) return `${whole(s)} ${s === 1 ? "search" : "searches"}`;
  return `${whole(t)} ${t === 1 ? "turn" : "turns"}`;
}
/** What the row does not know, turns and searches together: how many of either reported no cost, and no tokens. An
 *  answer without the fields counts as 0. */
export function missingOf(row: { turns_without_cost?: number; searches_without_cost?: number; turns_without_tokens?: number; searches_without_tokens?: number }): { cost: number; tokens: number } {
  return { cost: (row.turns_without_cost ?? 0) + (row.searches_without_cost ?? 0), tokens: (row.turns_without_tokens ?? 0) + (row.searches_without_tokens ?? 0) };
}
/** True where a turn or a search is in the row. */
export function somethingRan(row: { turns?: number; searches?: number }): boolean {
  return (row.turns ?? 0) + (row.searches ?? 0) > 0;
}
