// What a service on the internet offers, inside its row on the Tools page: each of its tools with the person's choice
// for it (ask, allow, off), what the service claims of it, and, when it says something else than it did, the old words
// beside the new. Workroom asks the service itself (POST /api/mcp/ID/look); everything it says is shown as its words.
import { useState } from "react";
import { ChevronDown, CircleAlert, RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { Segmented } from "@/components/app/form";
import { Pill } from "@/components/app/pill";
import { send } from "@/lib/api";
import type { ServiceTool, Tool } from "@/lib/queries";
import { ago } from "@/lib/time";
import { Fold } from "@/task/WaitCard";

const pathOf = (id: string) => `/api/mcp/${encodeURIComponent(id)}`;
const KEYS = [["mcp"]];
type Choice = ServiceTool["choice"];

/** Ask a service what it offers. The page then reads the answer, or why there was none, from the tool itself. */
export const lookAt = (id: string) => send(`${pathOf(id)}/look`, {}, KEYS, null);

export function ServiceTools({ t }: { t: Tool }) {
  const [looking, setLooking] = useState(false);
  const { tools = [], look = null } = t.offers ?? {};
  const now = tools.filter((x) => !x.gone);
  const refresh = async () => { setLooking(true); await lookAt(t.id); setLooking(false); };
  const count = `It offers ${now.length === 1 ? "one tool" : `${now.length} tools`}`;
  return (
    <div data-offers={t.id} className="space-y-3">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <p className="text-sm font-medium text-foreground" role="status">
          {looking ? "Asking it what it offers…" : !look ? "Nobody has asked it yet what it offers." : look.problem && !now.length ? "What it offers is not known." : count}
        </p>
        {look && !looking && <span className="text-xs">asked {ago(look.ts)} ago</span>}
        <Button data-look={t.id} variant="outline" className="wb-press h-10 rounded-full px-4 text-xs" disabled={looking} onClick={() => void refresh()}>
          <RefreshCw className="size-3.5" /> {look ? "Look again" : "Ask it now"}
        </Button>
      </div>
      {look?.problem && !looking && (
        <div data-look-problem className="rounded-xl bg-wb-s-amber-bg px-3 py-2">
          <p className="text-sm text-foreground">Workroom asked it, but {look.problem}.{now.length > 0 && " Below is what it offered before."}</p>
          {look.details && (
            <Collapsible>
              <CollapsibleTrigger className="group inline-flex min-h-10 items-center gap-1 rounded text-xs font-medium focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
                Details <ChevronDown className="size-3.5 transition-transform group-data-[panel-open]:rotate-180" aria-hidden />
              </CollapsibleTrigger>
              <CollapsibleContent className="break-words pb-1 font-mono text-xs">{look.details}</CollapsibleContent>
            </Collapsible>
          )}
        </div>
      )}
      {tools.length > 0 && <ul className="divide-y rounded-xl border bg-background">{tools.map((x) => <OfferedRow key={x.name} id={t.id} x={x} />)}</ul>}
    </div>
  );
}

const CHOICES: { value: Choice; label: string }[] = [{ value: "ask", label: "Ask me" }, { value: "allow", label: "Allow" }, { value: "off", label: "Off" }];

function OfferedRow({ id, x }: { id: string; x: ServiceTool }) {
  const [busy, setBusy] = useState(false);
  const choose = async (choice: Choice) => {
    if (busy) return;
    setBusy(true);
    await send(`${pathOf(id)}/choice`, { tool: x.name, choice, print: x.print }, KEYS, null);
    setBusy(false);
  };
  return (
    <li data-offered={x.name} data-choice={x.choice} className="grid gap-2 px-3 py-3 @min-[40rem]/main:grid-cols-[minmax(0,1fr)_auto] @min-[40rem]/main:gap-4">
      <div className="min-w-0 space-y-1">
        <p className="flex flex-wrap items-center gap-2">
          <span className="break-all font-mono text-sm font-medium text-foreground">{x.name}</span>
          {x.gone && <Pill>Not offered now</Pill>}
          {x.was && <Pill tone="amber" icon={CircleAlert}>Changed</Pill>}
        </p>
        {x.was ? (
          <div data-changed className="space-y-1.5 text-xs">
            <p>The service says something else of it than before, {x.choice === "off" ? "and it stays off." : "so you are asked before each call again."}</p>
            <Said label="Before" said={x.was} />
            <Said label="Now" said={x} />
            {x.choice === "ask" && <Button data-keep-asking variant="outline" className="wb-press h-10 rounded-full px-4 text-xs" disabled={busy} onClick={() => void choose("ask")}>I have read it, keep asking me</Button>}
          </div>
        ) : <Said said={x} />}
        {x.reads_only && <p className="text-xs">The service says it only reads. Workroom cannot check that.</p>}
      </div>
      <div className={busy ? "opacity-60" : undefined} aria-busy={busy}>
        <Segmented name={`choice-${x.name}`} label={`When an agent wants to use ${x.name}`} value={x.choice} onChange={(v) => void choose(v)} options={CHOICES} />
      </div>
    </li>
  );
}

function Said({ label, said }: { label?: string; said: { description: string; takes: string[] } }) {
  const words = (
    <div className="text-xs">
      <p className="whitespace-pre-line break-words">{label && <span className="font-semibold text-foreground">{label}: </span>}{said.description || "The service says nothing about it."}</p>
      {said.takes.length > 0 && <p className="break-words">Asks for: {said.takes.join(", ")}</p>}
    </div>
  );
  // What changed is never folded away: it may stand at the end of a long text.
  return label ? words : <Fold>{words}</Fold>;
}

/** Does a service want something of the person that a sign-in gives? The words of the row and of its button. */
export function signInWanted(t: Tool): { words: string; said: string } | null {
  const s = t.sign_in, wants = t.offers?.look?.wants;
  if (s && !s.usable) return { words: "Sign in again", said: s.ended ? "Its sign-in has ended. Nothing is sent to it until you sign in again." : `Its sign-in cannot be used${s.why ? `: ${s.why}` : ""}. Sign in again.` };
  if (s && wants === "again") return { words: "Sign in again", said: "It does not take the sign-in any more. Sign in again." };
  if (s && (s.more?.length || wants === "more")) return { words: "Wants more rights", said: "For something an agent wanted there, the service asks for more than you gave. Sign in again if you want to give it." };
  if (!s && wants === "sign_in") return { words: "Wants a sign-in", said: "It wants you to sign in on its own page, or a key if it gives you one. Agents cannot use it until then." };
  return null;
}

/** What the closed row says of a service, when there is something to say. */
export function serviceNote(t: Tool): { tone: "amber" | "muted"; words: string } | null {
  if (t.key && !(t.key.set && t.key.usable)) return { tone: "amber", words: "Needs a key or sign-in" };
  const wanted = signInWanted(t);
  if (wanted) return { tone: "amber", words: wanted.words };
  if (t.kind !== "http" || !t.offers) return null;
  const { tools, look } = t.offers;
  if (tools.some((x) => x.was && x.choice !== "off")) return { tone: "amber", words: "Changed" };
  if (look?.problem) return { tone: "amber", words: "No answer" };
  return null;
}

export const offersWords = (t: Tool) => {
  const n = t.offers?.tools.filter((x) => !x.gone).length ?? 0;
  return n ? `, ${n === 1 ? "one tool" : `${n} tools`}` : "";
};
