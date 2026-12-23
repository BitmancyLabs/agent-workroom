// A quick check made from a person's own sentences (engine/own_words.rs), as the project's row keeps it.
/* eslint-disable @typescript-eslint/no-explicit-any */

/** The command such a check is once the person said yes: the page shows none of it. */
export const OWN_COMMAND = "python3 quick-check/look.py";

/** One sentence as Workroom tried it: what the check lets through and what it catches, or why no program can check it. */
export type OwnRow = {
  sentence: string; can: boolean; needs?: "judge" | "internet"; why?: string;
  example?: string; file?: string; place?: string; was?: string; becomes?: string; says?: string;
};
export type OwnWords = {
  sentences: string[]; task: number; yes: string;
  /** `changed`: these rules came in the place of ones the person had said yes to, without being asked for. */
  shown: { state: "ready" | "none" | "not_ready"; why: string; rows: OwnRow[]; tree: string; changed?: boolean } | null;
  /** The check in the project that the person said yes to. */
  used?: { tree: string; sentences: string[] } | null;
};

export function ownWordsOf(project: any): OwnWords | null {
  try { return JSON.parse(project?.own_words || "null"); } catch { return null; }
}

/** Whether agents use the check that is in the project now. `over`: the task with the card is merged, so what the card
 *  shows is what the project has. */
export const ownWordsUsed = (project: any, own: OwnWords | null, over: boolean) =>
  project?.quick_check === OWN_COMMAND && !!own?.used?.tree && (!over || own.shown?.tree === own.used.tree);

export const READS = "plain text, Markdown, CSV, Word (.docx) and Excel (.xlsx) files";
