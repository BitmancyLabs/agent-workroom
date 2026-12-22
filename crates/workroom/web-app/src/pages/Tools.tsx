import { useMemo, useState } from "react";
import {
  BookOpen, ChevronDown, CircleAlert, CircleCheck, FileText, FolderOpen, Globe, History, ListPlus, ListTodo, MessageCircleQuestion, MessagesSquare,
  NotebookPen, Pencil, Plus, RefreshCw, Search, Terminal, Trash2, Wrench, type LucideIcon,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { Textarea } from "@/components/ui/textarea";
import { AgentAvatar, ErrorState, LoadingRows, useConfirm } from "@/components/workbench";
import { loadConsent } from "@/lib/consent";
import { openSettings } from "@/lib/openSettings";
import { useAbilities, useTools, type Ability, type LedTo, type Tool } from "@/lib/queries";
import { go, place } from "@/lib/route";
import { Page } from "./Page";
import { ListCard, ProblemNote, RowMenu } from "./accounts-shared";
import { ConsentNote } from "@/components/app/consent";
import { Pill, type Tone } from "@/components/app/pill";
import { Field, FormDialog, Refusal, Segmented, TextInput } from "@/components/app/form";
import { send } from "@/lib/api";

// Tools: first what every agent can already do with Workroom's own tools (GET /api/abilities: the rows and their words
// are the server's, so they are what agents are given), then the MCP servers a person added (GET /api/mcp). A named
// agent uses those switched on for it on its page; a task is given exactly those. A tool has no place for a key, and a
// value that looks like one is refused by the server.

const KEYS = [["mcp"]];
const LINK = "rounded text-left font-medium text-primary underline-offset-2 hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring";
// A link that stands on a line of its own is as tall as a finger needs.
const LINK_ROW = `${LINK} inline-flex min-h-10 items-center text-xs`;

const ICONS: Record<string, LucideIcon> = {
  search: Search, page: BookOpen, question: MessageCircleQuestion, messages: MessagesSquare, conversations: History, notes: NotebookPen,
  files: FileText, check: CircleCheck, newest: RefreshCw, suggest: ListPlus, folder: FolderOpen, coordinate: ListTodo,
};
const TONES: Record<Ability["state"], Tone> = { on: "green", ask: "amber", off: "muted", some: "muted" };

const SettingLinks = ({ to }: { to: LedTo[] }) => <>{to.map((s) => (
  <button key={s.key} type="button" data-setting={s.key} className={LINK_ROW} onClick={() => void openSettings(s.section, s.key)}>Setting: {s.label}</button>
))}</>;

function Abilities() {
  const q = useAbilities({ refetchOnMount: "always" });
  return (
    <ListCard id="abilities" title="Every agent can already">
      {q.isError ? <ErrorState name="abilities" body={(q.error as Error).message} onRetry={() => void q.refetch()} />
        : q.isPending ? <LoadingRows rows={6} label="Loading what agents can do" />
        : <>
          <ul className="divide-y border-t">{q.data.abilities.map((a) => <AbilityRow key={a.id} a={a} />)}</ul>
          <div className="border-t px-5 py-3 text-xs text-muted-foreground">
            <p>This is how this computer is set. A project, an organization or an agent can be set differently.</p>
            {q.data.note && <div id="abilities-note"><p className="mt-1">{q.data.note.text}</p><SettingLinks to={q.data.note.settings} /></div>}
          </div>
        </>}
    </ListCard>
  );
}

function AbilityRow({ a }: { a: Ability }) {
  const Icon = ICONS[a.id] ?? Wrench;
  return (
    <li data-ability={a.id} data-state={a.state}>
      <Collapsible>
        <CollapsibleTrigger className="group flex w-full items-start gap-3 px-5 pb-2 pt-3 text-left hover:bg-accent/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring">
          <span className="grid size-10 shrink-0 place-items-center rounded-xl bg-primary/10 text-primary"><Icon className="size-4" /></span>
          <span className="flex min-w-0 flex-1 flex-col gap-1 @min-[48rem]/main:flex-row @min-[48rem]/main:items-start @min-[48rem]/main:gap-4">
            <span className="min-w-0 flex-1">
              <span className="block text-sm font-semibold">{a.name}</span>
              <span className="block text-pretty text-sm text-muted-foreground">{a.about}</span>
            </span>
            <Pill tone={TONES[a.state]} className="self-start">{a.said}</Pill>
          </span>
          <ChevronDown className="mt-1 size-4 shrink-0 text-muted-foreground transition-transform group-data-[panel-open]:rotate-180" aria-hidden />
        </CollapsibleTrigger>
        <CollapsibleContent className="pb-2 pl-[4.5rem] pr-5">
          <p className="text-xs text-muted-foreground">The calls it is made of:</p>
          <ul className="mt-1 space-y-1 text-sm">
            {a.calls.map((c) => <li key={c.name} className="flex flex-wrap gap-x-2"><span>{c.words}</span><span className="font-mono text-xs leading-5 text-muted-foreground">{c.name}</span></li>)}
          </ul>
        </CollapsibleContent>
      </Collapsible>
      <div className="flex flex-wrap items-center gap-x-4 pb-2 pl-[4.5rem] pr-5">
        {a.differs && <p className="w-full text-pretty text-xs text-muted-foreground">{a.differs}</p>}
        <SettingLinks to={a.settings} />
      </div>
    </li>
  );
}

export default function ToolsPage() {
  const q = useTools({ refetchOnMount: "always" });
  const [editing, setEditing] = useState<{ tool: Tool | null } | null>(null);
  const [dialog, confirm] = useConfirm();
  const tools = q.data?.tools ?? [];
  const remove = async (t: Tool) => {
    const yes = await confirm({
      name: "tool-remove", danger: true, yes: "Remove tool", title: `Remove the tool ${t.id}?`,
      body: t.agents.length
        ? `${t.agents.map((a) => a.name).join(", ")} still ${t.agents.length === 1 ? "uses" : "use"} it, so Workroom will refuse: switch it off on ${t.agents.length === 1 ? "that agent’s page" : "those agents’ pages"} first.`
        : "It is taken out of the settings file. No named agent uses it.",
    });
    if (yes) await send(`/api/mcp/${encodeURIComponent(t.id)}/remove`, {}, KEYS);
  };
  return (
    <Page
      title="Tools"
      purpose="What your agents can do besides working on files, and the tools you added for them."
    >
      <ConsentNote needed={q.data?.consent_needed} />
      <ProblemNote problem={q.data?.problem} />
      {(q.data?.problems ?? []).length > 0 && (
        <div role="alert" className="rounded-2xl bg-wb-s-red/10 px-4 py-3 text-sm">
          <p className="flex items-center gap-2 font-semibold"><CircleAlert className="size-4 text-wb-s-red" /> An agent names a tool this machine does not have, so that agent is not used</p>
          <ul className="mt-1.5 space-y-1 pl-6 text-muted-foreground">
            {q.data!.problems.map((p) => <li key={p.file} className="break-words"><button type="button" className={`${LINK} font-mono`} onClick={() => go(place("agents", [p.org, p.agent]))}>{p.org}/{p.agent}</button>: {p.problem}</li>)}
          </ul>
        </div>
      )}
      <Abilities />
      <ListCard id="tool-list" title="Added by you" count={tools.length || undefined}
        actions={<Button id="tool-add" className="wb-glow wb-press h-10 rounded-full px-5" onClick={() => setEditing({ tool: null })}><Plus className="size-4" /> Add tool</Button>}>
        <p className="max-w-prose text-pretty px-5 pb-4 text-sm text-muted-foreground">
          A tool you add lets agents reach something else, such as your documents or a tracker (an MCP server). Which agents may use it is set on each{" "}
          <button type="button" id="tools-agents" className={LINK} onClick={() => go("agents")}>agent’s page</button>.
        </p>
        {q.isError ? <ErrorState name="tools" body={(q.error as Error).message} onRetry={() => void q.refetch()} />
          : q.isPending ? <LoadingRows rows={1} label="Loading tools" />
          : tools.length === 0 ? <p id="tools-none" className="border-t px-5 py-4 text-sm">You have added none.</p> : (
            <>
            <div className="hidden grid-cols-[minmax(0,1fr)_9rem_minmax(0,13rem)_2.5rem] gap-4 border-b px-5 pb-2 text-xs font-medium uppercase tracking-wide text-muted-foreground @min-[48rem]/main:grid">
              <span>Tool</span><span>State</span><span>Agents that may use it</span><span className="sr-only">Actions</span>
            </div>
            <ul className="divide-y">
              {tools.map((t) => <ToolRow key={t.id} t={t} onEdit={() => setEditing({ tool: t })} onRemove={() => void remove(t)} />)}
            </ul>
            <p className="border-t px-5 py-3 text-xs text-muted-foreground">
              A tool that is a program runs inside the agent’s sandbox; a remote one adds its address to the network of the tasks whose agent uses it. Every call goes by your rule for other tools, which asks you first unless you changed it.
            </p>
            </>
          )}
      </ListCard>
      {editing && <ToolDialog tool={editing.tool} onClose={() => setEditing(null)} />}
      {dialog}
    </Page>
  );
}

function ToolRow({ t, onEdit, onRemove }: { t: Tool; onEdit: () => void; onRemove: () => void }) {
  const Icon = t.kind === "http" ? Globe : Terminal;
  const what = t.kind === "http" ? t.url ?? "" : [t.command, ...(t.args ?? []).map((a) => (/\s/.test(a) ? JSON.stringify(a) : a))].join(" ");
  const env = Object.entries(t.env ?? {});
  return (
    <li data-tool={t.id} className="relative grid grid-cols-1 gap-3 px-5 py-4 @min-[48rem]/main:grid-cols-[minmax(0,1fr)_9rem_minmax(0,13rem)_2.5rem] @min-[48rem]/main:items-center @min-[48rem]/main:gap-4">
      <div className="flex min-w-0 items-start gap-3 pr-10 @min-[48rem]/main:pr-0">
        <span className="grid size-10 shrink-0 place-items-center rounded-xl bg-primary/10 text-primary"><Icon className="size-4" /></span>
        <div className="min-w-0">
          <div className="flex items-center gap-2">
            <span className="truncate font-mono text-sm font-semibold">{t.id}</span>
            <span className="text-xs text-muted-foreground">{t.kind === "http" ? "Remote server" : "Program"}</span>
          </div>
          <div className="mt-1 truncate font-mono text-xs text-muted-foreground" title={what}>{what}</div>
          {env.length > 0 && (
            <div className="mt-1.5 flex flex-wrap gap-1">
              {env.map(([k, v]) => <span key={k} className="max-w-full truncate rounded bg-muted px-1.5 py-0.5 font-mono text-[11px] text-muted-foreground">{k}={v}</span>)}
            </div>
          )}
          {t.problem && <p className="mt-1.5 break-words text-xs text-destructive">{t.problem}</p>}
          {!t.problem && t.kind === "http" && t.place && <p className="mt-1 text-xs text-muted-foreground">Adds <span className="font-mono">{t.place}</span> to its tasks’ network.</p>}
        </div>
      </div>
      <div>{t.ok ? <Pill tone="green" icon={CircleCheck} title={t.in_sandbox ? `In the sandbox: ${t.in_sandbox}` : undefined}>Ready</Pill> : <Pill tone="red" icon={CircleAlert}>Not usable</Pill>}</div>
      <div className="min-w-0">
        {t.agents.length === 0 ? <span className="text-xs text-muted-foreground"><span className="font-medium text-foreground @min-[48rem]/main:hidden">Used by: </span>No agent yet. <button type="button" className={LINK} onClick={() => go("agents")}>Choose agents</button></span> : (
          <ul className="flex flex-wrap gap-1.5" aria-label="Agents that may use it">
            {t.agents.map((a) => (
              <li key={`${a.org}/${a.id}`} className="max-w-full">
                <button type="button" title={`Open ${a.name}’s page`} onClick={() => go(place("agents", [a.org, a.id]))}
                  className="flex max-w-full items-center gap-1.5 rounded-full bg-muted py-0.5 pl-0.5 pr-2.5 text-xs hover:bg-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
                  <AgentAvatar name={a.name} className="size-6 text-[10px]" />
                  <span className="truncate">{a.name}{a.org !== "default" && <span className="text-muted-foreground"> · {a.org}</span>}</span>
                </button>
              </li>
            ))}
          </ul>
        )}
      </div>
      <div className="absolute right-3 top-3 @min-[48rem]/main:static">
        <RowMenu label={`More for the tool ${t.id}`} actions={[
          { label: "Edit", icon: Pencil, run: onEdit, id: `tool-edit-${t.id}` },
          { label: "Remove", icon: Trash2, run: onRemove, danger: true, id: `tool-remove-${t.id}` },
        ]} />
      </div>
    </li>
  );
}

type TForm = { id: string; kind: "stdio" | "http"; command: string; args: string; env: string; url: string };
const formOf = (t: Tool | null): TForm => (t
  ? { id: t.id, kind: t.kind, command: t.command ?? "", args: (t.args ?? []).join("\n"), env: Object.entries(t.env ?? {}).map(([k, v]) => `${k}=${v}`).join("\n"), url: t.url ?? "" }
  : { id: "", kind: "stdio", command: "", args: "", env: "", url: "" });
// Arguments are each line as written: a space or an empty line is part of what the program is given.
const argsOf = (text: string) => (text === "" ? [] : text.split("\n"));
// Variables are NAME=value lines; a blank line between them is none, and a value keeps its spaces.
const envLines = (text: string) => text.split("\n").filter((l) => l.trim() !== "");
const envOf = (text: string) => Object.fromEntries(envLines(text).map((l) => [l.slice(0, l.indexOf("=")), l.slice(l.indexOf("=") + 1)]));

function ToolDialog({ tool, onClose }: { tool: Tool | null; onClose: () => void }) {
  const editing = tool !== null;
  const start = useMemo(() => formOf(tool), [tool]);
  const [f, setF] = useState<TForm>(start);
  const [tried, setTried] = useState(false);
  const [busy, setBusy] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);
  const [consent, setConsent] = useState(false);
  const set = <K extends keyof TForm>(k: K, v: TForm[K]) => setF((s) => ({ ...s, [k]: v }));
  const badEnv = envLines(f.env).find((l) => !/^[A-Za-z_][A-Za-z0-9_]*=/.test(l));
  const missing = {
    id: tried && !editing && !f.id.trim() ? "Give it a short id, such as docs." : null,
    command: tried && f.kind === "stdio" && !f.command.trim() ? "Give the program: an absolute path, or a name on the agent’s PATH." : null,
    url: tried && f.kind === "http" && !f.url.trim() ? "Give the server’s address, such as https://mcp.example.com/mcp." : null,
    env: badEnv ? `Each line is NAME=value (not: ${badEnv}).` : null,
  };
  const save = async () => {
    setTried(true); setRefused(null);
    if ((!editing && !f.id.trim()) || (f.kind === "stdio" && !f.command.trim()) || (f.kind === "http" && !f.url.trim()) || badEnv) return;
    setBusy(true);
    const body: Record<string, unknown> = f.kind === "stdio"
      ? { command: f.command.trim(), args: argsOf(f.args), env: envOf(f.env) }
      : { url: f.url.trim() };
    // An edit sends only what was changed, as the other forms do: a field left alone is kept by the server as it is in
    // the file, not as this form wrote it back.
    if (editing) {
      const was: Record<string, boolean> = { command: f.command.trim() === start.command.trim() && f.kind === start.kind, args: f.args === start.args,
        env: f.env === start.env, url: f.url.trim() === start.url.trim() && f.kind === start.kind };
      for (const k of Object.keys(body)) if (was[k]) delete body[k];
      if (!Object.keys(body).length) { setBusy(false); onClose(); return; }
    }
    const { r, error } = editing
      ? await send<{ said?: string; consent_needed?: boolean }>(`/api/mcp/${encodeURIComponent(tool.id)}`, body, KEYS)
      : await send<{ said?: string; consent_needed?: boolean }>("/api/mcp", { id: f.id.trim(), ...body }, KEYS);
    setBusy(false);
    if (!r) { setRefused(error); return; }
    if (r.consent_needed) setConsent(true); else onClose();
  };
  if (consent) {
    return (
      <FormDialog id="tool-form" open onOpenChange={(o) => !o && onClose()} title="Saved. Read “Before you start” again" submit="Read it now" cancel="Later"
        onSubmit={() => { onClose(); void loadConsent(); }}
        description="“Before you start” names every tool an agent may use, so it asks you again before the next agent starts. Nothing runs until you accept it.">
        <p className="text-sm text-muted-foreground">You can also read it later: the page says so at the top until you do.</p>
      </FormDialog>
    );
  }
  return (
    <FormDialog id="tool-form" open onOpenChange={(o) => !o && onClose()} busy={busy} onSubmit={() => void save()} wide
      title={editing ? `Edit the tool ${tool.id}` : "Add tool"} submit={editing ? "Save" : "Add tool"}
      description="No key, token or password goes here: there is no place for one, and a value that looks like one is refused. Saving asks “Before you start” again.">
      {!editing && (
        <Field label="Id" error={missing.id} hint="Lower-case letters, digits and dashes. It is switched on by this name on an agent’s page.">
          {(p) => <TextInput {...p} name="id" mono autoComplete="off" spellCheck={false} placeholder="docs" value={f.id} onChange={(e) => set("id", e.target.value)} />}
        </Field>
      )}
      <div className="grid gap-1.5">
        <span className="text-sm font-semibold">What it is</span>
        <Segmented name="tool-kind" label="What it is" value={f.kind} onChange={(v) => set("kind", v)}
          options={[{ value: "stdio", label: "A program" }, { value: "http", label: "A remote server" }]} />
      </div>
      {f.kind === "stdio" ? (
        <>
          <Field label="Program" error={missing.command} hint="An absolute path on this machine, or the bare name of a program on the agent’s PATH.">
            {(p) => <TextInput {...p} name="command" mono autoComplete="off" spellCheck={false} placeholder="/opt/mcp/docs-server" value={f.command} onChange={(e) => set("command", e.target.value)} />}
          </Field>
          <div className="grid gap-4 sm:grid-cols-2">
            <Field label="Arguments" optional hint="One per line, as written: spaces and empty lines count.">
              {(p) => <Textarea {...p} name="args" rows={3} spellCheck={false} className="font-mono text-sm" placeholder={"--root\n/srv/docs"} value={f.args} onChange={(e) => set("args", e.target.value)} />}
            </Field>
            <Field label="Variables" optional error={missing.env} hint="One NAME=value per line, plain values only.">
              {(p) => <Textarea {...p} name="env" rows={3} spellCheck={false} className="font-mono text-sm" placeholder="DOCS_LANG=en" value={f.env} onChange={(e) => set("env", e.target.value)} />}
            </Field>
          </div>
        </>
      ) : (
        <Field label="Address" error={missing.url} hint="https://HOST[:PORT][/PATH]. Its host joins the network of the tasks whose agent uses it, and no other.">
          {(p) => <TextInput {...p} name="url" mono autoComplete="off" spellCheck={false} placeholder="https://mcp.example.com/mcp" value={f.url} onChange={(e) => set("url", e.target.value)} />}
        </Field>
      )}
      <Refusal text={refused} />
    </FormDialog>
  );
}
