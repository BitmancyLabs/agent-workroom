// The rules of an account's form: what the form holds and what it says of itself — what a save sends, what is missing
// before the server is asked, and what a pick of a model server, "Try it" and a kept key put in it. It keeps no state
// and draws nothing (the dialog, pages/account-dialog.tsx, draws the form and shows what these say); the one thing it
// takes from a component file is the sentence `NAME_FIRST`.
import { NAME_FIRST } from "@/components/app/form";
import { kindsFor, wayOf, type Account, type ApiFacts, type KindFacts, type Way } from "./accounts";
import { sameServer, suggestedName } from "./modelServer";

export type Form = {
  way: Way; id: string; label: string; kind: string; login_dir: string; program: string;
  keyMode: "provider" | "gateway"; api: string; base_url: string; key_header: string; model: string; runs_on: string; context_tokens: string; key: string;
  /** The key a model server asks for, as typed, and whether one that is kept stays; `unencrypted`: the person lets it go to
   *  the server of this address with nothing encrypted. */
  password: string; keepPassword: boolean; unencrypted: boolean;
  /** An open ACP agent's own: the words after its program, its network list and its sign-in file. */
  args: string; egress: string; login_file: string;
  /** The organizations whose projects may use it, split at commas; empty for every one. */
  orgs: string;
};
const blank: Form = { way: "signin", id: "", label: "", kind: "claude", login_dir: "", program: "", keyMode: "provider", api: "anthropic", base_url: "", key_header: "", model: "", runs_on: "", context_tokens: "", key: "", password: "", keepPassword: false, unencrypted: false, args: "", egress: "", login_file: "", orgs: "" };

export function formOf(a: Account): Form {
  const way = wayOf(a);
  return {
    ...blank, way, id: a.id, label: a.label, kind: a.kind, login_dir: a.login_dir ?? "",
    keyMode: a.api ? "provider" : "gateway", api: a.api ?? "anthropic",
    base_url: a.api ? "" : (a.base_url ?? ""), key_header: a.api ? "" : (a.key_header ?? ""),
    keepPassword: way === "server" && !!a.wants_password, unencrypted: !!a.key_unencrypted,
    model: a.model ?? "", runs_on: a.runs_on ?? "", context_tokens: a.context_tokens ? String(a.context_tokens) : "",
    // An ACP agent of a program Workroom does not know has its program written: the form starts with it, so an edit
    // of its other values is not refused for a program left out.
    program: a.kind === "acp" ? a.program ?? "" : "",
    args: a.args ?? "", egress: a.egress ?? "", login_file: a.kind === "acp" ? a.sign_in_file ?? "" : "",
    orgs: (a.orgs ?? []).join(","),
  };
}

/** The settings an account's form says, every key named (empty when it does not apply), as POST /api/accounts takes them. */
export function bodyOf(f: Form, kinds: KindFacts[], apis: ApiFacts[]): Record<string, string | number> {
  const kind = f.way === "key" ? keyKind(f, kinds, apis) : f.kind;
  const folder = f.way === "signin" && !!kinds.find((k) => k.kind === kind)?.movable_login;
  // A program Workroom does not know (any ACP agent) is started with the words, network and sign-in its account names.
  const open = f.way === "signin" && !kinds.find((k) => k.kind === kind)?.program;
  return {
    kind, label: f.label.trim(),
    login_dir: folder ? f.login_dir.trim() : "",
    program: f.way === "signin" ? f.program.trim() : "",
    api: f.way === "key" && f.keyMode === "provider" ? f.api : "",
    base_url: f.way === "server" || (f.way === "key" && f.keyMode === "gateway") ? f.base_url.trim() : "",
    key_header: f.way === "key" && f.keyMode === "gateway" ? f.key_header.trim() : "",
    model: f.way === "signin" ? "" : f.model.trim(),
    runs_on: f.way === "server" ? f.runs_on.trim() : "",
    context_tokens: f.way === "server" && f.context_tokens.trim() ? Number(f.context_tokens.trim()) : "",
    wants_password: f.way === "server" && (f.keepPassword || f.password.trim()) ? (f.unencrypted && !/^https:/i.test(f.base_url.trim()) ? "unencrypted" : "true") : "",
    args: open ? f.args.trim() : "",
    egress: open ? f.egress.trim() : "",
    login_file: open ? f.login_file.trim() : "",
    orgs: f.orgs,
  };
}

/** What a form changes of an account. Another address always says how its key goes there: a yes to send it unencrypted is
 *  for one server, and is said again for the next. */
export function changedOf(now: Record<string, string | number>, before: Record<string, string | number>): Record<string, string | number> {
  return Object.fromEntries(Object.entries(now).filter(([k, v]) => v !== before[k] || (k === "wants_password" && v !== "" && now.base_url !== before.base_url)));
}

/** The program a key account runs: the one that speaks its provider's API, and for a gateway the one the form names
 *  (Claude Code for Anthropic's Messages API, Model only for the OpenAI chat API). */
export function keyKind(f: Form, kinds: KindFacts[], apis: ApiFacts[]): string {
  if (f.keyMode === "provider") return apis.find((a) => a.word === f.api)?.kind ?? kindsFor(kinds, "key")[0]?.kind ?? f.kind;
  return kindsFor(kinds, "key").some((k) => k.kind === f.kind) ? f.kind : kindsFor(kinds, "key")[0]?.kind ?? f.kind;
}

/** What is missing before the server is asked, in words; the server still checks the rest and says what it refuses.
 *  `start` is the form as it opened. */
export function missingIn(f: Form, kinds: KindFacts[], apis: ApiFacts[], start: Form): Partial<Record<keyof Form, string>> {
  const out: Partial<Record<keyof Form, string>> = {};
  if (!f.label.trim() && !f.id.trim()) out.label = NAME_FIRST;
  const k = kinds.find((x) => x.kind === f.kind);
  if (f.way === "signin" && k && !k.program && !f.program.trim()) out.program = `Say which program: ${k.name} has no usual name.`;
  if (f.way === "server" || (f.way === "key" && f.keyMode === "gateway")) {
    if (!f.base_url.trim()) out.base_url = "Give the server’s address, such as 192.0.2.50:8000.";
  }
  if (f.way === "server" && !f.model.trim()) out.model = "Press “Find its models” above, or type the model’s name as the server knows it.";
  if (f.way === "key" && keyKind(f, kinds, apis) === "model" && !f.model.trim()) out.model = "Give the model’s name, as the provider lists it.";
  if (f.way === "key" && f.keyMode === "gateway" && !f.key_header.trim()) out.key_header = "Say which header takes the key, such as authorization.";
  if (f.way === "server" && f.context_tokens.trim() && !/^\d+$/.test(f.context_tokens.trim())) out.context_tokens = "A whole number, such as 131072.";
  if (f.way === "server" && /\s/.test(f.password.trim())) out.password = "A key is one word, with no space in it.";
  else if (f.way === "server" && f.keepPassword && !f.password.trim() && !sameServer(f.base_url, start.base_url)) out.password = "The kept one is for the old address alone: give it again for this one.";
  return out;
}

// What the page knows of an agent program on this machine, for the rules that ask whether one is here.
export type Machine = { kind: string; found?: boolean };
// Is a kind's program on this machine? One with no program of its own (Model only) always is; one the page has not
// heard of yet is taken to be, so nothing is hidden while the programs are still being asked.
export const isHere = (k: KindFacts, programs: Machine[]) => !k.program || (programs.find((p) => p.kind === k.kind)?.found ?? true);
// The kinds a way offers, those on this machine first: a person with no Claude Code is not handed it first.
export const kindsHere = (kinds: KindFacts[], way: Way, programs: Machine[]) => {
  const all = kindsFor(kinds, way);
  return [...all.filter((k) => isHere(k, programs)), ...all.filter((k) => !isHere(k, programs))];
};

/** What an account's form starts as: an account as it is, and a new one as a login of a program that is on this
 *  machine; with none here, as a model server. */
export function startOf(account: Account | null, kinds: KindFacts[], programs: Machine[]): Form {
  if (account) return formOf(account);
  const login = kindsHere(kinds, "signin", programs).find((k) => k.program && isHere(k, programs));
  if (login || !programs.length) return { ...blank, kind: login?.kind ?? blank.kind };
  return { ...blank, way: "server", kind: kindsHere(kinds, "server", programs)[0]?.kind ?? "model" };
}

/** What a pick of a model server puts in the form. A size the server does not say is left empty, never the last
 *  pick's. A name the person typed is kept; the one the last pick suggested is not theirs. */
export function pickedInto(f: Form, p: { base_url: string; model: string; context: number | null; program: string | null; password: string | null }, lastNamed: string, taken: string[]): Form {
  const named = suggestedName(p, taken);
  return { ...f, base_url: p.base_url, model: p.model, context_tokens: p.context ? String(p.context) : "",
    password: p.password ?? f.password, unencrypted: f.unencrypted && sameServer(f.base_url, p.base_url, "port left out"),
    runs_on: sameServer(f.base_url, p.base_url, "any port") ? f.runs_on : "",
    label: !f.label.trim() || f.label === lastNamed ? named : f.label };
}

/** "Try it" makes a server load the model, and some say its size only then. It fills an empty field of a new account;
 *  an account that is there keeps what it says, with the server's word beside it. */
export function triedInto(f: Form, asked: { base_url: string; model: string }, context: number, editing: boolean): Form {
  return !editing && f.base_url.trim() === asked.base_url && f.model.trim() === asked.model && !f.context_tokens.trim() ? { ...f, context_tokens: String(context) } : f;
}

/** The account whose kept key its server is asked with, while no other is typed and the address is still that server's. */
export function keptKeyOf(f: Form, start: Form, id: string | null): string {
  return f.keepPassword && !f.password.trim() && sameServer(f.base_url, start.base_url) ? id ?? "" : "";
}

