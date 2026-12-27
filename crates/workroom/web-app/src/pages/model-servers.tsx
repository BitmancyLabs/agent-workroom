// The part of an account's form that is about a model server of the person's own. They type what they know, its address and a
// key if it wants one, and "Find its models" fills in the rest; "Look for one on this computer" lists the servers that run at
// the usual places there or near them; and "Try it" asks the model one short question with a tool in it before anything is
// saved. Workroom asks all of them itself (engine/model_server); every name and word of a server is shown as plain text.
import { useEffect, useRef, useState } from "react";
import { Check, CircleAlert, CircleCheck, ExternalLink, Loader2, Lock, Play, Search } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Picker } from "@/components/workbench";
import { Field, Refusal, TextInput } from "@/components/app/form";
import { api } from "@/lib/api";
import { cn } from "@/lib/utils";
import { KeyUnencrypted, ServerPassword } from "./server-password";

/** `context` is the size the server says; `said_once_loaded`: it says none yet, and does once the model is loaded. */
type FoundModel = { name: string; context: number | null; said_once_loaded: boolean; cloud: boolean };
/** `unnameable` models have a name no account can hold; `embeddings` ones only help a search and answer no question. Neither is in `models`. */
type FoundServer = {
  base_url: string; program: string | null; password: boolean; loading: boolean;
  total: number; unnameable: number; embeddings: number; models: FoundModel[];
};
/** What the server said of a model's context size, and for which address and model it said it. */
export type ContextSaid = { base_url: string; model: string; context: number | null; said_once_loaded: boolean };
/** What a pick puts in the form. `password`: the key given in the list of this computer's servers; null leaves the form's own. */
export type Picked = ContextSaid & { program: string | null; password: string | null };

const tokens = (n: number) => n.toLocaleString("en-US");
const place = (url: string) => url.replace(/^http:\/\//, "");
const hostPort = (url: string) => { const [host, port] = url.replace(/^https?:\/\//, "").split(":"); return [host, port ?? (url.startsWith("https:") ? "443" : "80")]; };
/** Whether two addresses, as typed or in full, name one server. How it is spoken to counts only where both say it, and so
 *  does the port with "port left out". With "any port" it is the computer that counts, but for this one's own address,
 *  where a port may lead to another. */
export function sameServer(a: string, b: string, loose?: "port left out" | "any port"): boolean {
  const [one, other] = [a, b].map((url) => {
    const [, scheme, place = ""] = /^(?:(https?):\/\/)?([^/]*)/.exec(url.trim().toLowerCase())!;
    const [host, port] = place.split(":");
    return { scheme, host, port: port || (scheme === "https" ? "443" : scheme ? "80" : "") };
  }) as [{ scheme?: string; host?: string; port: string }, { scheme?: string; host?: string; port: string }];
  return one.host === other.host && (one.port === other.port || (!!loose && !(one.port && other.port)) || (loose === "any port" && !HERE.test(one.host ?? ""))) && (!one.scheme || !other.scheme || one.scheme === other.scheme);
}
// The names a computer has for itself.
const HERE = /^(localhost|127(\.\d+){3})$/;

// The most characters an account's name may have (crates/agent/src/accounts.rs).
const MOST = 60;
// A name in at most `most` characters: one that is longer loses its middle, as its end often says which one it is.
const cut = (name: string, most: number) => {
  if (name.length <= most) return name;
  const end = Math.floor((most - 1) / 2);
  return `${name.slice(0, most - 1 - end)}…${name.slice(-end)}`;
};
/** A name for an account of a picked model, which an account can always have. One that another account has already
 *  (`taken`) says which server it is of too, and is numbered when that is not enough. */
export function suggestedName(p: Pick<Picked, "base_url" | "model" | "program">, taken: string[]): string {
  const model = p.model.split("/").pop() || p.model;
  const has = new Set(taken.map((t) => t.toLowerCase()));
  const [host = "", port] = hostPort(p.base_url);
  const where = HERE.test(host) ? "this machine" : host;
  const name = (end: string) => {
    const whole = `${model} on ${where}${end}`;
    return whole.length <= MOST ? whole : `${cut(model, MOST - end.length)}${end}`;
  };
  const ends = ["", ...(p.program ? [` (${p.program})`] : []), ` (${port})`];
  for (const end of ends) if (!has.has(name(end).toLowerCase())) return name(end);
  for (let n = 2; ; n++) { const one = name(` (${port}, ${n})`); if (!has.has(one.toLowerCase())) return one; }
}
// Up to this many models are shown as rows; more go into one menu with a search.
const FEW = 5;
// Where Ollama and LM Studio are to be had, by their makers.
const INSTALL = [["Ollama", "https://ollama.com/download"], ["LM Studio", "https://lmstudio.ai/download"]] as const;

const sizeWords = (m: FoundModel) => [
  m.context ? `takes conversations up to ${tokens(m.context)} tokens, says the server` : m.said_once_loaded ? "its size is known once the model is loaded" : "",
  m.cloud ? "runs on Ollama’s servers, not on this computer" : "",
].filter(Boolean).join("; ");

/** What a server without a model to pick has. */
function noneToPick(s: FoundServer): string {
  if (!s.unnameable && !s.embeddings) return `It has no model yet. Get one with ${s.program ?? "it"}, then look again.`;
  const name = `Workroom can’t use ${s.unnameable === 1 ? "its name" : "their names"}: a name may have letters, digits and . _ : / - @ + only, so no blanks and no brackets. Give the model a plain name in the server${s.program === "llama.cpp" ? " (llama.cpp: --alias NAME)" : ""}, then look again.`;
  const embeddings = "only help a search (they make embeddings, or sort what it found) and answer no questions.";
  if (!s.embeddings) return `It has ${s.unnameable === 1 ? "a model" : `${s.unnameable} models`}, but ${name}`;
  if (!s.unnameable) return `Its models ${embeddings} Get one that chats, then look again.`;
  return `Some of its models ${embeddings} It has ${s.unnameable === 1 ? "one other" : `${s.unnameable} others`}, but ${name}`;
}

/** One question to Workroom at a time: a new one ends the one before, and so does leaving the form, so that none goes on
 *  that nobody waits for. */
function useEnds() {
  const last = useRef<AbortController | null>(null);
  useEffect(() => () => last.current?.abort(), []);
  return { begin: () => { last.current?.abort(); return (last.current = new AbortController()); }, end: () => last.current?.abort() };
}

/** What came of a look: at the address in the form (`typed`, as it was asked), or at this computer's usual places. `said`: why
 *  there is none, or why the key was not sent; `unencrypted`: the person can let it go there unencrypted. */
type Came = { servers: FoundServer[]; said: string | null; unencrypted: boolean; typed: { address: string; key: string; kept: boolean } | null };

/** Where the person's server is: its address and, if it wants one, its key. "Find its models" asks it, and "Look for one on
 *  this computer" the usual places there. `said`: what is known of the context size of the model the form names now.
 *  `account`: one whose kept key is asked with. `more`: the fields for a key that is kept. */
export function FindServers({ picked, said, password, account, errors, adding, onAddress, onPassword, onPick, more, unencrypted, onUnencrypted }: {
  picked: { base_url: string; model: string; context: string }; said?: ContextSaid; password: string; account: string; errors: { base_url?: string; password?: string };
  adding: boolean; onAddress: (v: string) => void; onPassword: (v: string) => void; onPick: (p: Picked) => void; more?: React.ReactNode;
  unencrypted: boolean; onUnencrypted: (yes: boolean) => void;
}) {
  const [busy, setBusy] = useState<"typed" | "here" | null>(null);
  const [refused, setRefused] = useState<string | null>(null);
  const [came, setCame] = useState<Came | null>(null);
  const waits = useEnds();
  // The address at which sending the key unencrypted was asked about: the question stays there, whatever is answered.
  const [askedAt, setAskedAt] = useState(unencrypted ? picked.base_url : "");
  // The keys given here for servers that ask for one, by the server's address.
  const [passwords, setPasswords] = useState<Record<string, string>>({});
  const address = picked.base_url.trim(), key = password.trim();
  // An answer about words that were changed since is not waited for: it would write over them.
  useEffect(() => { if (busy === "typed") { waits.end(); setBusy(null); } }, [address, key, account]); // eslint-disable-line react-hooks/exhaustive-deps
  const typedNow = useRef(picked);
  useEffect(() => { typedNow.current = picked; });
  const ask = (base_url: string, word: string, signal: AbortSignal, keptOf = "", plain = false) =>
    api<{ servers: FoundServer[]; said?: string | null; unencrypted?: boolean }>("POST", "/api/model-servers/find", { base_url, password: word, account: keptOf, key_unencrypted: plain }, signal);
  // One server asked again with its key takes its own place in the list. What is wrong is said beside it.
  const unlock = async (base_url: string, word: string): Promise<string | null> => {
    const { signal } = waits.begin();
    try {
      const { servers: [found], said: why } = await ask(base_url, word, signal);
      if (signal.aborted) return null;
      if (!found) return why ?? "It doesn’t answer any more. Look again.";
      if (found.password) return why ?? "It didn’t accept this key.";
      setPasswords((all) => ({ ...all, [base_url]: word }));
      setCame((all) => all && { ...all, servers: all.servers.map((s) => (s.base_url === base_url ? found : s)) });
      return null;
    } catch (e) { return signal.aborted ? null : (e as Error).message; }
  };
  const look = async (where: "typed" | "here", plain = unencrypted) => {
    if (busy && plain === unencrypted) return;
    if (where === "typed" && !address) { setCame(null); setRefused("Give the server’s address first, such as 192.0.2.50:8000."); return; }
    setBusy(where); setRefused(null); setCame(null); setPasswords({});
    const { signal } = waits.begin();
    const before = typedNow.current;
    const typed = where === "typed" ? { address, key, kept: !!account } : null;
    let found: Came | null = null, why: string | null = null;
    try {
      const r = typed ? await ask(address, key, signal, account, plain) : await api<{ servers: FoundServer[] }>("POST", "/api/model-servers/find", undefined, signal);
      found = { servers: r.servers, said: ("said" in r && (r.said as string | null)) || null, unencrypted: "unencrypted" in r && r.unencrypted === true, typed };
    } catch (e) { why = (e as Error).message; }
    if (signal.aborted) return;
    setCame(found); setRefused(why); setBusy(null);
    if (found?.unencrypted) setAskedAt(address);
    // One server with one model leaves nothing to choose. An account that is there keeps the model it names, and so does
    // a form where one, or its size, was typed meanwhile.
    const [s, ...others] = found?.servers ?? [];
    if (typed && s && !others.length && s.models.length === 1 && s.total === 1 && typedNow.current.model === before.model && typedNow.current.context === before.context && (adding || !before.model)) onPick(pickOf(s, s.models[0]!, null));
  };
  // What a typed address gave is shown while the form still has that address.
  const shown = came && (!came.typed || came.typed.address === address || came.servers.some((s) => s.base_url === address)) ? came : null;
  const servers = shown?.servers;
  const chosen = !!said && !!servers?.some((s) => s.base_url === address && s.models.some((m) => m.name === picked.model));
  // Enter asks the server while the form has no model yet, and saves the form as anywhere else once it has.
  const enter = (e: React.KeyboardEvent) => { if (e.key === "Enter" && !picked.model.trim()) { e.preventDefault(); void look("typed"); } };
  return (
    <div id="find-servers" className="grid gap-3 rounded-xl border p-3">
      <div className="grid gap-4 sm:grid-cols-2">
        <Field label="Server address" hint="The IP address or name of the computer, and the port." error={errors.base_url}>
          {(p) => <TextInput {...p} name="base_url" mono className="placeholder:font-sans" placeholder="for example 192.0.2.50:8000" autoComplete="off" autoCapitalize="none" spellCheck={false}
            value={picked.base_url} onChange={(e) => onAddress(e.target.value)} onKeyDown={enter} />}
        </Field>
        <ServerPassword value={password} onChange={onPassword} onKeyDown={enter} kept={!!account} error={errors.password} />
      </div>
      {more}
      {(unencrypted || (!!askedAt && sameServer(askedAt, address, "port left out"))) && (!!key || !!account) && !/^https:/i.test(address) && (
        <KeyUnencrypted yes={unencrypted} onYes={(yes) => { onUnencrypted(yes); if (yes) void look("typed", true); else if (busy === "typed") { waits.end(); setBusy(null); } }} />
      )}
      <div className="flex flex-wrap items-center gap-2">
        <Button type="button" id="find-models" className="wb-press h-10 rounded-full px-4" aria-disabled={!!busy} onClick={() => void look("typed")}>
          {busy === "typed" ? <Loader2 className="motion-safe:animate-spin" /> : <Search />}{busy === "typed" ? "Asking…" : "Find its models"}
        </Button>
        {adding && (
          <Button type="button" id="find-servers-look" variant="outline" className="wb-press h-10 rounded-full px-4" aria-disabled={!!busy} onClick={() => void look("here")}>
            {busy === "here" ? <Loader2 className="motion-safe:animate-spin" /> : null}{busy === "here" ? "Looking…" : servers && !shown?.typed ? "Look again" : "Look for one on this computer"}
          </Button>
        )}
      </div>
      <div role="status" className="grid gap-3 empty:hidden">
        {servers && !busy && servers.map((s) => (
          <ServerFound key={s.base_url} s={s} picked={{ base_url: address, model: picked.model }} onPick={(m) => onPick(pickOf(s, m, shown?.typed ? null : passwords[s.base_url] ?? ""))}
            locked={!shown?.typed ? <Unlock s={s} onUnlock={(word) => unlock(s.base_url, word)} /> : (
              <p data-locked className="flex gap-2 text-sm text-muted-foreground"><Lock className="mt-0.5 size-4 shrink-0 text-wb-s-amber" aria-hidden /><span className="min-w-0 break-words">{shown.said
                ?? (shown.typed.key || shown.typed.kept ? "The server didn’t accept the key. Check it above, then press “Find its models” again." : "This server asks for an API key. Give it above, then press “Find its models” again.")}</span></p>
            )} />
        ))}
        {servers && !busy && !servers.length && (shown?.typed ? (
          <p id="find-models-none" className="flex gap-2 rounded-lg bg-wb-s-amber/10 px-3 py-2 text-sm text-foreground">
            <CircleAlert className="mt-0.5 size-4 shrink-0 text-wb-s-amber" aria-hidden /><span className="min-w-0 break-words">{shown.said}</span>
          </p>
        ) : <NoneFound />)}
        {servers && !busy && !chosen && !shown?.typed && (
          <p id="find-servers-unlisted" className="text-xs text-muted-foreground">Is yours not listed? One that asks for a key may be left out: type its address above.</p>
        )}
        {chosen && !busy && adding && (
          <p id="find-servers-next" className="text-sm">The fields below are filled in. Next, press “Try it”{said.said_once_loaded ? ": it loads the model too, and then its size is known." : "."}</p>
        )}
      </div>
      <Refusal id="find-refused" text={refused} />
    </div>
  );
}

const pickOf = (s: FoundServer, m: FoundModel, password: string | null): Picked =>
  ({ base_url: s.base_url, program: s.program, model: m.name, context: m.context, said_once_loaded: m.said_once_loaded, password });

function NoneFound() {
  return (
    <div id="find-servers-none" className="grid gap-2 text-sm">
      <p>No model server answered at the usual addresses on this computer, or near them (ports 8001 to 8099).</p>
      <p className="text-xs text-muted-foreground">Install one of these, get a model with it and start it, then look again. Workroom installs, downloads and starts no model itself. Is yours on another computer? Type its address above.</p>
      <div className="flex flex-wrap gap-2">
        {INSTALL.map(([name, url]) => (
          <a key={name} href={url} target="_blank" rel="noopener noreferrer" className="wb-press inline-flex h-10 items-center gap-1.5 rounded-full border px-4 text-sm text-primary hover:bg-muted">
            Install {name}<ExternalLink className="size-3.5" aria-hidden />
          </a>
        ))}
      </div>
    </div>
  );
}

/** The key of a server that asks for one, to see its models. It goes to that server alone, and is kept only with the
 *  account. */
function Unlock({ s, onUnlock }: { s: FoundServer; onUnlock: (password: string) => Promise<string | null> }) {
  const [word, setWord] = useState("");
  const [busy, setBusy] = useState(false);
  const [wrong, setWrong] = useState<string | null>(null);
  const go = async () => {
    if (busy || !word.trim()) return;
    setBusy(true); setWrong(null);
    const said = await onUnlock(word.trim());
    setBusy(false); setWrong(said);
  };
  return (
    <div className="grid gap-2">
      <p className="flex gap-2 text-sm text-muted-foreground"><Lock className="mt-0.5 size-4 shrink-0 text-wb-s-amber" aria-hidden />{s.program
        ? "There is a server here, and it asks for an API key. Give it to see its models."
        : "There is a server here that asks for an API key. If it is your model server, give the key to see its models."}</p>
      <div className="flex flex-wrap gap-2">
        <TextInput type="password" mono name="found-password" aria-label={`API key of the server at ${place(s.base_url)}`} autoComplete="new-password" spellCheck={false}
          className="min-w-0 flex-1 basis-48" value={word} onChange={(e) => setWord(e.target.value)}
          onKeyDown={(e) => { if (e.key === "Enter") { e.preventDefault(); void go(); } }} />
        <Button type="button" variant="outline" data-unlock className="wb-press h-10 rounded-full px-4" aria-disabled={busy || !word.trim()} onClick={() => void go()}>
          {busy ? <Loader2 className="motion-safe:animate-spin" /> : null}{busy ? "Asking…" : "See its models"}
        </Button>
      </div>
      {wrong && <p role="alert" className="text-xs font-medium text-destructive">{wrong}</p>}
    </div>
  );
}

/** `locked`: what is shown of one that wants a key. */
function ServerFound({ s, picked, onPick, locked }: { s: FoundServer; picked: { base_url: string; model: string }; onPick: (m: FoundModel) => void; locked: React.ReactNode }) {
  const here = picked.base_url === s.base_url ? picked.model : "";
  // Any program may ask for a key: one that says nothing more of itself is not called a model server.
  const title = s.program ?? (s.password ? "A server" : "A model server");
  return (
    <section data-server={s.base_url} aria-label={`${title} at ${place(s.base_url)}`} className="grid min-w-0 gap-1.5">
      <p className="flex flex-wrap items-baseline gap-x-2 text-sm">
        <span className="font-semibold">{title}</span>
        <span className="font-mono text-xs text-muted-foreground">{place(s.base_url)}</span>
        {s.total > 1 && <span className="wb-num text-xs text-muted-foreground">{s.total} models</span>}
      </p>
      {s.password ? (
        locked
      ) : s.loading ? (
        <p className="text-sm text-muted-foreground">It is still loading its model. Look again in a while.</p>
      ) : !s.models.length ? (
        <p className="text-sm text-muted-foreground">{noneToPick(s)}</p>
      ) : s.models.length <= FEW ? (
        <div role="radiogroup" aria-label={`Models of ${s.program ?? place(s.base_url)}`} className="grid gap-1">
          {s.models.map((m) => (
            <button key={m.name} type="button" role="radio" aria-checked={here === m.name} data-model={m.name} onClick={() => onPick(m)}
              className={cn("wb-press flex min-h-10 min-w-0 items-center gap-2 rounded-lg border px-3 py-1.5 text-left transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                here === m.name ? "border-primary bg-primary/5" : "hover:bg-muted")}>
              <span className="grid min-w-0 flex-1">
                <span className="break-all font-mono text-sm">{m.name}</span>
                {sizeWords(m) && <span className="wb-num text-xs text-muted-foreground">{sizeWords(m)}</span>}
              </span>
              <Check className={cn("size-4 shrink-0 text-primary", here !== m.name && "invisible")} aria-hidden />
            </button>
          ))}
        </div>
      ) : (
        <>
          <Picker name="found-model" label="Model" placeholder="Choose a model" className="h-10 max-w-none" value={here}
            options={s.models.map((m) => ({ value: m.name, label: m.name, description: sizeWords(m) || undefined }))}
            onChange={(name) => { const m = s.models.find((x) => x.name === name); if (m) onPick(m); }} />
          {s.total > s.models.length && <p className="wb-num text-xs text-muted-foreground">The first {s.models.length} are listed. Type the name of another below.</p>}
        </>
      )}
    </section>
  );
}

/** Which kind of number the context size is: the server's own word, or not known. Never a guess. */
export function ContextWords({ said }: { said: ContextSaid }) {
  return (
    <p id="context-said" className="wb-num text-xs text-muted-foreground">
      {said.context ? `The server says it takes conversations up to ${tokens(said.context)} tokens.`
        : said.said_once_loaded ? "The server doesn’t say it yet: it is known once the model is loaded, which “Try it” does."
          : "The server doesn’t say; ask whoever set it up, or leave it empty."}
    </p>
  );
}

type Tried = { result: string; works: boolean | null; said: string; context: number | null };
/** `password` is the key typed in the form; `account` one whose kept key is asked with. */
type Asked = { kind: string; base_url: string; model: string; password: string; account: string; key_unencrypted: boolean };
const same = (a: Asked, b: Asked) => (Object.keys(a) as (keyof Asked)[]).every((k) => a[k] === b[k]);

/** One short question with a tool in it, asked of what the form says now. The answer is shown only while the form still
 *  says it. */
export function TryIt({ kind, base_url, model, password, account, key_unencrypted, onContext }: Asked & { onContext: (asked: Asked, context: number) => void }) {
  const now: Asked = { kind, base_url, model, password, account, key_unencrypted };
  // The question on its way; another press on other values ends it and takes its place.
  const [asking, setAsking] = useState<Asked | null>(null);
  const waits = useEnds();
  const [came, setCame] = useState<{ asked: Asked; tried?: Tried; refused?: string } | null>(null);
  const busy = asking !== null && same(asking, now);
  const shown = !busy && came && same(came.asked, now) ? came : null;
  const go = async () => {
    if (busy) return;
    if (!base_url || !model) { setCame({ asked: now, refused: "Give the server’s address and the model’s name first." }); return; }
    const { signal } = waits.begin();
    setAsking(now); setCame(null);
    let out: { asked: Asked; tried?: Tried; refused?: string };
    try { out = { asked: now, tried: await api<Tried>("POST", "/api/model-servers/try", now, signal) }; }
    catch (e) { out = { asked: now, refused: (e as Error).message }; }
    if (signal.aborted) return;
    setAsking(null); setCame(out);
    if (out.tried?.context) onContext(now, out.tried.context);
  };
  const t = shown?.tried;
  const Icon = t?.works ? CircleCheck : CircleAlert;
  return (
    <div id="try-server" className="grid gap-2">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <Button type="button" id="try-server-go" variant="outline" className="wb-press h-10 rounded-full px-4" aria-disabled={busy} onClick={() => void go()}>
          {busy ? <Loader2 className="motion-safe:animate-spin" /> : <Play />}{busy ? "Trying…" : "Try it"}
        </Button>
        <p className="min-w-0 flex-1 basis-56 text-xs text-muted-foreground">{busy
          ? "The server may have to load the model first, which can take a minute or two."
          : "Asks the model one short question that needs a tool, as tasks do. Nothing is saved."}</p>
      </div>
      <div role="status" className="empty:hidden">
        {t && (
          <p id="try-server-said" data-result={t.result} className={cn("flex gap-2 rounded-lg px-3 py-2 text-sm text-foreground", t.works ? "bg-wb-s-green/10" : "bg-wb-s-amber/10")}>
            <Icon className={cn("mt-0.5 size-4 shrink-0", t.works ? "text-wb-s-green" : "text-wb-s-amber")} aria-hidden /><span className="min-w-0 break-words">{t.said}</span>
          </p>
        )}
      </div>
      <Refusal id="try-server-refused" text={shown?.refused} />
    </div>
  );
}
