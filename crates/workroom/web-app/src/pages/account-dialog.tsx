// The form that adds or changes an account, and the one that sets its key: Accounts uses both, and setup's account
// step uses the first. A sign-in is the person's own, in their own terminal: the form shows the command and never asks
// for one. A provider's key, and the one that a model server of the person's own asks for, go to /key and are never shown
// back.
import { useEffect, useMemo, useRef, useState } from "react";
import { CircleAlert, KeyRound, LogIn, Server } from "lucide-react";
import { Switch } from "@/components/ui/switch";
import { Picker, type PickOption } from "@/components/workbench";
import { choiceLabel, settingWords, useSettingWords } from "@/lib/settingWords";
import { useAccounts, type Program } from "@/lib/queries";
import { kindsFor, loginOptions, modelNotListed, preferredLogin, programOption, readiness, wayOf, type Account, type ApiFacts, type KindFacts, type Way } from "@/lib/accounts";
import { cn } from "@/lib/utils";
import { dateTime } from "@/lib/time";
import { CopyText } from "@/components/app/copy";
import { Field, FormDialog, NAME_FIRST, Refusal, Segmented, TextInput } from "@/components/app/form";
import { api, ApiError, send } from "@/lib/api";
import { queryClient } from "@/lib/query";
import { Button } from "@/components/ui/button";
import { useHere, type Here } from "@/lib/here";
import { useOrgs } from "@/lib/org";
import { useQuery } from "@tanstack/react-query";
import { KeptPassword } from "./server-password";
import { ContextWords, FindServers, sameServer, suggestedName, TryIt, type ContextSaid, type Picked } from "./model-servers";

// Who uses an account, as the page says it: those of the open organization by name, and of the others only how many.
function usersSaid(users: AccountUser[], here: Here | null) {
  const named = users.filter((u) => !u.elsewhere && (!here || (u.agent ? here.holdsOrg(u.agent.org) : u.item === null || here.holdsTask(u.item))));
  const more = users.length - named.length;
  return { named, more, elsewhere: more ? `${more} ${more === 1 ? "agent or task" : "agents and tasks"} in other organizations` : "" };
}

// Which organizations' projects may run as the account: none chosen is every one. Shown once there is more than the
// built-in organization; a login is a shared resource, as a credential "can use" share is elsewhere.
function OrgsField({ value, onChange, id }: { value: string; onChange: (v: string) => void; id?: string }) {
  const orgsQuery = useOrgs();
  const orgs = orgsQuery.data?.orgs ?? [];
  // Asked anew each time the form opens: an organization made a moment ago is offered too.
  const { refetch } = orgsQuery;
  useEffect(() => { void refetch(); }, [refetch]);
  // Who uses it now, for an account that is there: its named agents and the open items that run as it.
  const users = useQuery({ queryKey: ["account-users", id], enabled: !!id,
    queryFn: () => api<{ users: AccountUser[] }>("GET", `/api/accounts/${encodeURIComponent(id ?? "")}/users`) }).data?.users;
  const here = useHere();
  const said = users && usersSaid(users, here);
  const usedBy = said ? <span id="account-used-by" className="text-xs text-muted-foreground">{said.named.length || said.more
    ? `Used now by ${[...said.named.slice(0, 4).map((u) => u.words), ...(said.named.length > 4 ? [`${said.named.length - 4} more`] : []), ...(said.elsewhere ? [said.elsewhere] : [])].join(", ")}.`
    : "Nothing uses it now."}</span> : null;
  const chosen = value.split(",").map((x) => x.trim()).filter(Boolean);
  if (orgs.length < 2 && !chosen.length) return usedBy;
  const flip = (id: string) => onChange((chosen.includes(id) ? chosen.filter((x) => x !== id) : [...chosen, id]).join(","));
  return (
    <div id="account-orgs" role="group" aria-label="Which organizations may use it" className="grid gap-1.5">
      <span className="text-sm font-medium">Which organizations may use it</span>
      <div className="flex flex-wrap gap-1.5">
        <Button type="button" size="sm" variant={chosen.length ? "outline" : "default"} data-org="" aria-pressed={!chosen.length} onClick={() => onChange("")}>Every organization</Button>
        {orgs.map((o) => <Button key={o.id} type="button" size="sm" variant={chosen.includes(o.id) ? "default" : "outline"} data-org={o.id} aria-pressed={chosen.includes(o.id)} onClick={() => flip(o.id)}>{o.name || o.id}</Button>)}
      </div>
      <span className="text-xs text-muted-foreground">{chosen.length ? "Only these organizations' projects offer it and run as it. Others keep their tasks of it, which then wait for another login." : "Every project may offer it and run as it."}</span>
      {usedBy}
    </div>
  );
}

export const WAY: Record<Way, { words: string; icon: typeof LogIn; about: string }> = {
  signin: { words: "Sign-in", icon: LogIn, about: "A program you sign in to with your own plan, in your own terminal." },
  key: { words: "API key", icon: KeyRound, about: "A provider’s key, or a gateway of your own. The key is kept outside every sandbox." },
  server: { words: "Your own model server", icon: Server, about: "On this computer or another: vLLM, llama.cpp, Ollama, LM Studio and the like." },
};
/** What a change to an account makes the page ask again. */
export const KEYS = [["accounts"], ["agent-programs"]];

// ------------------------------------------------------------------------------------------------- the form

type Form = {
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

function formOf(a: Account): Form {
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
function bodyOf(f: Form, kinds: KindFacts[], apis: ApiFacts[]): Record<string, string | number> {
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
function changedOf(now: Record<string, string | number>, before: Record<string, string | number>): Record<string, string | number> {
  return Object.fromEntries(Object.entries(now).filter(([k, v]) => v !== before[k] || (k === "wants_password" && v !== "" && now.base_url !== before.base_url)));
}

/** The program a key account runs: the one that speaks its provider's API, and for a gateway the one the form names
 *  (Claude Code for Anthropic's Messages API, Model only for the OpenAI chat API). */
function keyKind(f: Form, kinds: KindFacts[], apis: ApiFacts[]): string {
  if (f.keyMode === "provider") return apis.find((a) => a.word === f.api)?.kind ?? kindsFor(kinds, "key")[0]?.kind ?? f.kind;
  return kindsFor(kinds, "key").some((k) => k.kind === f.kind) ? f.kind : kindsFor(kinds, "key")[0]?.kind ?? f.kind;
}

/** What is missing before the server is asked, in words; the server still checks the rest and says what it refuses.
 *  `start` is the form as it opened. */
function missingIn(f: Form, kinds: KindFacts[], apis: ApiFacts[], start: Form): Partial<Record<keyof Form, string>> {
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

/** What a saved account's answer says. */
type Saved = { said?: string; account?: { id: string; sign_in_command: string | null }; model_check?: ModelCheck | null };
/** `password`: the server asks for one, and says nothing of its models without it. */
type ModelCheck = { model: string; listed?: boolean; offers?: string[]; password?: "wanted" };
type PasswordKept = { said?: string; usage?: Account["usage"] };
/** A key that the server refused is said in the form, where it is typed again, and not as something done. */
const unlessRefused = (r: PasswordKept) => (r.usage?.password === "refused" ? null : r.said || "Saved.");
const checkWords = (c: ModelCheck) => (c.password === "wanted" ? "The server asks for an API key, and none was given." : !c.listed ? modelNotListed(c.model, c.offers) : null);

// An ACP agent of any other program, in the server's words for it, as Settings offers it.
const acpKind = (): PickOption => {
  const [label, help] = choiceLabel(settingWords("agent.kind"), "acp");
  return { value: "acp", label, description: help || undefined };
};
// The programs an account with a sign-in can be of; one with no usual program (any ACP agent) is named as Settings names it.
const signinKinds = (kinds: KindFacts[], programs: Program[]): PickOption[] => kindsFor(kinds, "signin").map((k) => {
  if (!k.program) return acpKind();
  const p = programs.find((x) => x.kind === k.kind);
  return programOption(k.kind, p?.name ?? k.name, p);
});

// Is a kind's program on this machine? One with no program of its own (Model only) always is; one the page has not
// heard of yet is taken to be, so nothing is hidden while the programs are still being asked.
const isHere = (k: KindFacts, programs: Program[]) => !k.program || (programs.find((p) => p.kind === k.kind)?.found ?? true);
// The kinds a way offers, those on this machine first: a person with no Claude Code is not handed it first.
const kindsHere = (kinds: KindFacts[], way: Way, programs: Program[]) => {
  const all = kindsFor(kinds, way);
  return [...all.filter((k) => isHere(k, programs)), ...all.filter((k) => !isHere(k, programs))];
};

export function AccountDialog({ account, programs, current, onClose }: { account: Account | null; programs: Program[]; current?: Account; onClose: () => void }) {
  useSettingWords();
  // What Workroom knows of each kind: which take a sign-in, a login folder of their own, a key or a model server.
  const facts = useAccounts({ staleTime: 10_000 }).data;
  const kinds: KindFacts[] = facts?.kinds ?? [];
  // The providers a key can be for, each with the program that speaks its API.
  const apis: ApiFacts[] = facts?.apis ?? [];
  const editing = account !== null;
  // A new account starts as a login of a program that is on this machine; with none here, as a model server.
  const start = useMemo(() => {
    if (account) return formOf(account);
    const login = kindsHere(kinds, "signin", programs).find((k) => k.program && isHere(k, programs));
    if (login || !programs.length) return { ...blank, kind: login?.kind ?? blank.kind };
    return { ...blank, way: "server" as Way, kind: kindsHere(kinds, "server", programs)[0]?.kind ?? "model" };
  }, [account]); // eslint-disable-line react-hooks/exhaustive-deps
  const [f, setF] = useState<Form>(start);
  const [tried, setTried] = useState(false);
  const [busy, setBusy] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);
  // The account is in use and would become another program: what uses it, and the program it would become, until the
  // person switches anyway or adds a new account in its place.
  const [inUse, setInUse] = useState<{ words: string; to: string } | null>(null);
  const [done, setDone] = useState<{ id: string; command: string | null; said: string; keyNote: string | null; offered: boolean; modelNote: string | null; added?: boolean } | null>(null);
  // A new account is offered for new tasks unless the person says not: what most tools do once a login is added.
  const [offer, setOffer] = useState(true);
  // New work runs as it when what it runs as now cannot run a turn: no account yet, or one that is not ready, as setup
  // and the account's row say it (not signed in, no sign-in for agents, no key, a server that does not answer). A person
  // whose account is ready keeps it unless they say otherwise.
  const currentReadiness = current ? readiness(current) : null;
  const currentReady = currentReadiness?.tone === "green";
  const [useIt, setUseIt] = useState(!currentReady);
  const set = <K extends keyof Form>(k: K, v: Form[K]) => setF((s) => ({ ...s, [k]: v }));
  const missing = tried ? missingIn(f, kinds, apis, start) : {};
  // What the servers said of their context sizes, each kept for the address and model it was said of: an answer of "Try
  // it" about one model that comes after another was picked leaves the other's alone.
  const [ctxSaid, setCtxSaid] = useState<Record<string, ContextSaid>>({});
  const ofModel = (base_url: string, model: string) => `${base_url} ${model}`;
  const keepSaid = (said: ContextSaid) => setCtxSaid((all) => ({ ...all, [ofModel(said.base_url, said.model)]: said }));
  const saidNow = ctxSaid[ofModel(f.base_url.trim(), f.model.trim())];
  // A model of a server found on this machine: its values go in the form, where the person can still change each. A
  // size the server does not say is left empty, never the last pick's. A name the person typed is kept.
  const lastName = useRef("");
  const pick = (p: Picked) => {
    const named = lastName.current;
    const name = suggestedName(p, (facts?.accounts ?? []).map((a) => a.label));
    lastName.current = name;
    setF((s) => ({ ...s, base_url: p.base_url, model: p.model, context_tokens: p.context ? String(p.context) : "", password: p.password ?? s.password, unencrypted: s.unencrypted && sameServer(s.base_url, p.base_url, "port left out"), runs_on: sameServer(s.base_url, p.base_url, "any port") ? s.runs_on : "", label: !s.label.trim() || s.label === named ? name : s.label }));
    keepSaid(p);
  };
  // "Try it" makes a server load the model, and some say its size only then. It fills an empty field of a new account;
  // an account that is there keeps what it says, with the server's word beside it.
  const triedContext = (asked: { base_url: string; model: string }, context: number) => {
    keepSaid({ base_url: asked.base_url, model: asked.model, context, said_once_loaded: false });
    if (!editing) setF((s) => s.base_url.trim() === asked.base_url && s.model.trim() === asked.model && !s.context_tokens.trim() ? { ...s, context_tokens: String(context) } : s);
  };
  // The account whose kept key its server is asked with, while no other is typed and the address is still that server's.
  const elsewhere = !sameServer(f.base_url, start.base_url);
  const keptOf = f.keepPassword && !f.password.trim() && !elsewhere ? account?.id ?? "" : "";
  // What Workroom knows of the program the form names now.
  const kind = kinds.find((k) => k.kind === f.kind);

  // An account changed in place. A change to another program while items or named agents use it is asked about in
  // the dialog (switch anyway, or add a new account), not refused with a note.
  const inUseNow = useRef(false);
  const change = async (changed: Record<string, unknown>): Promise<{ r: Saved | null; error: string | null }> => {
    inUseNow.current = false;
    try {
      const r = await api<Saved>("POST", `/api/accounts/${encodeURIComponent(account!.id)}`, changed);
      for (const k of KEYS) void queryClient.invalidateQueries({ queryKey: k });
      return { r, error: null };
    } catch (e) {
      const err = e as ApiError;
      const sw = err.api?.switch as { to?: string } | undefined;
      if (err.status === 409 && sw) { inUseNow.current = true; setInUse({ words: err.message, to: sw.to ?? "the new program" }); }
      return { r: null, error: err.message };
    }
  };
  const switchAnyway = async () => {
    if (!account) return;
    setBusy(true); setRefused(null);
    const before = bodyOf(start, kinds, apis);
    const changed = changedOf(bodyOf(f, kinds, apis), before);
    const { r, error } = await change({ ...changed, fresh: true });
    setBusy(false);
    if (!r) { setInUse(null); setRefused(error); return; }
    setInUse(null);
    setDone({ id: account.id, command: r.account?.sign_in_command ?? null, said: r.said ?? "", keyNote: null, offered: true, modelNote: null });
  };
  // The new program as an account of its own beside this one, which stays as it is: the same values, a name that says
  // which program, offered for new tasks.
  const addInstead = async () => {
    if (!account) return;
    setBusy(true); setRefused(null);
    const program = kinds.find((k) => k.kind === f.kind)?.name ?? f.kind;
    const fresh = Object.fromEntries(Object.entries(bodyOf(f, kinds, apis)).filter(([, v]) => v !== ""));
    const { r, error } = await send<Saved>("/api/accounts", { ...fresh, label: `${f.label.trim() || account.label} (${program})`, offer: true }, KEYS, null);
    setBusy(false);
    if (!r) { setRefused(error); return; }
    setInUse(null);
    setDone({ id: r.account?.id ?? "", command: r.account?.sign_in_command ?? null, said: r.said ?? "", keyNote: null, offered: true, modelNote: null, added: true });
  };

  const save = async () => {
    setTried(true); setRefused(null); setInUse(null);
    if (Object.keys(missingIn(f, kinds, apis, start)).length) return;
    const password = f.way === "server" ? f.password.trim() : "";
    setBusy(true);
    const body = bodyOf(f, kinds, apis);
    let r: Saved | null, error: string | null;
    if (editing) {
      const before = bodyOf(start, kinds, apis);
      const changed = changedOf(body, before);
      if (!Object.keys(changed).length && !password) { setBusy(false); onClose(); return; }
      ({ r, error } = Object.keys(changed).length ? await change(changed) : { r: {}, error: null });
      if (!r && inUseNow.current) { setBusy(false); return; }
    } else {
      const fresh = Object.fromEntries(Object.entries(body).filter(([, v]) => v !== ""));
      if (f.id.trim()) fresh.id = f.id.trim();
      ({ r, error } = await send("/api/accounts", { ...fresh, offer, default: offer && useIt }, KEYS, null));
    }
    if (!r) { setBusy(false); setRefused(error); return; }
    let keyNote: string | null = null;
    const id = r.account?.id ?? account?.id ?? "";
    if (!editing && f.way === "key" && f.key.trim()) {
      const k = await send<{ said?: string }>(`/api/accounts/${encodeURIComponent(id)}/key`, { key: f.key.trim() }, KEYS, null);
      keyNote = k.r ? "Its key is kept outside every sandbox." : `The account is saved, but its key was not kept: ${k.error}`;
    }
    // The server was asked for its models: a model it does not list is said, and the account is kept as typed.
    let modelNote = r.model_check && !password ? checkWords(r.model_check) : null;
    if (password) {
      const k = await send<PasswordKept>(`/api/accounts/${encodeURIComponent(id)}/key`, { key: password }, KEYS, unlessRefused);
      keyNote = k.r ? k.r.said ?? null : null;
      // The server was asked again with it: what it says now is what counts.
      if (!k.r) modelNote = `The account is saved, but its key was not kept: ${k.error}`;
      else if (k.r.usage?.password === "refused") { modelNote = k.r.said ?? "The server didn’t accept the key."; keyNote = null; }
      else if (k.r.usage?.ok && k.r.usage.model_listed === false) modelNote = modelNotListed(f.model.trim(), k.r.usage.models);
    }
    setBusy(false);
    if (editing && !modelNote) { onClose(); return; }
    setDone({ id, command: r.account?.sign_in_command ?? null, said: r.said ?? "", keyNote, offered: offer, modelNote });
  };

  if (done) {
    const saved = editing && !done.added;
    return (
      <FormDialog id="account-form" open onOpenChange={(o) => !o && onClose()} title={saved ? "Account saved" : "Account added"} submit="Done" cancel={null} onSubmit={onClose}
        description={saved ? <>Saved. Its tasks ask for the model it names from their next turn.</> : <>Saved as <span className="font-mono">{done.id}</span>. {done.offered
          ? <>New task offers it now; “Before you start” asks you again before an agent starts.</>
          : <>New task does not offer it until you switch on “Offered for new tasks” in its row.</>}</>}>
        {done.modelNote && (
          <p id="account-model-note" role="alert" className="flex gap-2 rounded-lg bg-wb-s-amber/10 px-3 py-2 text-sm text-foreground">
            <CircleAlert className="mt-0.5 size-4 shrink-0 text-wb-s-amber" aria-hidden />{done.modelNote} Edit the account to change it.
          </p>
        )}
        {done.command && (
          <div className="grid gap-2">
            <p className="text-sm font-semibold">Now sign it in</p>
            <p className="text-sm text-muted-foreground">Run this in a terminal on the machine Workroom runs on. The program asks for your sign-in itself; Workroom never sees it.</p>
            <CopyText text={done.command} />
          </div>
        )}
        {done.keyNote && <p className="text-sm text-muted-foreground">{done.keyNote}</p>}
        {!done.command && f.way === "key" && !f.key.trim() && <p className="text-sm text-muted-foreground">It has no key yet: choose Set key in its row’s menu.</p>}
      </FormDialog>
    );
  }

  // An empty field's `example` says that it is one, so nobody takes it for a value that is filled in.
  const field = (k: keyof Form, props: { label: string; hint?: React.ReactNode; optional?: boolean; example?: string; placeholder?: string; mono?: boolean; type?: string; inputMode?: "numeric"; autoComplete?: string }) => (
    <Field label={props.label} hint={props.hint} optional={props.optional} error={missing[k]}>
      {(p) => <TextInput {...p} name={k} type={props.type ?? "text"} inputMode={props.inputMode} mono={props.mono} className="placeholder:font-sans"
        placeholder={props.example ? `for example ${props.example}` : props.placeholder}
        autoComplete={props.autoComplete ?? "off"} spellCheck={false} value={String(f[k])} onChange={(e) => set(k, e.target.value as never)} />}
    </Field>
  );

  return (
    <FormDialog id="account-form" open onOpenChange={(o) => !o && onClose()} busy={busy} onSubmit={() => void save()} wide
      title={editing ? `Edit ${account.label}` : "Add account"} submit={editing ? "Save" : "Add account"}
      description={editing ? "A value you leave as it is stays as it is." : "An account is a login you already have, a key, or a server of your own. Choose what it is first."}>
      {!editing ? (
        <div role="radiogroup" aria-label="What it is" className="grid gap-2 sm:grid-cols-3">
          {(Object.keys(WAY) as Way[]).map((w) => {
            const I = WAY[w].icon;
            return (
              <button key={w} type="button" role="radio" aria-checked={f.way === w} data-slot="choice" data-way={w}
                onClick={() => setF((s) => ({ ...s, way: w, kind: kindsHere(kinds, w, programs).some((k) => k.kind === s.kind && isHere(k, programs)) ? s.kind : kindsHere(kinds, w, programs)[0]?.kind ?? s.kind }))}
                className={cn("wb-press flex items-start gap-3 rounded-xl border p-3 text-left transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring sm:flex-col sm:gap-1.5",
                  f.way === w ? "border-primary bg-primary/5" : "bg-transparent hover:bg-muted")}>
                <I className={cn("mt-0.5 size-4 shrink-0 sm:mt-0", f.way === w ? "text-primary" : "text-muted-foreground")} />
                <span className="grid gap-1">
                  <span className="text-sm font-semibold">{WAY[w].words}</span>
                  <span className="text-xs text-muted-foreground">{WAY[w].about}</span>
                </span>
              </button>
            );
          })}
        </div>
      ) : (
        <p className="flex items-center gap-2 text-sm text-muted-foreground">{(() => { const I = WAY[f.way].icon; return <I className="size-4" />; })()}{WAY[f.way].words} · <span className="font-mono">{account.id}</span></p>
      )}

      {/* Before the other fields: a pick fills in most of them, the name too. */}
      {f.way === "server" && (
        <FindServers picked={{ base_url: f.base_url, model: f.model.trim(), context: f.context_tokens }} said={saidNow} adding={!editing} onPick={pick} errors={{ base_url: missing.base_url, password: missing.password }}
          onAddress={(v) => setF((s) => ({ ...s, base_url: v, unencrypted: s.unencrypted && sameServer(s.base_url, v) }))} unencrypted={f.unencrypted} onUnencrypted={(v) => set("unencrypted", v)} password={f.password} onPassword={(v) => set("password", v)} account={keptOf}
          more={start.keepPassword && !f.password.trim() && <KeptPassword kept={f.keepPassword} elsewhere={elsewhere} onKeep={(v) => set("keepPassword", v)} />} />
      )}

      <div className="grid gap-4 sm:grid-cols-2">
        {field("label", { label: "Name", hint: "What you call it, shown where a task chooses its agent.", example: f.way === "server" ? "Local Qwen" : f.way === "key" ? (apis.find((a) => a.word === f.api)?.short ?? "My key") : "Work plan" })}
        {!editing && field("id", { label: "Id", optional: true, mono: true, hint: "Lower-case letters, digits and dashes. Left empty, it is made from the name.", example: "work" })}
      </div>

      {f.way === "signin" && (
        <>
          <div className="grid gap-1.5">
            <span className="text-sm font-semibold">Program</span>
            <Picker name="account-kind" label="Program" options={signinKinds(kinds, programs)} value={f.kind} onChange={(v) => set("kind", v)} className="h-10 max-w-none" />
          </div>
          {kind?.movable_login && field("login_dir", {
            label: "Login folder", optional: true, mono: true, example: kind.login_dir ? `${kind.login_dir}-work` : "",
            hint: "A folder of its own for this login, in your home folder. Left empty, it is the program’s usual login.",
          })}
          {kind && kind.program && !kind.movable_login && <p className="text-xs text-muted-foreground">{kind.name} keeps one login on this machine, so it has no login folder.</p>}
          {field("program", { label: "Program path", optional: !!kind?.program, mono: true, example: kind && !kind.program ? "/usr/local/bin/my-agent" : "", hint: "Only when it is not the program’s usual one on PATH." })}
          {kind && !kind.program && (
            <>
              {field("args", { label: "Start words", optional: true, mono: true, example: "acp --model fast", hint: "The words after the program that start it speaking ACP. Left empty, none." })}
              <div className="grid gap-4 sm:grid-cols-2">
                {field("egress", { label: "Network", optional: true, mono: true, example: "api.example.com:443", hint: "The places it may reach, as host:port, with commas between. Left empty, it has no network." })}
                {field("login_file", { label: "Sign-in file", optional: true, mono: true, example: "~/.my-agent/token.json", hint: "The one file it keeps its sign-in in, shown to it read-only. Left empty, none." })}
              </div>
            </>
          )}
          <p className="rounded-lg bg-muted px-3 py-2 text-xs text-muted-foreground">You sign it in yourself, in a terminal: once it is added, the page shows the command. No password is asked for here or kept.</p>
        </>
      )}

      {f.way === "key" && (
        <>
          <div className="grid gap-1.5">
            <span className="text-sm font-semibold">Where the key is sent</span>
            <Picker name="key-provider" label="Where the key is sent" className="h-10 max-w-none"
              value={f.keyMode === "gateway" ? "gateway" : f.api}
              onChange={(v) => setF((s) => v === "gateway" ? { ...s, keyMode: "gateway" } : { ...s, keyMode: "provider", api: v })}
              options={[...apis.map((a) => ({ value: a.word, label: a.short, description: a.kind === "claude" ? "Claude Code runs it" : "Model only runs it: Workroom asks the model itself" })),
                { value: "gateway", label: "A gateway of my own", description: "Any HTTPS address that takes a key" }]} />
            {f.keyMode === "provider" && apis.find((a) => a.word === f.api)?.keys_page ? (
              <a id="account-keys-page" href={apis.find((a) => a.word === f.api)!.keys_page} target="_blank" rel="noopener noreferrer" className="text-xs text-primary hover:underline">
                Make a key on {apis.find((a) => a.word === f.api)!.short}’s own page</a>
            ) : null}
          </div>
          {f.keyMode === "gateway" && (
            <>
              <div className="grid gap-1.5">
                <span className="text-sm font-semibold">What it speaks</span>
                <Segmented name="gateway-kind" label="What it speaks" value={f.kind === "model" ? "model" : "claude"} onChange={(v) => set("kind", v)}
                  options={[{ value: "model", label: "The OpenAI chat API" }, { value: "claude", label: "Anthropic’s Messages API" }]} />
              </div>
              <div className="grid gap-4 sm:grid-cols-2">
                {field("base_url", { label: "Address", mono: true, example: "https://llm.example.org:8443", hint: "HTTPS, a host and a port, no path." })}
                {field("key_header", { label: "Header that takes the key", mono: true, example: "authorization", hint: "authorization sends it as Bearer KEY." })}
              </div>
            </>
          )}
          {keyKind(f, kinds, apis) === "model"
            ? field("model", { label: "Model", mono: true, placeholder: "the model’s name", hint: "Its name as the provider lists it." })
            : field("model", { label: "Model", optional: true, mono: true, hint: "Left empty, Claude Code asks for its own models." })}
          {keyKind(f, kinds, apis) === "model" && (
            <p id="account-key-model-only" className="text-xs text-muted-foreground">Model only asks this model directly, with a few basic tools; no program to install.</p>
          )}
          {!editing && field("key", { label: "Key", optional: true, type: "password", mono: true, autoComplete: "new-password",
            hint: "Kept in Workroom’s data folder, outside every sandbox, and never shown again. You can set it later too." })}
        </>
      )}

      {f.way === "server" && (
        <>
          <div className="grid gap-1.5">
            <span className="text-sm font-semibold">Program</span>
            <Segmented name="server-kind" label="Program" value={f.kind} onChange={(v) => set("kind", v)}
              options={kindsHere(kinds, "server", programs).map((k) => ({ value: k.kind, label: isHere(k, programs) ? k.name : `${k.name} (not on this machine)` }))} />
            {f.kind === "model" && (
              <p id="account-model-only" className="text-xs text-muted-foreground">
                No agent program: Workroom sends each message to the model itself and gives it a few basic tools to read and change the task’s files and run commands, in its sandbox, asking you first where your rules say. A server that does not take tools gets the conversation alone.
              </p>
            )}
          </div>
          <div className="grid gap-4 sm:grid-cols-2">
            {field("model", { label: "Model", mono: true, example: "qwen3-coder", hint: "Its name as the server knows it." })}
            <div className="grid content-start gap-1.5">
              {field("context_tokens", { label: "Context size in tokens", optional: true, mono: true, inputMode: "numeric", example: "131072",
                hint: "How long one conversation may get: at most what the server takes, and less where several agents share its room. From 1024 to 10000000." })}
              {saidNow && <ContextWords said={saidNow} />}
            </div>
          </div>
          {field("runs_on", { label: "Computer it runs on", optional: true, example: "Workstation",
            hint: "For an address that leads to another computer, such as a tunnel’s: what you call that computer. It is shown with the account." })}
          <TryIt kind={f.kind} base_url={f.base_url.trim()} model={f.model.trim()} password={f.password.trim()}
            account={keptOf} key_unencrypted={f.unencrypted} onContext={triedContext} />
        </>
      )}
      <OrgsField value={f.orgs} onChange={(v) => set("orgs", v)} id={editing ? account?.id : undefined} />
      {!editing && (
        <label htmlFor="account-offer" className="flex items-start gap-3 rounded-lg border px-3 py-2.5 text-sm">
          <Switch id="account-offer" className="mt-0.5" checked={offer} onCheckedChange={(v: boolean) => setOffer(v)} />
          <span className="grid gap-0.5"><span className="font-medium">Offer it for new tasks</span>
            <span className="text-xs text-muted-foreground">New task lists it as an agent to run as. “Before you start” asks you again before an agent starts.</span></span>
        </label>
      )}
      {!editing && offer && (
        <label htmlFor="account-default" className="flex items-start gap-3 rounded-lg border px-3 py-2.5 text-sm">
          <Switch id="account-default" className="mt-0.5" checked={useIt} onCheckedChange={(v: boolean) => setUseIt(v)} />
          <span className="grid gap-0.5"><span className="font-medium">Use it for new work</span>
            <span className="text-xs text-muted-foreground">{`A task, quick chat or item that names no agent runs as it${current ? `, in place of ${current.label}${currentReady ? "" : `, which cannot run a turn yet (${currentReadiness?.words.toLowerCase()})`}` : ""}. You can change it on this page.`}</span></span>
        </label>
      )}
      {inUse && (
        <div id="account-in-use" role="alert" className="grid gap-3 rounded-lg border border-wb-s-amber/40 bg-wb-s-amber/10 px-3 py-3 text-sm">
          <p className="flex gap-2"><CircleAlert className="mt-0.5 size-4 shrink-0 text-wb-s-amber" aria-hidden /><span className="min-w-0 break-words">{inUse.words}</span></p>
          <div className="flex flex-wrap gap-2">
            <Button id="account-switch-anyway" type="button" size="sm" disabled={busy} onClick={() => void switchAnyway()}>Switch to {inUse.to} anyway</Button>
            <Button id="account-add-instead" type="button" size="sm" variant="outline" disabled={busy} onClick={() => void addInstead()}>Add a new account for {inUse.to}</Button>
          </div>
        </div>
      )}
      <Refusal text={refused} />
    </FormDialog>
  );
}

export function KeyDialog({ account, onClose }: { account: Account; onClose: () => void }) {
  const [key, setKey] = useState("");
  const [tried, setTried] = useState(false);
  const [busy, setBusy] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);
  const k = account.key;
  // A model server's own key: the server is asked at once whether it takes it.
  const own = account.wants_password;
  const save = async () => {
    setTried(true); setRefused(null);
    if (!key.trim()) return;
    setBusy(true);
    const { r, error } = await send<PasswordKept>(`/api/accounts/${encodeURIComponent(account.id)}/key`, { key: key.trim() }, KEYS, unlessRefused);
    setBusy(false);
    if (r?.usage?.password === "refused") setRefused(r.said ?? "The server didn’t accept the key.");
    else if (r) { setKey(""); onClose(); } else setRefused(error);
  };
  return (
    <FormDialog id="key-form" open onOpenChange={(o) => !o && onClose()} busy={busy} onSubmit={() => void save()}
      title={`${k?.set ? "Replace" : "Set"} the key of ${account.label}`} submit="Keep key"
      description={<>It is sent only to <span className="font-mono">{k?.host ? `${k.host}:${k.port}` : account.base_url}</span>, by Workroom, outside the sandbox. The agent never holds it, and no page shows it again.</>}>
      {k?.set && (
        <p className="text-sm text-muted-foreground">Now: a key{k.last4 ? <> ending in <span className="font-mono">{k.last4}</span></> : null}{k.set_at ? `, set ${dateTime(k.set_at)}` : ""}{k.usable ? "." : `, not usable: ${k.why}`}</p>
      )}
      <Field label="Key" error={tried && !key.trim() ? "Paste the key." : null}
        hint={!own ? "One word of 8 to 512 characters. Give the account a key with a spending limit, made for this use." : "The one the model server was started with (vLLM and llama.cpp: --api-key)."}>
        {(p) => <TextInput {...p} name="key" type="password" mono autoComplete="new-password" spellCheck={false} value={key} onChange={(e) => setKey(e.target.value)} />}
      </Field>
      <Refusal text={refused} />
    </FormDialog>
  );
}

/** What uses an account: a named agent (with its organization), or an item, in words (GET /api/accounts/ID/users); of
 *  another organization only that there is one (`elsewhere`), and whether it works now. */
export type AccountUser = { elsewhere?: true; words: string; item: number | null; working: boolean; agent: { org: string; id: string } | null };

/** Removing an account that agents or items run as: they are listed, and moved to another login first (one on the same
 *  model server where there is one, else the login new work runs as), so nothing is left that cannot run. Removing it
 *  anyway leaves them as they are, and says so; keeping it closes the dialog. */
export function RemoveDialog({ account, users, accounts, onClose }: { account: Account; users: AccountUser[]; accounts: Account[]; onClose: () => void }) {
  const here = useHere();
  const said = usersSaid(users, here);
  const others = accounts.filter((a) => a.id !== account.id && a.found && !(a.default && !a.found));
  const sameServer = account.base_url ? others.find((a) => a.base_url === account.base_url && a.model === account.model) ?? others.find((a) => a.base_url === account.base_url) : undefined;
  const [to, setTo] = useState(sameServer?.id ?? preferredLogin(others)?.id ?? others[0]?.id ?? "");
  const [busy, setBusy] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);
  const working = users.filter((u) => u.working);
  const busyNow = [...said.named.filter((u) => u.working).map((u) => u.words), ...(working.some((u) => !said.named.includes(u)) ? ["work in other organizations"] : [])];
  const remove = async (body: Record<string, unknown>) => {
    setBusy(true); setRefused(null);
    const { r, error } = await send(`/api/accounts/${encodeURIComponent(account.id)}/remove`, body, [...KEYS, ["org-agents"]]);
    setBusy(false);
    if (r) onClose(); else setRefused(error);
  };
  const toName = others.find((a) => a.id === to)?.label ?? to;
  return (
    <FormDialog id="account-remove-form" open onOpenChange={(o) => !o && onClose()} busy={busy} busyText="Removing…" wide
      title={`${account.label} is in use`} submit={to ? "Move them and remove" : "Remove anyway"} submitId="account-remove-move" cancel="Keep it"
      onSubmit={() => void remove(to ? { move_to: to } : { anyway: true })}
      description={<>Removing it takes it out of the settings file. These run as it now, and could not run without it:</>}
      extra={to ? <Button type="button" id="account-remove-anyway" variant="ghost" className="h-10 rounded-full px-4 text-destructive hover:text-destructive" disabled={busy}
        onClick={() => void remove({ anyway: true })}>Remove anyway</Button> : null}>
      <ul id="account-users" className="grid gap-1 text-sm">
        {said.named.map((u) => <li key={u.words} data-user={u.agent ? `agent:${u.agent.id}` : `item:${u.item}`} className="flex items-center gap-2">
          <span aria-hidden className="size-1.5 shrink-0 rounded-full bg-muted-foreground" />{u.words}{u.working ? <span className="text-xs text-wb-s-amber">(working now)</span> : null}</li>)}
        {said.elsewhere ? <li data-user="elsewhere" className="flex items-center gap-2"><span aria-hidden className="size-1.5 shrink-0 rounded-full bg-muted-foreground" />{said.elsewhere}</li> : null}
      </ul>
      {others.length ? (
        <Field label="Move them to" hint={<>Each agent then runs as {toName}, with the program it brings; an item’s next turn starts a new conversation. Remove anyway leaves them unable to run until you pick another login for each.</>}>
          {() => <div id="account-move-to"><Picker name="account-move-to" className="max-w-none" label="Move them to" options={loginOptions(others)} value={to} onChange={setTo} /></div>}
        </Field>
      ) : <p className="text-sm text-muted-foreground">There is no other login to move them to. Add one first, or remove it anyway: they cannot run until it is back.</p>}
      {working.length > 0 && <p id="account-remove-working" className="text-sm text-wb-s-amber">{busyNow.join(", ")} {working.length === 1 ? "is" : "are"} working now. Removing the account stops {working.length === 1 ? "that turn" : "those turns"}: without it {working.length === 1 ? "it" : "they"} could do nothing more.</p>}
      <Refusal text={refused} />
    </FormDialog>
  );
}
