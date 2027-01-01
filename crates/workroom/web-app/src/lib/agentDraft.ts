// What stands in an agent's form (pages/AgentPanel.tsx), without React: what the panel shows at first -- an agent's
// file, or a new agent's blank, as the login new work runs as or this machine's default program -- what the person
// changes in it and what is kept of that while the panel is away, what becomes of their changes when the agent's file
// changes meanwhile, and the body a save sends.

import type { NamedAgent } from "./queries";

/** What the form holds: an agent's file as the panel reads it, or a new agent's blank. */
export type Draft = Omit<NamedAgent, "ok" | "file" | "problem" | "id"> & { id?: string };

// An agent's decision rights, written in its own instructions under these three headings (docs/agents.md).
export const RIGHTS = "## Decides alone\n- \n\n## Asks you about\n- \n\n## Never\n- \n";
export const RIGHTS_HEAD = /^#{2,3}\s*(Decides alone|Asks you about|Never)\s*$/im;
export const BLANK: Draft = { name: "", about: "", kind: "claude", account: "", model: "", effort: "", mode: "", tools: [], instructions: "", messages: "", suggests: "", workspace: "" };

/** An agent's file as the form holds it: the choice the page shows as "" stands as "": the file's "both" for the
 *  messages, its "self" for the suggests -- the menu's empty choice there is "self", as optionsOf is given it. */
export const draftOf = (a: NamedAgent): Draft => ({ id: a.id, name: a.name, about: a.about ?? "", kind: a.kind, account: a.account ?? "", model: a.model ?? "",
  effort: a.effort ?? "", mode: a.mode ?? "", tools: a.tools ?? [], instructions: a.instructions ?? "", messages: a.messages === "both" ? "" : a.messages ?? "",
  suggests: a.suggests === "self" ? "" : a.suggests ?? "", workspace: a.workspace ?? "" });

/** Two drafts are the same when every field is, a list of tools in any order: the page does not keep the file's order
 *  of the tools -- switching one off and on again puts its id last in the draft -- and that is no change. */
export const same = (a: Draft, b: Draft) => JSON.stringify({ ...a, tools: [...a.tools].sort() }) === JSON.stringify({ ...b, tools: [...b.tools].sort() });

const sorted = (v: unknown) => JSON.stringify(Array.isArray(v) ? [...v].sort() : v);
/** What `to` changed of `from`, field by field; a list in another order is the same list. */
export const changes = (from: Draft, to: Draft): Partial<Draft> =>
  Object.fromEntries(Object.entries(to).filter(([k, v]) => sorted(v) !== sorted(from[k as keyof Draft])));

/** What the person changed and has not saved, by organization and agent ("" for a new one). Looking something up on another
 *  page (Accounts, say, to see what a choice is) takes the panel away, and what was changed waits here until it is saved
 *  or the person closes it. A reload forgets it. Only what they changed is kept: the rest is the agent's file as it is
 *  when the panel opens again, so an old copy never stands in for a newer file. */
export const unsaved = new Map<string, Partial<Draft>>();
export const placeOf = (org: string, id: string) => `${org}/${id}`;

/** The login new work runs as, as the form's first pick of it: a program and its account ("" for the program's own
 *  login). */
export type Login = { kind: string; id: string; default?: boolean };

/** What a new agent runs as when the login new work runs as answers: its program, and its account. */
export const asNewWork = (x: Draft, w: Login): Draft => ({ ...x, kind: w.kind, account: w.default ? "" : w.id });

/** What the form takes when the programs answer, for a new agent no one has chosen for yet: this machine's default
 *  program and its own login, unless the person has named a model or a thinking level. The accounts' answer may have
 *  put another login of that program there: the effect runs only while the person has not picked a login, so such an
 *  account was put there by the form itself, and it goes back to "". Where the program and the account already stand
 *  so, the very same draft comes back, so that nothing is drawn anew. */
export const onDefault = (x: Draft, defaultKind: string): Draft =>
  x.model || x.effort || (x.kind === defaultKind && !x.account)  ? x : { ...x, kind: defaultKind, account: "" };

/** What a new agent takes when the accounts answer: the login new work runs as, unless the person has named a model or
 *  a thinking level -- then it keeps the way it stands. */
export const onAccounts = (x: Draft, w: Login): Draft => (x.model || x.effort ? x : asNewWork(x, w));

/** Whether the person has chosen how a new agent thinks: what was kept holds a program or an account of it. */
export const choseBefore = (kept: Partial<Draft> | undefined) => !!kept && ("kind" in kept || "account" in kept);

/** What stands in the form at first: an agent's file as it is, or a new agent's blank -- running as the login new work
 *  runs as when Accounts has one that is not every program's own, else as this machine's default program. */
export function firstOf(start: NamedAgent | null, o: { begun: string; defaultKind?: string; newWork?: Login }): Draft {
  const blank: Draft = { ...BLANK, workspace: o.begun };
  if (start) return draftOf(start);
  if (o.newWork) return asNewWork(blank, o.newWork);
  return { ...blank, kind: o.defaultKind ?? BLANK.kind };
}

/** What the kept `unsaved` holds for the draft now: what the person changed of the file the draft stands on. For a new
 *  agent, how it runs as follows too until the person picks it or names a model of it, so the accounts' answer moves it
 *  while nothing of it is chosen. */
export function keptOf(first: Draft, d: Draft, o: { isNew: boolean; chose: boolean }): Partial<Draft> {
  const mine = changes(first, d);
  if (!o.isNew) return mine;
  if (o.chose || d.model || d.effort) Object.assign(mine, { kind: d.kind, account: d.account });
  else { delete mine.kind; delete mine.account; }
  return mine;
}

/** What the form holds when it is opened: the file as it now stands, with what was kept of the person's changes. */
export const opened = (first: Draft, kept: Partial<Draft> | undefined): Draft => ({ ...first, ...kept });

/** What the form shows when the agent's file changes meanwhile: the file as it is now, with the person's own changes
 *  -- what they changed since the form last stood on the file -- put on it. */
export const putOn = (file: Draft, stoodOn: Draft, d: Draft): Draft => ({ ...file, ...changes(stoodOn, d) });

/** The body a save sends: what the person typed is trimmed; the workspace only when it differs from the file's (a new
 *  agent's counts from the empty, so it is in when the person gave it one); the messages and the suggests keys only
 *  where Workroom knows that choice. */
export type SaveBody = Omit<Draft, "id" | "account_gone" | "pause">;
export function saveBody(d: Draft, o: { start?: Pick<NamedAgent, "workspace"> | null; messagesKnown: boolean; suggests: string[] }): SaveBody {
  return { ...(d.workspace !== (o.start?.workspace ?? "") ? { workspace: d.workspace } : {}),
    name: d.name.trim(), about: d.about.trim(), kind: d.kind, account: d.account, model: d.model.trim(),
    effort: d.effort, mode: d.mode, tools: d.tools, instructions: d.instructions,
    ...(o.messagesKnown ? { messages: d.messages ?? "" } : {}), ...(o.suggests.length ? { suggests: d.suggests ?? "" } : {}) };
}
