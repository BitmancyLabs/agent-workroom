// Help for the form that adds a model server of the person's own: "Look for one on this computer" lists the servers that
// run at the usual places there or near them, so that nobody has to type an address, a model's name and a context size, and "Try it"
// asks the model one short question with a tool in it before anything is saved. Workroom asks both itself
// (engine/model_server); every name and word of a server is shown as plain text.
import { useEffect, useRef, useState } from "react";
import { Check, CircleAlert, CircleCheck, ExternalLink, Loader2, Lock, Play, Search } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Picker } from "@/components/workbench";
import { Refusal, TextInput } from "@/components/app/form";
import { api } from "@/lib/api";
import { cn } from "@/lib/utils";

/** `context` is the size the server says; `said_once_loaded`: it says none yet, and does once the model is loaded. */
type FoundModel = { name: string; context: number | null; said_once_loaded: boolean; cloud: boolean };
/** `unnameable` models have a name no account can hold; `embeddings` ones only help a search and answer no question. Neither is in `models`. */
type FoundServer = {
  base_url: string; program: string | null; password: boolean; loading: boolean;
  total: number; unnameable: number; embeddings: number; models: FoundModel[];
};
/** What the server said of a model's context size, and for which address and model it said it. */
export type ContextSaid = { base_url: string; model: string; context: number | null; said_once_loaded: boolean };
/** What a pick puts in the form. */
export type Picked = ContextSaid & { program: string | null; password: string };

const tokens = (n: number) => n.toLocaleString("en-US");
const place = (url: string) => url.replace(/^http:\/\//, "");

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
  const name = (end: string) => {
    const whole = `${model} on this machine${end}`;
    return whole.length <= MOST ? whole : `${cut(model, MOST - end.length)}${end}`;
  };
  const port = place(p.base_url).split(":").pop();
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
  return () => { last.current?.abort(); return (last.current = new AbortController()); };
}

/** `said`: what is known of the context size of the model the form names now. */
export function FindServers({ picked, said, onPick }: { picked: { base_url: string; model: string }; said?: ContextSaid; onPick: (p: Picked) => void }) {
  const [busy, setBusy] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);
  const [servers, setServers] = useState<FoundServer[] | null>(null);
  const waits = useEnds();
  // The passwords given here for servers that ask for one, by the server's address.
  const [passwords, setPasswords] = useState<Record<string, string>>({});
  // One server asked again with its password takes its own place in the list. What is wrong is said beside it.
  const unlock = async (base_url: string, password: string): Promise<string | null> => {
    const { signal } = waits();
    try {
      const [found] = (await api<{ servers: FoundServer[] }>("POST", "/api/model-servers/find", { base_url, password }, signal)).servers;
      if (signal.aborted) return null;
      if (!found) return "It doesn’t answer any more. Look again.";
      if (found.password) return "It didn’t accept this password.";
      setPasswords((all) => ({ ...all, [base_url]: password }));
      setServers((all) => all?.map((s) => (s.base_url === base_url ? found : s)) ?? null);
      return null;
    } catch (e) { return signal.aborted ? null : (e as Error).message; }
  };
  const look = async () => {
    if (busy) return;
    setBusy(true); setRefused(null);
    const { signal } = waits();
    let found: FoundServer[] | null = null, why: string | null = null;
    try { found = (await api<{ servers: FoundServer[] }>("POST", "/api/model-servers/find", undefined, signal)).servers; }
    catch (e) { why = (e as Error).message; }
    if (signal.aborted) return;
    setServers(found); setPasswords({}); setRefused(why); setBusy(false);
  };
  const chosen = !!said && !!servers?.some((s) => s.base_url === picked.base_url && s.models.some((m) => m.name === picked.model));
  return (
    <div id="find-servers" className="grid gap-3 rounded-xl border p-3">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <Button type="button" id="find-servers-look" variant="outline" className="wb-press h-10 rounded-full px-4" aria-disabled={busy} onClick={() => void look()}>
          {busy ? <Loader2 className="motion-safe:animate-spin" /> : <Search />}{busy ? "Looking…" : servers ? "Look again" : "Look for one on this computer"}
        </Button>
        <p className="min-w-0 flex-1 basis-56 text-xs text-muted-foreground">Asks the usual addresses of Ollama, LM Studio, llama.cpp, vLLM and SGLang on the computer Workroom runs on, and those near them (ports 8001 to 8099). Nothing else is asked.</p>
      </div>
      <div role="status" className="grid gap-3 empty:hidden">
        {servers && !busy && (servers.length ? servers.map((s) => <ServerFound key={s.base_url} s={s} picked={picked} onPick={(p) => onPick({ ...p, password: passwords[s.base_url] ?? "" })} onUnlock={(word) => unlock(s.base_url, word)} />) : <NoneFound />)}
        {servers && !busy && !chosen && (
          <p id="find-servers-unlisted" className="text-xs text-muted-foreground">Is yours not listed? One that asks for a password may be left out: type its address below.</p>
        )}
        {chosen && !busy && (
          <p id="find-servers-next" className="text-sm">The fields below are filled in. Next, press “Try it”{said.said_once_loaded ? ": it loads the model too, and then its size is known." : "."}</p>
        )}
      </div>
      <Refusal text={refused} />
    </div>
  );
}

function NoneFound() {
  return (
    <div id="find-servers-none" className="grid gap-2 text-sm">
      <p>No model server answered at the usual addresses on this computer, or near them (ports 8001 to 8099).</p>
      <p className="text-xs text-muted-foreground">Install one of these, get a model with it and start it, then look again. Workroom installs, downloads and starts no model itself. Is yours at another address? Type it below.</p>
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

/** The password of a server that asks for one, to see its models. It goes to that server alone, and is kept only with the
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
        ? "There is a server here, and it asks for a password. Give it to see its models."
        : "There is a server here that asks for a password. If it is your model server, give the password to see its models."}</p>
      <div className="flex flex-wrap gap-2">
        <TextInput type="password" mono name="found-password" aria-label={`Password of the server at ${place(s.base_url)}`} autoComplete="new-password" spellCheck={false}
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

function ServerFound({ s, picked, onPick, onUnlock }: {
  s: FoundServer; picked: { base_url: string; model: string }; onPick: (p: Omit<Picked, "password">) => void; onUnlock: (password: string) => Promise<string | null>;
}) {
  const here = picked.base_url === s.base_url ? picked.model : "";
  const pick = (m: FoundModel) => onPick({ base_url: s.base_url, program: s.program, model: m.name, context: m.context, said_once_loaded: m.said_once_loaded });
  // Any program may ask for a password: one that says nothing more of itself is not called a model server.
  const title = s.program ?? (s.password ? "A server" : "A model server");
  return (
    <section data-server={s.base_url} aria-label={`${title} at ${place(s.base_url)}`} className="grid min-w-0 gap-1.5">
      <p className="flex flex-wrap items-baseline gap-x-2 text-sm">
        <span className="font-semibold">{title}</span>
        <span className="font-mono text-xs text-muted-foreground">{place(s.base_url)}</span>
        {s.total > 1 && <span className="wb-num text-xs text-muted-foreground">{s.total} models</span>}
      </p>
      {s.password ? (
        <Unlock s={s} onUnlock={onUnlock} />
      ) : s.loading ? (
        <p className="text-sm text-muted-foreground">It is still loading its model. Look again in a while.</p>
      ) : !s.models.length ? (
        <p className="text-sm text-muted-foreground">{noneToPick(s)}</p>
      ) : s.models.length <= FEW ? (
        <div role="radiogroup" aria-label={`Models of ${s.program ?? place(s.base_url)}`} className="grid gap-1">
          {s.models.map((m) => (
            <button key={m.name} type="button" role="radio" aria-checked={here === m.name} data-model={m.name} onClick={() => pick(m)}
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
            onChange={(name) => { const m = s.models.find((x) => x.name === name); if (m) pick(m); }} />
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
/** `password` is one typed in the form; `account` one whose kept password is asked with. */
type Asked = { kind: string; base_url: string; model: string; password: string; account: string };
const same = (a: Asked, b: Asked) => (Object.keys(a) as (keyof Asked)[]).every((k) => a[k] === b[k]);

/** One short question with a tool in it, asked of what the form says now. The answer is shown only while the form still
 *  says it. */
export function TryIt({ kind, base_url, model, password, account, onContext }: Asked & { onContext: (asked: Asked, context: number) => void }) {
  const now: Asked = { kind, base_url, model, password, account };
  // The question on its way; another press on other values ends it and takes its place.
  const [asking, setAsking] = useState<Asked | null>(null);
  const waits = useEnds();
  const [came, setCame] = useState<{ asked: Asked; tried?: Tried; refused?: string } | null>(null);
  const busy = asking !== null && same(asking, now);
  const shown = !busy && came && same(came.asked, now) ? came : null;
  const go = async () => {
    if (busy) return;
    if (!base_url || !model) { setCame({ asked: now, refused: "Give the server’s address and the model’s name first." }); return; }
    const { signal } = waits();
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
