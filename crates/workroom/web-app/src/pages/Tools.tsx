import { useState } from "react";
import {
  BookOpen, ChevronDown, CircleAlert, CircleCheck, FileSpreadsheet, FileText, FolderOpen, GraduationCap, History, ListPlus, ListTodo, MessageCircleQuestion, MessagesSquare,
  NotebookPen, Plus, RefreshCw, Search, Wrench, type LucideIcon,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { ErrorState, LoadingRows } from "@/components/workbench";
import { useAbilities, useTools, type Ability } from "@/lib/queries";
import { place, useNav } from "@/lib/route";
import { Page } from "./Page";
import { ListCard, ProblemNote } from "./accounts-shared";
import { AddedTools, LINK, openTool, SettingLinks, ToolDialog } from "./added-tools";
import { KnownServices, type KnownService } from "./known-services";
import { ConsentNote } from "@/components/app/consent";
import { Pill, type Tone } from "@/components/app/pill";
import { ScopeLine, useScope } from "@/components/app/scope";

// Tools: first what every agent can already do with Workroom's own tools (GET /api/abilities: the rows and their words
// are the server's, so they are what agents are given), then the tools a person added (added-tools.tsx, GET /api/mcp), then well-known services to add (known-services.tsx).

const ICONS: Record<string, LucideIcon> = {
  search: Search, page: BookOpen, question: MessageCircleQuestion, messages: MessagesSquare, conversations: History, notes: NotebookPen,
  files: FileText, office: FileSpreadsheet, check: CircleCheck, newest: RefreshCw, suggest: ListPlus, learn: GraduationCap, folder: FolderOpen, coordinate: ListTodo,
};
const TONES: Record<Ability["state"], Tone> = { on: "green", ask: "amber", off: "muted", some: "muted" };

function Abilities() {
  const q = useAbilities({ refetchOnMount: "always" });
  return (
    <ListCard id="abilities" title="Every agent can already">
      {q.isError ? <ErrorState name="abilities" body={(q.error as Error).message} onRetry={() => void q.refetch()} />
        : q.isPending ? <LoadingRows rows={6} label="Loading what agents can do" />
        : <>
          <ul className="grid gap-x-4 gap-y-1 border-t px-2 py-2 @min-[40rem]/main:grid-cols-2 @min-[64rem]/main:grid-cols-3">{q.data.abilities.map((a) => <AbilityRow key={a.id} a={a} />)}</ul>
          <div className="border-t px-5 py-3 text-xs text-muted-foreground">
            <p>This is how this computer is set. A project, an organization or an agent can be set differently.</p>
            {q.data.note && <div id="abilities-note"><p className="mt-1">{q.data.note.text}</p><SettingLinks to={q.data.note.settings} /></div>}
          </div>
        </>}
    </ListCard>
  );
}

// Closed, a row says what it is and how it stands. All else is inside: what it does in full, where agents differ, the
// setting that decides it, and the calls it is made of. An open row grows in its own place, so no other one moves away.
function AbilityRow({ a }: { a: Ability }) {
  const Icon = ICONS[a.id] ?? Wrench;
  return (
    <li data-ability={a.id} data-state={a.state} className="min-w-0">
      <Collapsible className="rounded-xl data-[open]:bg-muted/40">
        <CollapsibleTrigger className="group flex w-full items-start gap-3 rounded-xl px-3 py-2.5 text-left hover:bg-accent/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring">
          <span className="grid size-10 shrink-0 place-items-center rounded-xl bg-primary/10 text-primary"><Icon className="size-4" /></span>
          <span className="min-w-0 flex-1">
            <span className="block text-sm font-semibold">{a.name}</span>
            <span className="block text-pretty text-xs text-muted-foreground">{a.short}</span>
            <Pill tone={TONES[a.state]} className="mt-1">{a.said}</Pill>
          </span>
          <ChevronDown className="mt-3 size-4 shrink-0 text-muted-foreground transition-transform group-data-[panel-open]:rotate-180" aria-hidden />
        </CollapsibleTrigger>
        <CollapsibleContent className="space-y-2 pb-3 pl-[4rem] pr-3 text-xs">
          <p className="text-pretty text-sm">{a.about}</p>
          {a.differs && <p className="text-pretty text-muted-foreground">{a.differs}</p>}
          <div className="text-muted-foreground">
            <p>The calls it is made of:</p>
            <ul className="mt-1 space-y-1">
              {a.calls.map((c) => <li key={c.name} className="flex flex-wrap gap-x-2"><span>{c.words}</span><span className="font-mono">{c.name}</span></li>)}
            </ul>
          </div>
          {a.settings.length > 0 && <div className="flex flex-wrap gap-x-4"><SettingLinks to={a.settings} /></div>}
        </CollapsibleContent>
      </Collapsible>
    </li>
  );
}

export default function ToolsPage() {
  const { go } = useNav();
  const scope = useScope();
  const q = useTools({ refetchOnMount: "always" }, scope.every);
  const [adding, setAdding] = useState<KnownService | true | null>(null);
  const problems = q.data?.problems ?? [];
  const unnamed = q.data?.problems_elsewhere ?? 0;
  // A tool that only agents of other organizations have is theirs: here it is counted, not named (`elsewhere`).
  const tools = q.data?.tools ?? [];
  return (
    <Page
      title="Tools"
      purpose="What your agents can do besides working on files, and the tools you added for them."
      actions={<Button id="tool-add" className="wb-glow wb-press h-10 rounded-full px-5" onClick={() => setAdding(true)}><Plus className="size-4" /> Add a tool</Button>}
    >
      <ConsentNote needed={q.data?.consent_needed} />
      <ProblemNote problem={q.data?.problem} />
      {problems.length + unnamed > 0 && (
        <div role="alert" className="rounded-2xl bg-wb-s-red/10 px-4 py-3 text-sm">
          <p className="flex items-center gap-2 font-semibold"><CircleAlert className="size-4 text-wb-s-red" /> An agent names a tool this machine does not have, so that agent is not used</p>
          <ul className="mt-1.5 space-y-1 pl-6 text-muted-foreground">
            {problems.map((p) => <li key={p.file} className="break-words"><button type="button" className={`${LINK} font-mono`} onClick={() => go(place("agents", [p.org, p.agent]))}>{p.org}/{p.agent}</button>: {p.problem}</li>)}
            {unnamed > 0 && <li>{unnamed} in other organizations.</li>}
          </ul>
        </div>
      )}
      <Abilities />
      {q.data && <ScopeLine id="tools-scope" scope={scope} more={scope.all ? undefined : q.data.elsewhere ?? 0} />}
      <AddedTools q={q} tools={tools} scope={scope} />
      {q.data && <KnownServices tools={tools} onPick={setAdding} onOpen={openTool} />}
      {adding && <ToolDialog tool={null} known={adding === true ? undefined : adding} scope={scope} onClose={() => setAdding(null)} />}
    </Page>
  );
}
