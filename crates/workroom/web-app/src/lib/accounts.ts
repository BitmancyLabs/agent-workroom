// Accounts: the logins, API keys and model servers agents run as, as GET /api/accounts lists them, and how each stands.
import type { ComponentType } from "react";
import { CircleAlert, CircleCheck, CircleDashed, CircleHelp, Hourglass, KeyRound, ShieldCheck, Terminal } from "lucide-react";
import type { Tone } from "@/components/app/pill";
import type { PickOption } from "@/components/workbench/picker";
import { dateTime, restEnds } from "./time";
import { send } from "./api";

export type Key = { set: boolean; usable: boolean; last4?: string; set_at?: number; host?: string; port?: number; header?: string; why?: string };
export type Quota = { name?: string; used?: number; limit?: number; remaining?: number; used_percent?: number; remaining_fraction?: number; unlimited?: boolean; resets?: number | string };
type AccountUsage = {
  /** Why a signed-in program did not say how much of its plan is used, or nothing newer than `as_of`. */
  plan_why?: string;
  /** When `quotas` are from (Unix seconds), when they are not new. */
  as_of?: number;
  /** What a turn's messages said since, and when (Unix seconds): from inside a sandbox, so only shown. */
  from_turn?: { at: number; quotas: Quota[] };
  /** The program is being asked again: a newer answer comes soon. */
  asking?: boolean;
  known: boolean; why?: string; source?: string; signed_in?: boolean; method?: string | null; expires?: string | null;
  quotas?: Quota[]; server_answers?: boolean; status?: number; ok?: boolean;
  /** The models a model server lists, and whether the account's model is one of them; absent when it lists none. */
  models?: string[]; model_listed?: boolean;
  /** What is the matter with a model server's key: it asks for one and the account has none, it did not take the
   *  account's, or the account says it asks and none is kept that may be given to it. */
  password?: "wanted" | "refused" | "missing";
  /** How many requests a model server answers at once (llama.cpp's slots), and the most tokens one conversation on it may
   *  have (vLLM and SGLang say it too): each only when it says. */
  at_once?: number; room?: number;
};

const tokens = (n: number) => n.toLocaleString("en-US");

/** What a model server said of how many agents it answers at once and how long a conversation it takes, in a person's
 *  words; empty when it said neither. What it says is the most ONE conversation may have, and never that each agent has as
 *  much for itself: llama.cpp's slots draw on one pool when it is not told how many to have, vLLM's requests always do, and neither
 *  says so. `contextTokens` is the account's own number, which its agents keep to: said beside the server's where it is less,
 *  so that two sizes are never left for the person to explain. */
export function servingWords(u: { at_once?: number; room?: number }, contextTokens?: number | null): string {
  const shared = u.at_once === 1 ? "" : "; agents at work together may share that room";
  const own = u.room && contextTokens && contextTokens < u.room ? ` Agents of this account keep to ${tokens(contextTokens)}.` : "";
  const room = u.room ? `The server takes up to ${tokens(u.room)} tokens in one conversation${shared}.${own}` : "";
  if (!u.at_once) return room;
  const many = u.at_once === 1 ? "one agent at a time: other agents and helpers on it wait their turn"
    : `up to ${u.at_once} agents at once; more wait their turn`;
  return `Answers ${many}. ${room}`.trim();
}

/** When the account lets a conversation have more tokens than the server takes: a long one would be refused by the server
 *  instead of shortened first. */
export function roomTooSmall(contextTokens: number | null | undefined, u: { room?: number }): string {
  if (!contextTokens || !u.room || contextTokens <= u.room) return "";
  return `This account lets a conversation have ${tokens(contextTokens)} tokens, but the server takes ${tokens(u.room)} at most: set its context size to ${tokens(u.room)}, or a long conversation may be refused.`;
}

/** The words for a model server that does not list the account’s model. */
export function modelNotListed(model: string | null | undefined, offers: string[] | undefined): string {
  return offers?.length
    ? `The server does not list ${model ?? "its model"}; it offers ${offers.join(", ")}. A task that asks for it may be refused: check the name.`
    : `The server lists no model, so ${model ?? "its model"} may not be one it serves: check the name.`;
}
export type Account = {
  id: string; label: string; kind: string; kind_name: string; default: boolean; program: string | null; found: boolean;
  version: string | null; version_error: string | null; version_output?: string | null; login_dir: string | null; sign_in_file: string | null;
  signed_in: "yes" | "no" | "unknown" | "none"; base_url: string | null; model: string | null; api: string | null; api_name?: string | null;
  key_header: string | null; context_tokens: number | null;
  /** Which computer its own model runs on, as the person calls it; null when they did not say. */
  runs_on?: string | null;
  /** Its own model server asks for a password; `key` then tells of that. */
  wants_password?: boolean;
  /** That key goes to its server with nothing encrypted, on a private network, as the person allowed. */
  key_unencrypted?: boolean;
  /** The organizations whose projects may use it; empty for every one. */
  orgs?: string[];
  /** How many named agents of the other organizations run as it. */
  used_elsewhere?: number;
  /** An open ACP agent's account (a named profile): the words that start its program and its network list. */
  args?: string; egress?: string; key: Key | null; usage: AccountUsage; sign_in_method: string | null;
  expires: string | null; sign_in_unknown_why: string | null; sign_in_command: string | null; offered: boolean;
  always_offered: boolean;
  /** agent.kinds names it: the Offered switch shows and changes this. `offered` is also true where a project's own
   *  agent (its agent.kind) or its own agent.kinds runs it. */
  in_agent_kinds?: boolean;
  /** Whether the Offered switch can change it (no ACP agent's login has one). */
  offer_switch?: boolean;
  /** What new work runs as when nobody chooses (agent.default, else the default login). */
  new_work_default?: boolean;
  /** Agents get no sign-in of it (agent.login_file is none), whatever its program says of this machine. */
  sign_in_hidden?: boolean;
  /** What the page can run for it (POST /api/accounts/ID/run): its program's own sign-in and update, and for a kind's
   *  own login whose program is not on this machine, the maker's one-line installer, or else the maker's page. */
  can_sign_in?: boolean; can_update?: boolean; install_line?: string | null; install_docs?: string | null;
  /** Until when it rests after reaching its usage limit (Unix seconds), and the limit's window; null when it does not. */
  resting_until?: number | null; resting_kind?: string | null;
  /** The last percent of each limit of its plan that the person keeps for themselves (agent.keep_for_me), and whether it
   *  says of any limit how much is used: where it does not, nothing is held back. */
  keep?: { percent: number | null; reports: boolean };
  /** Its program only starts another one, which Workroom would not let connect: which one, and what to change. */
  launcher?: string | null;
};
export type Accounts = { accounts: Account[]; elsewhere?: number; consent_needed: boolean; problem: string | null; kinds: KindFacts[]; apis?: ApiFacts[] };
/** A provider a key account can name (`api`), as GET /api/accounts gives it: the program that speaks its API, and the
 *  page where a person makes a key. */
export type ApiFacts = { word: string; name: string; short: string; host: string; kind: string; keys_page: string };

/** What Workroom knows of an agent program's kind, as GET /api/accounts and GET /api/agent-programs give it: the ways
 *  an account of it reaches its model, whether a second login of it has a folder of its own (with that folder's
 *  variable and usual place), whether it runs only on a model server of the person's own, and its program's usual
 *  name (null for "any ACP agent", whose program must be given). */
export type KindFacts = {
  kind: string; name: string; ways: Way[]; movable_login: boolean; login_dir_variable: string | null; login_dir: string | null;
  needs_model_server: boolean; program: string | null;
};
/** The kinds an account can reach its model by this way, in Workroom's order. */
export const kindsFor = (kinds: KindFacts[], way: Way) => kinds.filter((k) => k.ways.includes(way));

// ------------------------------------------------------------------ how an account stands

/** How an account reaches its model: a sign-in of the person's own, an API key, or a model server. */
/** Whether an organization's agents may run as an account: one that names no organization is for all of them. */
export const usableIn = (a: { orgs?: string[] }, org: string) => !a.orgs?.length || a.orgs.includes(org);

export type Way = "signin" | "key" | "server";
export const wayOf = (a: Pick<Account, "api" | "key_header" | "key" | "base_url" | "wants_password">): Way =>
  a.api || a.key_header || (a.key && !a.wants_password) ? "key" : a.base_url ? "server" : "signin";

/** Signed in, or needs no sign-in: what new work can run as without the person doing more. */
export const signedIn = (a: Pick<Account, "signed_in">) => a.signed_in === "yes" || a.signed_in === "none";

/** The login a new agent runs as until the person picks another, of the logins offered whose program is on this
 *  machine: the one new work runs as when the person named it (agent.default) or it is signed in; else the first
 *  signed-in login; else the one new work runs as. Workroom's own starting kind (Claude Code) is no reason to pick a
 *  login nobody signed in to over one the person uses. */
export function preferredLogin(accounts: Account[]): Account | undefined {
  const ls = accounts.filter((a) => a.offered && a.found);
  const own = ls.find((a) => a.new_work_default);
  return (own && (!own.always_offered || signedIn(own)) ? own : undefined) ?? ls.find(signedIn) ?? own ?? ls[0];
}

export type Readiness = { tone: Tone; icon: ComponentType<{ className?: string }>; words: string; why: string };

/** Whether an account can run a turn now, in the same words wherever it is shown: Accounts' rows, an agent's card and
 *  panel, the choice of what an example's agents run as. */
export function readiness(a: Account): Readiness {
  if (!a.found) return { tone: "muted", icon: CircleDashed, words: "Not installed", why: a.version_error ?? `${a.kind_name} is not installed on this machine.` };
  if (a.resting_until) return { tone: "amber", icon: Hourglass, words: `Resting until ${restEnds(a.resting_until)}`,
    why: `It reached its usage limit${a.resting_kind ? ` (${a.resting_kind})` : ""}. No turn starts on it until then, and a turn the limit cut starts again by itself.` };
  if (a.launcher) return { tone: "amber", icon: CircleAlert, words: "Starts another program", why: `${a.launcher}.` };
  const way = wayOf(a);
  if (way === "signin") {
    if (a.sign_in_hidden) return { tone: "amber", icon: CircleAlert, words: "No sign-in for agents", why: a.sign_in_unknown_why ?? "" };
    if (a.signed_in === "yes") return { tone: "green", icon: CircleCheck, words: "Signed in", why: a.sign_in_method ?? `${a.label} is signed in.` };
    if (a.signed_in === "no") return { tone: "amber", icon: CircleAlert, words: "Not signed in", why: a.sign_in_command ? `Sign it in: ${a.sign_in_command}` : "" };
    return { tone: "muted", icon: CircleHelp, words: "Sign-in not known", why: a.sign_in_unknown_why ?? "The program cannot say; a turn says if its sign-in does not work." };
  }
  if (way === "key") {
    const k = a.key;
    if (k?.usable) return { tone: "green", icon: ShieldCheck, words: `Key set${k.last4 ? ` ··${k.last4}` : ""}`, why: k.set_at ? `Set ${dateTime(k.set_at)}` : "" };
    if (k?.set) return { tone: "red", icon: CircleAlert, words: "Key not usable", why: k.why ?? "" };
    return { tone: "amber", icon: CircleAlert, words: "No key yet", why: "Its account has no API key set yet: set one on Accounts." };
  }
  const u = a.usage;
  if (a.wants_password && a.key?.set && !a.key.usable) return { tone: "red", icon: CircleAlert, words: "Key not usable", why: a.key.why ?? "" };
  if (a.wants_password && !a.key?.set) return { tone: "amber", icon: CircleAlert, words: "No key yet", why: "Its model server asks for an API key and none is kept: set it on Accounts." };
  if (u.password === "refused") return { tone: "red", icon: CircleAlert, words: "Key refused", why: "The model server didn’t accept the key that is kept: replace it on Accounts." };
  if (u.password === "wanted") return { tone: "amber", icon: CircleAlert, words: "Asks for a key", why: "The model server asks for an API key: give the account one with Edit, on Accounts." };
  if (u.server_answers && u.ok && u.model_listed === false) return { tone: "amber", icon: CircleAlert, words: "Model not listed", why: modelNotListed(a.model, u.models) };
  if (u.server_answers) return { tone: u.ok ? "green" : "amber", icon: u.ok ? CircleCheck : CircleAlert, words: u.ok ? "Server answers" : `Server said ${u.status}`, why: u.source ?? "" };
  return { tone: "red", icon: CircleAlert, words: "Not answering", why: u.why ?? "" };
}

/** An agent program as a choice in a picker: its name, and whether this machine has it. */
export function programOption(kind: string, name: string, p: { found: boolean; version: string | null } | undefined): PickOption {
  return { value: kind, label: name, icon: Terminal,
    description: !p ? (kind === "acp" ? "Needs a program named in the settings" : undefined) : p.found ? (p.version ?? "Installed") : "Not installed on this machine" };
}

type Placed = { base_url: string | null; runs_on?: string | null };
/** The address of an account's model server, led by the computer the person says its model runs on: the address may be this
 *  computer's end of a tunnel. */
export const serverAddress = (a: Placed) => (a.runs_on && a.base_url ? `On ${a.runs_on}, through ${a.base_url}` : a.base_url ?? "");

/** How long a conversation of the account's agents may get, beside its server and model. */
export const contextWords = (n: number) => `up to ${tokens(n)} tokens`;

/** Where a model server of the person's own is, in words: whoever picks what an agent runs as is told which choice is the
 *  model on this computer, and that its work counts against no plan. Short: a narrow menu cuts it. */
export function serverPlace({ base_url, runs_on }: Placed): string {
  if (runs_on) return `On ${runs_on}, uses no plan`;
  let host = "";
  try { host = new URL(base_url ?? "").hostname.replace(/^\[|\]$/g, ""); } catch { /* said as it is written */ }
  return /^(localhost|127(\.\d+){3}|::1)$/.test(host) ? "On this computer, uses no plan"
    : `At ${host || base_url}, uses no plan`;
}

/** One menu of what an agent runs as: every login Accounts lists (each program's own sign-in, and every account of the
 *  settings file: a second login, an API key, a model server), under its program's name, with how it stands; the model
 *  servers of the person's own are together under a heading that says so. A program
 *  is never chosen apart from a login, so an account is found by the name the person gave it, whatever program it is
 *  of, and a program that runs only on a model server of the person's own is never chosen with no server. The value is
 *  the login's id: a program's own login has the program's word, an account its own id ([`loginOf`]). */
export function loginOptions(accounts: Account[]): PickOption[] {
  return accounts.map((a) => ({
    value: a.id, label: a.label, group: wayOf(a) === "server" ? "Your own models" : a.kind_name, icon: a.default ? Terminal : KeyRound, keywords: [a.kind, a.kind_name],
    // How it stands first, where a narrow menu still shows it; for a model server, where it is.
    description: [
      wayOf(a) === "server" && a.base_url ? serverPlace(a) : null,
      readiness(a).words, a.offered || a.always_offered ? null : "not offered for tasks yet",
      a.default ? "your own sign-in" : wayOf(a) === "server" ? `run by ${a.kind_name}` : a.api ? `API key (${a.api})` : a.login_dir,
    ].filter(Boolean).join(" · "),
  }));
}

/** What an agent's file names for the login `id` ([`loginOptions`]): its program, and its account, which is empty for
 *  a program's own login. Undefined for an id Accounts does not list. */
export function loginOf(id: string, accounts: Account[]): { kind: string; account: string } | undefined {
  const a = accounts.find((x) => x.id === id);
  return a && { kind: a.kind, account: a.default ? "" : a.id };
}

// ------------------------------------------------------------------ what new work runs as

/** Makes new work run as it when nobody chooses (agent.default), from Accounts' "Use for new work" and setup's account
 *  step alike. Only an offered account can be the default, so one that is not is offered first. The default login (of
 *  the default login's program, agent.kind) is the default with nothing set: the setting is taken out rather than
 *  naming it. */
export async function runNewWorkAs(a: Pick<Account, "id" | "offered" | "always_offered">): Promise<boolean> {
  const keys = [["accounts"], ["agent-programs"], ["settings"]];
  if (!a.offered && !a.always_offered) {
    const o = await send(`/api/accounts/${encodeURIComponent(a.id)}/offer`, { offer: true }, keys, null);
    if (!o.r) return false;
  }
  const { r } = await send("/api/settings", a.always_offered ? { key: "agent.default", unset: true } : { key: "agent.default", value: a.id }, keys);
  return !!r;
}
