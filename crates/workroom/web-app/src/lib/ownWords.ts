// A quick check made from a person's own sentences (engine/own_words.rs), as the project's row keeps it.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { commandWaits, isResting, lineOf, restWhy } from "./words";

/** The command such a check is once the person said yes: the page shows none of it. */
export const OWN_COMMAND = "python3 quick-check/look.py";

/** One sentence as Workroom tried it: what the check lets through and what it catches, or why no program can check it. */
export type OwnRow = {
  sentence: string; can: boolean; needs?: "judge" | "internet"; why?: string;
  example?: string; file?: string; place?: string; was?: string; becomes?: string; says?: string;
  /** What it finds in the person's own files as they are (`finds` in all, the first of them in `found`), and the files or
   *  tables it could not check (`misses`, `missed`). `left`: files there was no time for. */
  finds?: number; found?: string[]; misses?: number; missed?: string[]; left?: number;
};
export type OwnWords = {
  sentences: string[]; asked: number; task: number; yes: string;
  /** `changed`: these rules came in the place of ones the person had said yes to, without being asked for. */
  shown: { state: "ready" | "none" | "not_ready"; why: string; rows: OwnRow[]; tree: string; changed?: boolean;
    /** What the agent is sent to mend it, the round of mending it is in (0: none), and that no more follow. */
    ask?: string; round?: number; over?: boolean;
    /** A file is too big to try it on, or the time was up: the rules are not at fault. */
    slow?: boolean } | null;
  /** The check in the project that the person said yes to. */
  used?: { tree: string; task: number; sentences: string[] } | null;
};

export function ownWordsOf(project: any): OwnWords | null {
  try { return JSON.parse(project?.own_words || "null"); } catch { return null; }
}

/** Whether agents use the check that is in the project now. `over`: the task with the card is merged, so what the card
 *  shows is what the project has. */
export const ownWordsUsed = (project: any, own: OwnWords | null, over: boolean) =>
  project?.quick_check === OWN_COMMAND && !!own?.used?.tree && (!over || own.shown?.tree === own.used.tree);

/** What the person reads in the card's place while they have nothing to say yes to: what is waited for, and whether it
 *  is for them. `asks`: requests of the agent's that wait for their answer. Null when the card itself is to be shown.
 *  That Workroom tries it is said only while it does (`own_words_tries`, from the server): a task at rest with nothing to
 *  show may have been cut before its agent wrote anything. */
export function ownWordsWaits(own: OwnWords | null, task: any, asks: number): { state: string; title: string; words: string } | null {
  if (!own || own.asked !== task.id || own.task !== task.id || own.yes || own.used?.task === task.id) return null;
  const nothing = "There is nothing for you to do. You are shown what the check catches before anything uses it.";
  if (asks) return { state: "asks", title: "It waits for your answer", words: "The agent asks you something above, and nothing goes on until you answer. Making this check needs no command: if it asks for one you cannot judge, you can press Deny, and it goes on without it." };
  const line = lineOf(task), heavy = commandWaits(task);
  if (line) return { state: "line", title: "It waits for its turn", words: `${line.words ? `${line.words.replace(/\.$/, "")}. ` : ""}It goes on by itself. ${nothing}` };
  if (heavy) return { state: "room", title: "It waits for room on this computer", words: `Other work runs first, then it goes on by itself. ${nothing}` };
  // Its next turn starts by itself: after a usage limit, after a restart of Workroom.
  if (isResting(task)) return { state: "rests", title: task.waits.for === "limit" ? "It waits for your account" : "It goes on by itself soon", words: `${restWhy(task)} ${nothing}` };
  if (task.state === "working") return own.shown?.round ? { state: "mends", title: "The agent mends its rules", words: `Workroom tried them, and not all worked. This is time ${own.shown.round} of at most 3. ${nothing}` }
    : { state: "writes", title: "The agent writes it", words: `Then Workroom tries it on your files. ${nothing}` };
  if (task.state === "idle" && !own.shown) return task.own_words_tries ? { state: "tries", title: "Workroom tries it on your files", words: nothing }
    : { state: "stands", title: "The agent has stopped", words: "The check is not made yet, and nothing goes on by itself. Write below what the agent is to do, such as: go on." };
  return null;
}

export const READS = "plain text, Markdown, CSV, Word (.docx) and Excel (.xlsx) files";
