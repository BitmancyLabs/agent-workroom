// What an agent can be set to run as (pages/AgentPanel.tsx), without React: the logins of this machine and the one its
// file names that this machine does not list, the models and thinking levels of the program it runs -- a saved value
// the program no longer offers kept as a choice -- whether a model is gone, what a pick under "Runs as" puts in the
// draft, and the sentence under "Runs as".

import { KeyRound } from "lucide-react";
import type { PickOption } from "@/components/workbench/picker";
import { loginOptions, loginOf, readiness, type Account, type Readiness } from "./accounts";

/** What Workroom knows of an agent program's kind for the panel's words: its name, and whether it runs only on a model
 *  server of the person's own. */
export type Kind = { kind: string; name: string; needs_model_server?: boolean };
/** What an agent runs as: its program, and the login of it ("" for the program's own login). */
export type Runs = { kind: string; account: string };

/** The account an agent runs as: the one its file names, or its program's own login (the account named by the kind). */
export const accountOf = (a: Runs, accounts: Account[]) => accounts.find((x) => x.id === (a.account || a.kind));
export const kindName = (kind: string, kinds: Kind[]) => kinds.find((k) => k.kind === kind)?.name ?? kind;

export type Ready = Pick<Readiness, "tone" | "words" | "why">;
// Words that end as a sentence does, to stand before another.
const sentence = (t: string) => { const x = t.trim(); return `${x.charAt(0).toUpperCase()}${x.slice(1)}${/[.!?]$/.test(x) ? "" : "."}`; };
/** How the account an agent runs as stands, in Accounts' words; an account this machine does not list is said so. */
export function readyOf(a: Runs, accounts: Account[] | undefined): Ready | null {
  if (!accounts) return null;
  const acct = accountOf(a, accounts);
  if (!acct) return { tone: "muted", words: "Account not known", why: "This machine's settings do not list the account it runs as." };
  return readiness(acct);
}

/** What can be picked under "Runs as": every login this machine lists, and -- when the agent's file names one this
 *  machine does not list -- that one at the end, kept as a choice and said what it is. While the accounts have not
 *  answered, that one choice alone, with no description. */
export function runsOptionsOf(d: Runs, accounts: Account[] | undefined, kinds: Kind[]): PickOption[] {
  const runsAs = d.account || d.kind;
  const options = accounts ? loginOptions(accounts) : [];
  if (options.some((o) => o.value === runsAs)) return options;
  const needsServer = kinds.find((k) => k.kind === d.kind)?.needs_model_server === true;
  return [...options, { value: runsAs, label: d.account || kindName(d.kind, kinds), group: kindName(d.kind, kinds), icon: KeyRound,
    description: !accounts ? undefined : d.account ? "Not in this machine’s settings" : needsServer ? "Runs only on a model server of yours: pick one of its accounts" : "Not on this machine" }];
}

/** What a pick under "Runs as" puts in the draft: a login of the same program only changes the account; another program
 *  brings its kind and account, and empties the model and the thinking level. Nothing for an id Accounts does not
 *  list. */
export function pickOf(v: string, d: Runs, accounts: Account[] | undefined): Partial<Runs & { model: string; effort: string }> | null {
  const l = accounts && loginOf(v, accounts);
  if (!l) return null;
  return l.kind === d.kind ? { account: l.account } : { ...l, model: "", effort: "" };
}

/** What can be picked for "Model": the program's default, then the models it offers, and -- when the file names one it
 *  does not offer -- that one at the end, kept as a choice. */
export function modelOptionsOf(model: string, prog: { models?: { value: string; name: string }[] } | undefined): PickOption[] {
  const models: { value: string; name: string }[] = prog?.models ?? [];
  const options: PickOption[] = [{ value: "", label: "The program’s default", description: "Whatever the program picks when no model is named" },
    ...models.filter((m) => m.value !== "").map((m) => ({ value: m.value, label: m.name, description: m.name !== m.value ? m.value : undefined }))];
  if (model && !options.some((o) => o.value === model)) options.push({ value: model, label: model, description: "As its file names it" });
  return options;
}

/** Whether a model the file names is gone: the program lists models of its own, and the account has none that answers
 *  for it. */
export function modelGone(model: string, acct: { model: string | null } | undefined, prog: { models?: { value: string }[] } | undefined): boolean {
  const models = prog?.models ?? [];
  return !acct?.model && !!model && models.some((m) => m.value !== "") && !models.some((m) => m.value === model);
}

/** What can be picked for "Thinking": the program's default, then the levels it offers (the choices' when it names
 *  none), and -- when the file names one it does not offer -- that one at the end, kept as a choice. */
export function effortOptionsOf(effort: string, prog: { efforts?: string[] } | undefined, choices: string[]): PickOption[] {
  const levels = prog?.efforts?.length ? prog.efforts : choices;
  const options: PickOption[] = [{ value: "", label: "The program’s default", description: "No thinking level is named" }, ...levels.map((e) => ({ value: e, label: e }))];
  if (effort && !options.some((o) => o.value === effort)) options.push({ value: effort, label: effort, description: "As its file names it" });
  return options;
}

/** The sentence under "Runs as": what it runs, whether this machine has it and it is signed in, and where another login
 *  comes from. `problem` is what Accounts' answer said when it failed. */
export function runsHelpOf(d: Runs, accounts: Account[] | undefined, prog: { found: boolean } | undefined, kinds: Kind[], problem: string | null): string {
  if (problem !== null) return `Accounts didn’t load: ${problem}`;
  const acct = accounts ? accountOf(d, accounts) : undefined;
  const ready = acct ? readyOf(d, accounts) : null;
  return [`It runs ${kindName(d.kind, kinds)}.`,
    (acct ? !acct.found : prog && !prog.found) ? "It is not installed on this machine: see Agent programs below."
      : ready && ready.tone !== "green" ? sentence(ready.why) : null,
    "Accounts adds another login, key or model server."].filter(Boolean).join(" ");
}
