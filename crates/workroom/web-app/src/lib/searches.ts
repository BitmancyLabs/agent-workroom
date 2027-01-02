// What the agent's web search is called, and the words its card is made of. The tool of a search is "WebSearch", or
// "web search through the account ID" when it goes through one of the person's accounts (engine/taken_up.rs,
// SEARCH_THROUGH); the account is called by its id, which holds no space.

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
