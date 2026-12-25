// Where a project's values come from: the levels, in the one order the server and the docs use (docs/agents.md,
// "Where these settings come from"). Nearest last: Workroom's own default, this computer's settings, the organization's
// limit, its workspace's limit, the project's own value. The page only puts these into words.
import { CHOICE_WORDS } from "./settingWords";

export type Level = "builtin" | "computer" | "org" | "workspace" | "project";
// Each level's value. The workspace is a level only of a project that is in one, and only of what a workspace can limit.
type Values = Record<Exclude<Level, "workspace">, string | null> & { workspace?: string | null };
// A workspace that holds a value back; `problem`: why it cannot be used, so that everything it could hold back is.
type Holder = { name: string; problem: string | null };
export type LevelRow = {
  key: string; label: string; section: string; choice_labels?: Record<string, [string, string]>;
  levels: Values; computer_by: string; variable: string;
  in_use: string | null; from: Level | "none"; held: boolean; not_as_set?: string | null; project_can: boolean; org_can: boolean; list?: boolean;
  // Its organization sets this limit for everyone in it, so no workspace or project sets its own.
  for_everyone?: boolean;
  // On a task: the workspace that holds it, which can be the one of another project it changes.
  held_by?: Holder;
};
export type Levels = {
  order: Level[]; org: { id: string; name: string }; workspace?: Holder & { id: string }; rows: LevelRow[];
  new_work: { levels: Values; in_use: string | null; from: Level | "none" };
};
// The names of the project's organization and, where it is in one, its workspace.
export type Names = { org: string; workspace?: string };

// Why a value is held back, by whom, for the levels, the rule's own row and a task's Details. "" where neither its organization
// nor a workspace does.
export function heldWords(lv: Levels, r: LevelRow): string {
  if (!r.held) return "";
  const value = valueWords(r, r.in_use);
  if (r.from !== "workspace") return `${lv.org.name} holds this to ${value} for every project in it.`;
  const by = r.held_by ?? lv.workspace;
  return by?.problem ? `The workspace ${by.name} cannot be used, so this is held to ${value}: ${by.problem}.`
    : `The workspace ${by?.name ?? ""} holds this to ${value} for every project in it.`;
}

/** What stands in place of a project's choice where its organization sets it for everyone. */
export const everyoneWords = (lv: Levels, r: LevelRow) => `${lv.org.name} sets this for everyone: at most ${valueWords(r, r.levels.org)}`;
/** What a project's own word does there: a stricter one still holds, any other changes nothing. */
export const ownBesideEveryone = (r: LevelRow, own: string) =>
  `This project has a word of its own, ${valueWords(r, own)}. ${looserThan(r.levels.org ?? "", own) ? "It is stricter, so it still holds." : "It changes nothing."}`;

// The keys an organization can hold back, in the order its org.md writes them.
export const LIMIT_KEYS = ["rules.edits", "rules.commands", "rules.read_commands", "rules.other_tools", "messages.reach", "sessions.reach", "sandbox.off"];

export const levelName = (l: Level, names: Names) =>
  l === "builtin" ? "Workroom's default" : l === "computer" ? "This computer" : l === "org" ? names.org : l === "workspace" ? names.workspace ?? "Its workspace" : "This project";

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
/** The limit on a rule that counts, the organization's or the workspace's, whichever is stricter, and whose it is. */
export function limitOn(lv: Levels | undefined, r: LevelRow | undefined): { word: string | null; by?: string } {
  const org = r?.levels.org ?? null, here = r?.levels.workspace ?? null;
  return here !== null && (org === null || looserThan(org, here)) ? { word: here, by: lv?.workspace?.name } : { word: org, by: lv?.org.name };
}
export function looserThan(word: string, limit: string | null | undefined): boolean {
  return !!limit && (RANK[word] ?? 0) > (RANK[limit] ?? 0);
}
