// The search in Settings: which rows a person's words find.

// The words typed, in small letters. None: nothing is being looked for, and everything shows as it does without a search.
export const wordsOf = (typed: string): string[] => typed.toLowerCase().split(/\s+/).filter(Boolean);

// Whether every word typed is in these texts, in any order: "holds always" finds "Days an “always allow” holds". A word
// in the plural finds the singular too ("changing files", "Changing a file").
export function finds(words: string[], ...texts: (string | null | undefined)[]): boolean {
  const all = texts.filter(Boolean).join(" ").toLowerCase();
  return words.every((w) => all.includes(w) || (w.length > 3 && w.endsWith("s") && all.includes(w.slice(0, -1))));
}

// The rows of one section the words find: by their own words; where none is, all of them when the section's words are
// what was typed ("network" finds the Network section, "ask" does not find every row beside one that says it).
export function rowsFound<R>(words: string[], rows: R[], own: (r: R) => (string | null | undefined)[], section: (string | null | undefined)[]): R[] {
  if (!words.length) return rows;
  const by = rows.filter((r) => finds(words, ...own(r)));
  return by.length ? by : finds(words, ...section) ? rows : [];
}
