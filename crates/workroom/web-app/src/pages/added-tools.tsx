// The tools a person added (MCP servers, GET /api/mcp), as the Tools page shows them: the list, the form that adds or
// changes one, and who may use it. A tool is for every agent, or for the named agents picked here or on their own pages:
// both write the same (POST /api/mcp/ID/users). The key of a service has a form of its own (tool-key.tsx), and so has signing in to one (tool-sign-in.tsx); a value that
// looks like one anywhere else is refused by the server.
import { useMemo, useState } from "react";
import type { UseQueryResult } from "@tanstack/react-query";
import { ChevronDown, CircleAlert, CircleCheck, Globe, KeyRound, LogIn, LogOut, Pencil, ShieldOff, Terminal, Trash2, Users } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { Switch } from "@/components/ui/switch";
import { Textarea } from "@/components/ui/textarea";
import { AgentAvatar, ErrorState, LoadingRows, useConfirm } from "@/components/workbench";
import { Field, FormDialog, NAME_FIRST, Refusal, Segmented, TextInput } from "@/components/app/form";
import { Pill } from "@/components/app/pill";
import type { Scope } from "@/components/app/scope";
import { at, EVERY, send } from "@/lib/api";
import { loadConsent } from "@/lib/consent";
import { openSettings } from "@/lib/openSettings";
import { useOrgs } from "@/lib/org";
import { useAgentsOf, type LedTo, type Tool, type Tools } from "@/lib/queries";
import { useNav } from "@/lib/route";
import { ListCard, RowMenu } from "./accounts-shared";
import { giveKey, KeyFields, KeyLine, orgsMissing, removeKey, ToolKeyDialog, useKeyForm, useOrgNames, type KeyForm } from "./tool-key";
import type { KnownService } from "./known-services";
import { lookAt, offersWords, serviceNote, ServiceTools, signInWanted } from "./service-tools";
import { SignInDialog, SignInLine, signOut } from "./tool-sign-in";

export const LINK = "rounded text-left font-medium text-primary underline-offset-2 hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring";
// A link that stands on a line of its own is as tall as a finger needs.
const LINK_ROW = `${LINK} inline-flex min-h-10 items-center text-xs`;

export const SettingLinks = ({ to }: { to: LedTo[] }) => <>{to.map((s) => (
  <button key={s.key} type="button" data-setting={s.key} className={LINK_ROW} onClick={() => void openSettings(s.section, s.key)}>Setting: {s.label}</button>
))}</>;

const COMMAND_PLACES: LedTo[] = [{ key: "agent.commands_egress", label: "Places commands and tool programs may reach", section: "network" }];

export const toolName = (t: { id: string; name?: string | null }) => t.name || t.id;
const listed = (names: string[]) => (names.length < 2 ? names.join("") : `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`);
/** How many agents have a tool, those of the organizations that are not shown too. */
const usersOf = (t: Tool) => t.agents.length + (t.elsewhere ?? 0);
/** The agents that have a tool, in words: those of the shown organizations by name, of the others how many. */
const agentsOf = (t: Tool, scope: Scope): string => {
  const names = t.agents.filter((a) => scope.shows(a.org)).map((a) => a.name), more = usersOf(t) - names.length;
  return listed(more ? [...names, `${more} ${more === 1 ? "agent" : "agents"} in other organizations`] : names);
};
const whoOf = (t: Tool, scope: Scope) => (t.every ? "For every agent" : usersOf(t) ? `For ${agentsOf(t, scope)}` : "No agent may use it yet");
const mcpPath = (id: string) => `/api/mcp/${encodeURIComponent(id)}`;

// What a tool's change makes the page read again: who may use one stands in the agents' files too.
const KEYS = [["mcp"], ["org-agents"]];
type Saved = { said?: string; consent_needed?: boolean; tool?: { id: string } };

// `tools`: those of the list that are shown (Tools.tsx).
export function AddedTools({ q, tools, scope }: { q: UseQueryResult<Tools>; tools: Tool[]; scope: Scope }) {
  const [editing, setEditing] = useState<Tool | null>(null);
  const [choosing, setChoosing] = useState<Tool | null>(null);
  const [keying, setKeying] = useState<Tool | null>(null);
  const [signing, setSigning] = useState<Tool | null>(null);
  const [dialog, confirm] = useConfirm();
  const remove = async (t: Tool) => {
    const yes = await confirm({
      name: "tool-remove", danger: true, yes: "Remove tool", title: `Remove the tool ${toolName(t)}?`,
      body: usersOf(t)
        ? `${agentsOf(t, scope)} still ${usersOf(t) === 1 ? "has" : "have"} it, so Workroom will refuse: take it back first, under “Who may use it”.`
        : t.every ? "Every agent has it now. Tasks go on without it from their next turn." : "No agent may use it, so nothing else changes.",
    });
    if (yes) await send(`${mcpPath(t.id)}/remove`, {}, KEYS);
  };
  const takeKey = async (t: Tool) => {
    const yes = await confirm({
      name: "tool-key-remove", danger: true, yes: "Remove key", title: `Remove the key of ${toolName(t)}?`,
      body: "It is deleted from this computer, and nothing is sent to the service until you give it one again. To end the key itself, revoke it where it was made.",
    });
    if (yes) await removeKey(t.id);
  };
  const leave = async (t: Tool) => {
    const yes = await confirm({
      name: "tool-sign-out", danger: true, yes: "Sign out", title: `Sign out of ${toolName(t)}?`,
      body: "What Workroom kept of the sign-in is deleted from this computer, and the service is told. Agents cannot use the tool until you sign in again.",
    });
    if (yes) await signOut(t.id);
  };
  return (
    <ListCard id="tool-list" title="Added by you" count={tools.length || undefined}>
      {q.isError ? <ErrorState name="tools" body={(q.error as Error).message} onRetry={() => void q.refetch()} />
        : q.isPending ? <LoadingRows rows={1} label="Loading tools" />
        : tools.length === 0 ? (
          <div className="border-t px-5 py-4">
            <p id="tools-none" className="max-w-prose text-pretty text-sm text-muted-foreground">
              You have added none. A tool you add lets agents reach something else, such as your documents or a tracker (an MCP server). Pick a service from the list below, or press “Add a tool”.
            </p>
          </div>
        ) : (
          <>
            <ul className="divide-y border-t">
              {tools.map((t) => <ToolRow key={t.id} t={t} scope={scope} onWho={() => setChoosing(t)} onEdit={() => setEditing(t)} onRemove={() => void remove(t)}
                onKey={() => setKeying(t)} onTakeKey={() => void takeKey(t)} onSignIn={() => setSigning(t)} onSignOut={() => void leave(t)} />)}
            </ul>
            <p className="border-t px-5 py-3 text-xs text-muted-foreground">Every call of a tool goes by your rule for other tools, which asks you first unless you changed it. For a service you can choose for each of its tools: open its row.</p>
          </>
        )}
      {editing && <ToolDialog tool={editing} scope={scope} onClose={() => setEditing(null)} />}
      {keying && <KeyThenRead tool={keying} onClose={() => setKeying(null)} />}
      {signing && <SignInThenRead tool={signing} onClose={() => setSigning(null)} />}
      {choosing && <WhoDialog tool={choosing} scope={scope} onClose={() => setChoosing(null)} />}
      {dialog}
    </ListCard>
  );
}

/** Bring a tool's row into view, opened. */
export function openTool(t: Tool) {
  const row = document.querySelector(`#tool-list [data-tool="${t.id}"]`), head = row?.querySelector<HTMLElement>("button");
  if (head?.getAttribute("aria-expanded") === "false") head.click();
  row?.scrollIntoView({ block: "center" });
  head?.focus({ preventScroll: true });
}

/** The form of a tool's key, and after it "Before you start" when that has to be read again. */
function KeyThenRead({ onClose, ...form }: { tool: Tool; start?: KeyForm; refused?: string | null; onClose: () => void }) {
  const [consent, setConsent] = useState(false);
  if (consent) return <ReadAgain onClose={onClose} />;
  return <ToolKeyDialog {...form} name={toolName(form.tool)} onClose={onClose} onSaved={(needed) => (needed ? setConsent(true) : onClose())} />;
}

/** Signing in to a tool's service, and after it "Before you start" when that has to be read again. */
function SignInThenRead({ tool, onClose }: { tool: Tool; onClose: () => void }) {
  const [consent, setConsent] = useState(false);
  if (consent) return <ReadAgain onClose={onClose} />;
  return <SignInDialog tool={tool} name={toolName(tool)} onClose={onClose} onSaved={(needed) => (needed ? setConsent(true) : onClose())} />;
}

function ToolRow({ t, scope, onWho, onEdit, onRemove, onKey, onTakeKey, onSignIn, onSignOut }: {
  t: Tool; scope: Scope; onWho: () => void; onEdit: () => void; onRemove: () => void; onKey: () => void; onTakeKey: () => void;
  onSignIn: () => void; onSignOut: () => void;
}) {
  const remote = t.kind === "http";
  const Icon = remote ? Globe : Terminal;
  const what = remote ? t.url ?? "" : [t.command, ...(t.args ?? []).map((a) => (/\s/.test(a) ? JSON.stringify(a) : a))].join(" ");
  const env = Object.entries(t.env ?? {});
  const nobody = !t.every && usersOf(t) === 0;
  const note = serviceNote(t);
  return (
    <li data-tool={t.id} className="relative">
      <Collapsible>
        <CollapsibleTrigger className="group flex w-full items-center gap-3 py-3 pl-5 pr-16 text-left hover:bg-accent/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring">
          <span className="grid size-10 shrink-0 place-items-center rounded-xl bg-primary/10 text-primary"><Icon className="size-4" /></span>
          <span className="flex min-w-0 flex-1 flex-col gap-1 @min-[40rem]/main:flex-row @min-[40rem]/main:items-center @min-[40rem]/main:gap-4">
            <span className="min-w-0 flex-1">
              <span className="block truncate text-sm font-semibold">{toolName(t)}</span>
              <span className="line-clamp-2 text-xs text-muted-foreground" data-who>{whoOf(t, scope)}{offersWords(t)}</span>
            </span>
            {!t.ok ? <Pill tone="red" icon={CircleAlert} className="self-start @min-[40rem]/main:self-auto">Not usable</Pill>
              : note ? <Pill tone={note.tone} icon={CircleAlert} className="self-start @min-[40rem]/main:self-auto">{note.words}</Pill>
              : nobody ? <Pill tone="amber" className="self-start @min-[40rem]/main:self-auto">Not in use</Pill>
              : <Pill tone="green" icon={CircleCheck} className="self-start @min-[40rem]/main:self-auto">Ready</Pill>}
          </span>
          <ChevronDown className="size-4 shrink-0 text-muted-foreground transition-transform group-data-[panel-open]:rotate-180" aria-hidden />
        </CollapsibleTrigger>
        {(t.problem || nobody) && (
          <div className="space-y-1 pb-3 pl-5 pr-5 text-xs @min-[40rem]/main:pl-[4.5rem]">
            {t.problem && <p className="break-words text-destructive">{t.problem}</p>}
            {nobody && <button type="button" className={LINK_ROW} data-choose={t.id} onClick={onWho}>Choose who may use it</button>}
          </div>
        )}
        <CollapsibleContent className="space-y-2 pb-4 pl-5 pr-5 text-xs text-muted-foreground @min-[40rem]/main:pl-[4.5rem]">
          <p>{remote ? "A service on the internet" : "A program on this computer"}, known to agents as <span className="font-mono text-foreground">{t.id}</span></p>
          <p className="break-all font-mono text-foreground">{what}</p>
          {env.length > 0 && (
            <div className="flex flex-wrap gap-1">
              {env.map(([k, v]) => <span key={k} className="max-w-full truncate rounded bg-muted px-1.5 py-0.5 font-mono text-[11px]">{k}={v}</span>)}
            </div>
          )}
          {remote ? <><RemoteNote />{t.sign_in || signInWanted(t) ? <SignInLine t={t} onSignIn={onSignIn} onKey={onKey} /> : <KeyLine t={t} onKey={onKey} onSignIn={onSignIn} />}<ServiceTools t={t} /></> : <ProgramNote />}
        </CollapsibleContent>
      </Collapsible>
      <div className="absolute right-3 top-3">
        <RowMenu label={`More for the tool ${toolName(t)}`} actions={[
          { label: "Who may use it", icon: Users, run: onWho, id: `tool-who-${t.id}` },
          { label: "Edit", icon: Pencil, run: onEdit, id: `tool-edit-${t.id}` },
          ...(remote ? [{ label: t.key?.set ? "Change its key" : "Give it a key", icon: KeyRound, run: onKey, id: `tool-key-${t.id}` }] : []),
          ...(remote ? [{ label: t.sign_in ? "Sign in again" : "Sign in", icon: LogIn, run: onSignIn, id: `tool-sign-in-${t.id}` }] : []),
          ...(t.sign_in ? [{ label: "Sign out", icon: LogOut, run: onSignOut, danger: true, id: `tool-sign-out-${t.id}` }] : []),
          ...(t.key?.set ? [{ label: "Remove key", icon: ShieldOff, run: onTakeKey, danger: true, id: `tool-key-remove-${t.id}` }] : []),
          { label: "Remove", icon: Trash2, run: onRemove, danger: true, id: `tool-remove-${t.id}` },
        ]} />
      </div>
    </li>
  );
}

function RemoteNote() {
  return (
    <p data-remote-note className="text-pretty text-xs text-muted-foreground">
      Every kind of agent can use it: Workroom calls it for them and hands them the answer.
    </p>
  );
}

function ProgramNote() {
  return (
    <div className="text-xs text-muted-foreground">
      <p className="text-pretty">It runs shut in with the agent, and reaches no place on the internet by itself. If it needs one, list that place for commands and tool programs.</p>
      <SettingLinks to={COMMAND_PLACES} />
    </div>
  );
}

// ------------------------------------------------------------------ who may use it

type Who = { every: boolean; picked: string[] };
const keyOf = (a: { org: string; id: string }) => `${a.org}/${a.id}`;
const whoStart = (t: Tool | null): Who => ({ every: t?.every ?? false, picked: (t?.agents ?? []).map(keyOf) });
/** As the server takes it. For every agent, the picked ones are left as they are, for when it is taken back. */
const whoBody = (w: Who) => (w.every ? { every: true } : { agents: w.picked.map((k) => ({ org: k.slice(0, k.indexOf("/")), id: k.slice(k.indexOf("/") + 1) })) });

// How many agents the list shows whole before it scrolls.
const SHOWN = 5;

// The agents of the shown organizations to pick from. Those picked in another one stay picked, and are said by number.
function WhoPicker({ who, scope, elsewhere = 0, within, onChange }: { who: Who; scope: Scope; elsewhere?: number; within?: string[]; onChange: (w: Who) => void }) {
  const { go } = useNav();
  const names = useOrgNames();
  const orgs = (useOrgs().data?.orgs ?? []).filter((o) => scope.shows(o.id) && (!within || within.includes(o.id)));
  const agents = useAgentsOf(orgs.map((o) => o.id), { staleTime: 10_000 }).filter((a) => a.name);
  const nobody = !who.every && who.picked.length + elsewhere === 0;
  return (
    <div className="grid gap-2" id="tool-who">
      <span className="text-sm font-semibold">Who may use it</span>
      <Segmented name="tool-who" label="Who may use it" value={who.every ? "every" : "picked"} onChange={(v) => onChange({ ...who, every: v === "every" })}
        options={[{ value: "picked", label: "The agents I pick" }, { value: "every", label: "Every agent" }]} />
      {who.every ? <p className="text-pretty text-xs text-muted-foreground">{within ? `Every task and quick chat of ${names(within)} gets it.` : "Every task gets it, in any project, and every quick chat."} A step that only reads the work does not.</p>
        : agents.length === 0 ? (
          <p className="text-pretty text-xs text-muted-foreground">You have no agents of your own yet. <button type="button" className={LINK} onClick={() => go("agents")}>Make one</button>, or give it to every agent.</p>
        ) : (
          <>
          {/* Cut through a row, not between two: a list that goes on looks like one. */}
          {agents.length > SHOWN && <p id="tool-who-more" className="text-xs text-muted-foreground">{agents.length} agents. Scroll the list to see them all.</p>}
          <ul className="max-h-[16.75rem] divide-y overflow-y-auto rounded-xl border">
            {agents.map((a) => {
              const k = keyOf(a), id = `tool-who-${a.org}-${a.id}`;
              return (
                <li key={k} data-agent={k} className="flex min-h-12 items-center gap-3 px-3 py-1.5">
                  <AgentAvatar name={a.name} className="size-7 text-[10px]" />
                  <label htmlFor={id} className="min-w-0 flex-1 cursor-pointer truncate text-sm">{a.name}
                    {orgs.length > 1 && <span className="text-muted-foreground"> · {orgs.find((o) => o.id === a.org)?.name ?? a.org}</span>}</label>
                  <Switch id={id} aria-label={`${a.name} may use it`} checked={who.picked.includes(k)}
                    onCheckedChange={(on: boolean) => onChange({ ...who, picked: on ? [...who.picked, k] : who.picked.filter((x) => x !== k) })} />
                </li>
              );
            })}
          </ul>
          </>
        )}
      {!who.every && elsewhere > 0 && <p id="tool-who-elsewhere" className="text-xs text-muted-foreground">{`${elsewhere} ${elsewhere === 1 ? "agent" : "agents"} in other organizations ${elsewhere === 1 ? "has" : "have"} it too, and ${elsewhere === 1 ? "keeps" : "keep"} it.`}</p>}
      {nobody && <p id="tool-nobody" className="text-xs font-medium text-wb-s-amber">Nobody may use it until you pick an agent, or every agent.</p>}
    </div>
  );
}

function WhoDialog({ tool, scope, onClose }: { tool: Tool; scope: Scope; onClose: () => void }) {
  const [who, setWho] = useState<Who>(() => whoStart(tool));
  const [busy, setBusy] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);
  const [consent, setConsent] = useState(false);
  const save = async () => {
    setBusy(true); setRefused(null);
    const { r, error } = await send<Saved>(scope.every ? at(EVERY, `${mcpPath(tool.id)}/users`) : `${mcpPath(tool.id)}/users`, whoBody(who), KEYS);
    setBusy(false);
    if (!r) { setRefused(error); return; }
    if (r.consent_needed) setConsent(true); else onClose();
  };
  if (consent) return <ReadAgain onClose={onClose} />;
  return (
    <FormDialog id="tool-who-form" open onOpenChange={(o) => !o && onClose()} busy={busy} onSubmit={() => void save()} submit="Save"
      title={`Who may use ${toolName(tool)}?`} description="Taking it back holds from a task’s next turn. Giving it to more agents asks “Before you start” again.">
      <WhoPicker who={who} scope={scope} elsewhere={tool.elsewhere} within={tool.key || tool.sign_in ? tool.orgs : undefined} onChange={setWho} />
      <Refusal text={refused} />
    </FormDialog>
  );
}

function ReadAgain({ onClose }: { onClose: () => void }) {
  return (
    <FormDialog id="tool-form" open onOpenChange={(o) => !o && onClose()} title="Saved. Read “Before you start” again" submit="Read it now" cancel="Later"
      onSubmit={() => { onClose(); void loadConsent(); }}
      description="“Before you start” names every tool and who may use it, so it asks you again before the next agent starts. Nothing runs until you accept it.">
      <p className="text-sm text-muted-foreground">You can also read it later: the page says so at the top until you do.</p>
    </FormDialog>
  );
}

// ------------------------------------------------------------------ adding and changing one

type TForm = { name: string; id: string; kind: "stdio" | "http"; command: string; args: string; env: string; url: string };
const formOf = (t: Tool | null, known?: KnownService): TForm => (t
  ? { name: t.name ?? "", id: t.id, kind: t.kind, command: t.command ?? "", args: (t.args ?? []).join("\n"), env: Object.entries(t.env ?? {}).map(([k, v]) => `${k}=${v}`).join("\n"), url: t.url ?? "" }
  : { name: known?.name ?? "", id: "", kind: "http", command: "", args: "", env: "", url: known?.url ?? "" });
// Arguments are each line as written: a space or an empty line is part of what the program is given.
const argsOf = (text: string) => (text === "" ? [] : text.split("\n"));
// Variables are NAME=value lines; a blank line between them is none, and a value keeps its spaces.
const envLines = (text: string) => text.split("\n").filter((l) => l.trim() !== "");
const envOf = (text: string) => Object.fromEntries(envLines(text).map((l) => [l.slice(0, l.indexOf("=")), l.slice(l.indexOf("=") + 1)]));

function KnownSaid({ s }: { s: KnownService }) {
  return <>With it, your agents can {s.can.charAt(0).toLowerCase() + s.can.slice(1)}. <a href={s.page} target="_blank" rel="noopener noreferrer" className={LINK}>Its own help page</a></>;
}

/** `known`: the service of the short list that is added, which fills in what is known of it. */
export function ToolDialog({ tool, known, scope, onClose }: { tool: Tool | null; known?: KnownService; scope: Scope; onClose: () => void }) {
  const editing = tool !== null;
  const start = useMemo(() => formOf(tool, known), [tool, known]);
  const [f, setF] = useState<TForm>(start);
  const [who, setWho] = useState<Who>(() => whoStart(null));
  const [k, setK] = useKeyForm(null);
  // The tool that was added, whose key was not taken: only that is left to do.
  const [keyless, setKeyless] = useState<{ tool: Tool; refused: string | null } | null>(null);
  // The listed service that was added and wants a sign-in: that comes next.
  const [signing, setSigning] = useState<Tool | null>(null);
  const [more, setMore] = useState(editing && (!!start.args || !!start.env));
  const [tried, setTried] = useState(false);
  const [busy, setBusy] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);
  const [consent, setConsent] = useState(false);
  const set = <K extends keyof TForm>(k: K, v: TForm[K]) => setF((s) => ({ ...s, [k]: v }));
  // At another address than the listed one it is another service, of which nothing is known.
  const listed = known && f.url.trim() === known.url ? known : undefined;
  const badEnv = envLines(f.env).find((l) => !/^[A-Za-z_][A-Za-z0-9_]*=/.test(l));
  const program = f.kind === "stdio";
  const missing = {
    name: tried && !editing && !f.name.trim() ? NAME_FIRST : null,
    command: tried && program && !f.command.trim() ? "Say which program: its full path, or its name when agents can find it." : null,
    url: tried && !program && !f.url.trim() ? "Give the service’s address, such as https://mcp.example.com/mcp." : null,
    orgs: tried && !program && !editing && k.key.trim() ? orgsMissing(k) : null,
    env: program && badEnv ? `Each line is NAME=value (not: ${badEnv}).` : null,
  };
  const save = async () => {
    setTried(true); setRefused(null);
    if ((!editing && !f.name.trim()) || (program ? !f.command.trim() : !f.url.trim())) return;
    if (program && badEnv) { setMore(true); return; }
    const withKey = !program && !editing && !!k.key.trim();
    if (withKey && orgsMissing(k)) return;
    setBusy(true);
    const body: Record<string, unknown> = { name: f.name.trim(), ...(program ? { command: f.command.trim(), args: argsOf(f.args), env: envOf(f.env) } : { url: f.url.trim() }) };
    // An edit sends only what was changed, as the other forms do: a field left alone is kept by the server as it is in
    // the file, not as this form wrote it back.
    if (editing) {
      const was: Record<string, boolean> = { name: f.name.trim() === start.name.trim(), command: f.command.trim() === start.command.trim() && f.kind === start.kind,
        args: f.args === start.args, env: f.env === start.env, url: f.url.trim() === start.url.trim() && f.kind === start.kind };
      for (const k of Object.keys(body)) if (was[k]) delete body[k];
      if (!Object.keys(body).length) { setBusy(false); onClose(); return; }
    }
    const { r, error } = editing
      ? await send<Saved>(mcpPath(tool.id), body, KEYS)
      : await send<Saved>("/api/mcp", { ...(f.id.trim() ? { id: f.id.trim() } : {}), ...body, users: whoBody(who) }, KEYS);
    if (!r) { setBusy(false); setRefused(error); return; }
    if (withKey && r.tool) {
      const given = await giveKey(r.tool.id, k);
      setBusy(false);
      if (given.r) setConsent(true);
      else setKeyless({ tool: { name: f.name.trim(), ...r.tool } as Tool, refused: `The tool is added, but its key was not kept: ${given.error}` });
      return;
    }
    setBusy(false);
    // A service is asked at once what it offers: the row shows it, or what it wants first, or why there was no answer.
    if (!program && r.tool) void lookAt(r.tool.id);
    if (!editing && listed?.needs === "sign-in" && r.tool) { setSigning({ name: f.name.trim(), ...r.tool } as Tool); return; }
    if (r.consent_needed) setConsent(true); else onClose();
  };
  if (consent) return <ReadAgain onClose={onClose} />;
  if (signing) return <SignInThenRead tool={signing} onClose={onClose} />;
  if (keyless) return <KeyThenRead tool={keyless.tool} start={k} refused={keyless.refused} onClose={onClose} />;
  return (
    <FormDialog id="tool-form" open onOpenChange={(o) => !o && onClose()} busy={busy} onSubmit={() => void save()} wide
      title={editing ? `Edit ${toolName(tool)}` : known ? `Add ${known.name}` : "Add a tool"} submit={editing ? "Save" : listed?.needs === "sign-in" ? "Add and sign in" : "Add tool"}
      description={editing ? undefined : known ? <KnownSaid s={known} /> : "A tool lets agents use something outside Workroom, such as your documents or a tracker. Whoever makes it says how to add it: an address, or a program to run."}>
      <Field label="Name" error={missing.name} hint={known ? "What you call it." : "What you call it, such as Company documents."}>
        {(p) => <TextInput {...p} name="name" autoComplete="off" maxLength={60} value={f.name} onChange={(e) => set("name", e.target.value)} />}
      </Field>
      {!known && <div className="grid gap-1.5">
        <span className="text-sm font-semibold">Where it runs</span>
        <Segmented name="tool-kind" label="Where it runs" value={f.kind} onChange={(v) => set("kind", v)}
          options={[{ value: "http", label: "On the internet" }, { value: "stdio", label: "On this computer" }]} />
      </div>}
      {program ? (
        <div className="grid gap-2">
          <Field label="Program" error={missing.command} hint="Where it is on this computer, or just its name when agents can find it.">
            {(p) => <TextInput {...p} name="command" mono autoComplete="off" spellCheck={false} placeholder="/opt/mcp/docs-server" value={f.command} onChange={(e) => set("command", e.target.value)} />}
          </Field>
          <ProgramNote />
          <p id="tool-no-key" className="text-pretty text-xs text-muted-foreground">A program that needs a key or a password does not work yet. Don’t type one in here: it would be refused.</p>
        </div>
      ) : (
        <div className="grid gap-2">
          <Field label="Address" error={missing.url} hint={known ? "From the service’s own help page." : "The service’s help pages give it: look for “MCP server”. It starts with https://."}>
            {(p) => <TextInput {...p} name="url" mono autoComplete="off" spellCheck={false} placeholder="https://mcp.example.com/mcp" value={f.url} onChange={(e) => set("url", e.target.value)} />}
          </Field>
          <RemoteNote />
        </div>
      )}
      {!program && !editing && listed?.needs !== "nothing" && listed?.needs !== "sign-in" && <KeyFields f={k} set={setK} optional wanted={!!listed} orgsError={missing.orgs}
        hint={listed ? `${listed.how} Paste it here, or give it later. Workroom keeps it away from every agent.` : "Only if the service wants one: it gives you one, often under Settings or API. Workroom keeps it away from every agent. If it wants you to sign in on its own page instead, leave this empty: once it is added, its row has a button for that."} />}
      {!program && !editing && listed?.needs === "sign-in" && <p id="tool-sign-in-next" className="text-pretty text-sm text-muted-foreground">Next, you sign in on the service’s own page. {listed.how}</p>}
      {!program && editing && tool.sign_in && <p id="tool-sign-in-moves" className="text-pretty text-xs text-muted-foreground">Your sign-in is for this address alone: at another one, you sign in again.</p>}
      {!program && editing && tool.key && <p id="tool-key-moves" className="text-pretty text-xs text-muted-foreground">Its key is for this address alone: at another one, you give it one again.</p>}
      {!editing && <WhoPicker who={who} scope={scope} within={!program && k.key.trim() ? k.orgs : undefined} onChange={setWho} />}
      {(program || !editing) && (
        <Collapsible open={more} onOpenChange={setMore}>
          <CollapsibleTrigger id="tool-more" className="group flex min-h-10 items-center gap-1.5 rounded text-sm font-medium focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
            More <ChevronDown className="size-4 text-muted-foreground transition-transform group-data-[panel-open]:rotate-180" aria-hidden />
          </CollapsibleTrigger>
          <CollapsibleContent className="grid gap-4 pt-2">
            {!editing && (
              <Field label="Id" optional hint="The short name agents and files know it by, as docs. Left empty, it is made from the name.">
                {(p) => <TextInput {...p} name="id" mono autoComplete="off" spellCheck={false} value={f.id} onChange={(e) => set("id", e.target.value)} />}
              </Field>
            )}
            {program && (
              <div className="grid gap-4 sm:grid-cols-2">
                <Field label="Arguments" optional hint="One per line, as written: spaces and empty lines count.">
                  {(p) => <Textarea {...p} name="args" rows={3} spellCheck={false} className="font-mono text-sm" placeholder={"--root\n/srv/docs"} value={f.args} onChange={(e) => set("args", e.target.value)} />}
                </Field>
                <Field label="Variables" optional error={missing.env} hint="One NAME=value per line, plain values only.">
                  {(p) => <Textarea {...p} name="env" rows={3} spellCheck={false} className="font-mono text-sm" placeholder="DOCS_LANG=en" value={f.env} onChange={(e) => set("env", e.target.value)} />}
                </Field>
              </div>
            )}
          </CollapsibleContent>
        </Collapsible>
      )}
      <Refusal text={refused} />
    </FormDialog>
  );
}
