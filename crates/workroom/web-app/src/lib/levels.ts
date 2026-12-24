// Where a project's values come from: the levels, in the one order the server and the docs use (docs/agents.md,
// "Where these settings come from"). Nearest last: Workroom's own default, this computer's settings, the organization's
// limit, the project's own value. The page only puts these into words.
import { CHOICE_WORDS } from "./settingWords";

export type Level = "builtin" | "computer" | "org" | "project";
export type LevelRow = {
  key: string; label: string; section: string; choice_labels?: Record<string, [string, string]>;
  levels: Record<Level, string | null>; computer_by: string; variable: string;
  in_use: string | null; from: Level | "none"; held: boolean; not_as_set?: string | null; project_can: boolean; org_can: boolean; list?: boolean;
};
export type Levels = {
  order: Level[]; org: { id: string; name: string }; rows: LevelRow[];
  new_work: { levels: Record<Level, string | null>; in_use: string | null; from: Level | "none" };
};

// The keys an organization can hold back, in the order its org.md writes them.
export const LIMIT_KEYS = ["rules.edits", "rules.commands", "rules.read_commands", "rules.other_tools", "messages.reach", "sessions.reach", "sandbox.off"];

export const levelName = (l: Level, org: string) =>
  l === "builtin" ? "Workroom's default" : l === "computer" ? "This computer" : l === "org" ? org : "This project";

// A value as a person reads it: a choice's label where the setting has one, else its word; an empty list is "none".
export function valueWords(r: { choice_labels?: Record<string, [string, string]> } | undefined, v: string | null): string {
  if (v === null) return "";
  if (v === "") return "none";
  return r?.choice_labels?.[v]?.[0] ?? CHOICE_WORDS[v] ?? v;
}

// What an organization's limit lets through, for a choice in its editor: the words stricter than none at all.
// "allow" ("goal" for a reach, "always" for working without a sandbox) hold nothing back, so they are "No limit".
export function limitChoices(key: string, words: string[]): string[] {
  const loosest = key.endsWith(".reach") ? "goal" : key === "sandbox.off" ? "always" : "allow";
  return words.filter((w) => w !== loosest);
}

// How strict a rule's word is: an organization's limit lets through its own word and stricter ones.
const RANK: Record<string, number> = { allow: 2, ask: 1, deny: 0 };
export function looserThan(word: string, limit: string | null | undefined): boolean {
  return !!limit && (RANK[word] ?? 0) > (RANK[limit] ?? 0);
}
