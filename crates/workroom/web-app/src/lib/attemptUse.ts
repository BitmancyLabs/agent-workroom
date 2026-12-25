// What attempts at the same work used, said in one unit for all of them, so that two can be compared: on the page of
// several attempts (task/AttemptCard.tsx) and on the card of a suggestion that was tried (task/TrySuggestion.tsx).
/* eslint-disable @typescript-eslint/no-explicit-any */
import { compact, dollars, NOT_KNOWN } from "./figures";

/** One of them said its tokens and no dollars: then tokens are said for all. What is hidden (`used` null) says neither. */
export const inTokens = (attempts: any[]): boolean => attempts.some((a) => a.used && a.used.cost_usd === null && a.used.tokens !== null);

const but = (missing: number) => (missing ? `, and ${missing === 1 ? "1 turn" : `${missing} turns`} ${NOT_KNOWN}` : "");

/** What one of them used. `beside`: where tokens are said for all, its dollars too where they are known. */
export function usedWords(a: any, tokensForAll: boolean, beside = false): string {
  const { cost_usd, cost_missing, tokens, tokens_missing } = a.used;
  const spent = cost_usd === null ? "" : `${dollars(cost_usd)}${but(cost_missing)}`;
  if (tokensForAll && tokens !== null) return `${compact(tokens)} tokens${but(tokens_missing)}${beside && spent ? ` · ${spent}` : ""}`;
  if (spent && (!tokensForAll || beside)) return spent;
  return cost_missing || tokens_missing || spent ? NOT_KNOWN : a.state === "new" ? "Nothing yet" : a.state === "working" ? "Said when its turn ends" : NOT_KNOWN;
}
