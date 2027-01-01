import { writtenOut } from "../lib/unseen";
import { useEffect, useMemo, useState } from "react";
import { useQuery, type UseQueryResult } from "@tanstack/react-query";
import {
  AlarmClock, AlertTriangle, ChevronRight, CircleAlert, CircleCheck, Clock, Hand, KeyRound, Pencil, Play, Plus,
  Settings as SettingsIcon, ShieldAlert, Trash2, Webhook, Workflow as WorkflowIcon,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { EmptyState, ErrorState, LoadingRows, Picker, useConfirm, type PickOption } from "@/components/workbench";
import { act, api, at, EVERY, send } from "@/lib/api";
import { queryClient } from "@/lib/query";
import { orgName as nameOfOrg, useHere } from "@/lib/here";
import { ScopeLine, useScope } from "@/components/app/scope";
import { setOrg, useOrg } from "@/lib/org";
import { go as goThere, useNav, useRoute } from "@/lib/route";
import { cn } from "@/lib/utils";
import { getsWords, intakeReplaceAsk, useNewTasksGet, useWorkflowsFor, useWorkflowsLive, workflowPlace } from "@/lib/workflows";
import { toast } from "@/lib/toast";
import { openSettings } from "@/lib/openSettings";
import { Page } from "./Page";
import { ListCard, RowMenu } from "./accounts-shared";
import { dateTime, rel, useNow } from "@/lib/time";
import { whole } from "@/lib/figures";
import { Pill } from "@/components/app/pill";
import { CopyText } from "@/components/app/copy";
import { FoldOut } from "@/components/app/fold-out";
import { ChangeThere, type Change } from "@/components/app/change-there";
import { ForOthers } from "@/components/app/who-can-use";
import { Field, FormDialog, Refusal, TextInput } from "@/components/app/form";
import {
  heldOf, hookOrg, letGoAsk, projectName, projectsOf, removeAsk, replaceKeyAsk, runAsk,
  type Held, type Hook, type Hooks, type Last, type Project, type Schedule, type Schedules,
} from "./triggerRules";

// Schedules and webhooks: what makes an item with nobody at the page (GET /api/schedules, GET /api/hooks). A schedule
// is written in a workflow file and only shown here, with "Run now"; whether any fires is a setting of the machine.
// A webhook is made, changed, given a key and removed here; its key is shown once, in a dialog, and nowhere after.
// Items a hook made that wait to be let go are listed from /api/state, with "Let go".

const enc = encodeURIComponent;
const KEYS = [["hooks"]];
const schedKey = (s: Schedule) => `${s.org}/${s.workflow}/${s.id}`;
type Confirm = ReturnType<typeof useConfirm>[1];
type Secret = { id: string; secret: string; said: string; replaced: boolean };

export default function TriggersPage() {
  const { go, replace } = useNav();
  const route = useRoute();
  const { id: org, orgs } = useOrg();
  const here = useHere();
  const scope = useScope();
  const { all, every, st } = scope;
  const keyed = (list: string) => ({ queryKey: every ? [list, EVERY] : [list], refetchOnMount: "always" as const, queryFn: () => api("GET", every ? at(EVERY, `/api/${list}`) : `/api/${list}`) });
  const schedules = useQuery<Schedules>({ ...keyed("schedules"), refetchInterval: 60_000 });
  const hooks = useQuery<Hooks>(keyed("hooks"));
  useWorkflowsLive(["schedules", "hooks"]);
  const now = Math.floor(useNow(20_000) / 1000);
  const [editing, setEditing] = useState<{ hook: Hook | null } | null>(null);
  const [secret, setSecret] = useState<Secret | null>(null);
  const [dialog, confirm] = useConfirm();
  // The webhook an address asks for (`#triggers?hook=ID`): its form opens once the list is read afresh, as the form begins
  // with what the list says. Not from an older one where that fails, and not once the person is elsewhere.
  const asked = route.view === "triggers" ? route.query.hook : undefined;
  useEffect(() => {
    if (!asked) return;
    let here = true;
    void hooks.refetch().then(({ data, isError }) => {
      if (!here) return;
      const hook = isError ? undefined : data?.hooks.find((h) => h.id === asked);
      if (hook) setEditing({ hook });
      replace("triggers");
    });
    return () => { here = false; };
  }, [asked]); // eslint-disable-line react-hooks/exhaustive-deps

  const projects = useMemo(() => projectsOf(st), [st]);
  const held = useMemo(() => heldOf(st, projects), [st, projects]);
  const orgName = (id: string) => { const x = orgs.find((y) => y.id === id); return x ? nameOfOrg(x) : id; };
  const elsewhere = every ? 0 : (schedules.data?.elsewhere ?? 0) + (hooks.data?.elsewhere ?? 0) + (here?.heldElsewhere ?? 0);
  // One of another organization cannot stand beside a task of this one: it opens in full.
  const openWorkflow = async (s: Schedule) => { if (await setOrg(s.org)) (s.org === org ? go : goThere)(workflowPlace(s.org, s.workflow)); };

  return (
    <Page
      title="Schedules and webhooks"
      purpose="What starts work without you: a time of day, or a call from another program."
      actions={<Button id="hook-add" className="wb-glow wb-press h-10 rounded-full px-5" onClick={() => setEditing({ hook: null })}><Plus className="size-4" /> New webhook</Button>}
    >
      <ScopeLine id="triggers-scope" scope={scope} more={all ? undefined : elsewhere} />

      <HeldList held={held} projects={projects} now={now} onLetGo={(t) => void letGo(t, confirm)} />
      <ScheduleList q={schedules} projects={projects} now={now} showOrg={all} orgName={orgName} onRun={(s) => void runNow(s, projects, confirm)}
        onOpen={(s) => void openWorkflow(s)} onGive={(s, p) => void giveWord(s, p, confirm)} />
      <HookList q={hooks} projects={projects} now={now} showOrg={all} orgName={orgName} onEdit={(hook) => setEditing({ hook })}
        onKey={(h) => void makeKey(h, hookOrg(h, projects), confirm, setSecret)} onRemove={(h) => void remove(h, hookOrg(h, projects), confirm)} />

      {editing && <HookDialog hook={editing.hook} projects={projects.filter((p) => (editing.hook?.org ? p.org === editing.hook.org : all || !here || here.holds(p.id)))} org={org} orgName={orgName} onClose={() => setEditing(null)} onElsewhere={() => { if (!all) scope.flip(); }} />}
      <SecretDialog shown={secret} onClose={() => setSecret(null)} />
      {dialog}
    </Page>
  );
}

// ------------------------------------------------------------------------------------------------- what a press does

async function runNow(s: Schedule, projects: Project[], confirm: Confirm) {
  if (!await confirm(runAsk(s, projects))) return;
  const { r } = await send<{ said?: string; task?: { id: number } }>(at(s.org, `/api/schedules/${enc(s.org)}/${enc(s.workflow)}/${enc(s.id)}/fire`), {}, [["schedules"]], null);
  if (r?.task) toast(`Made item ${r.task.id}: ${s.title}`);
}
// A schedule's word given to a project, on the page: what `workroom config project DIR set intake WORD` does.
async function giveWord(s: Schedule, p: Project, confirm: Confirm) {
  const now = await api<{ intake?: string | null }>("GET", at(p.org, `/api/projects/${p.id}/settings`)).catch(() => null);
  const had = now?.intake ?? null;
  if (had && had !== s.project) {
    const yes = await confirm(intakeReplaceAsk(p.name, had, s.project));
    if (!yes) return;
  }
  // No toast: the row itself changes, and says where its items are made now.
  await send(at(p.org, `/api/projects/${p.id}/settings`), { key: "intake", value: s.project }, [["schedules"]], null);
}
async function makeKey(h: Hook, org: string, confirm: Confirm, show: (s: Secret) => void) {
  if (h.has_key && !await confirm(replaceKeyAsk(h))) return;
  // Not by send(): its words are said once, in the dialog, beside the key, and not again in a toast.
  const r = await act(() => api<{ said?: string; secret?: string; replaced?: boolean }>("POST", at(org, `/api/hooks/${enc(h.id)}/secret`), {}), null);
  void queryClient.invalidateQueries({ queryKey: ["hooks"] });
  if (r?.secret) show({ id: h.id, secret: r.secret, said: r.said ?? "", replaced: !!r.replaced });
}
async function remove(h: Hook, org: string, confirm: Confirm) {
  if (await confirm(removeAsk(h))) await send(at(org, `/api/hooks/${enc(h.id)}/remove`), {}, KEYS, `Removed ${h.id}.`);
}
async function letGo(t: Held, confirm: Confirm) {
  if (await confirm(letGoAsk(t))) await send(at(t.org, `/api/tasks/${t.id}/release`), {}, [], "Let go: its first step runs now.");
}

// ------------------------------------------------------------------------------------------------- the lists

function HeldList({ held, projects, now, onLetGo }: { held: Held[]; projects: Project[]; now: number; onLetGo: (t: Held) => void }) {
  const { go } = useNav();
  if (!held.length) return null;
  return (
    <ListCard id="held-list" title="Waiting for you" count={held.length}>
      <p className="-mt-1 px-5 pb-3 text-sm text-muted-foreground">Items a webhook made. Nothing of their first step runs until you have read them and let them go.</p>
      <ul className="divide-y border-t">
        {held.map((t) => (
          <li key={t.id} data-held={t.id} className="flex flex-wrap items-center gap-3 px-5 py-3">
            <span className="grid size-10 shrink-0 place-items-center rounded-xl bg-wb-s-amber/10 text-wb-s-amber"><Hand className="size-4" /></span>
            <div className="min-w-[min(100%,14rem)] flex-1">
              <a href={`#task-${t.id}`} className="line-clamp-2 break-words font-semibold hover:underline focus-visible:rounded focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" title={writtenOut(t.title)}>{writtenOut(t.title)}</a>
              <div className="flex flex-wrap gap-x-2 text-xs text-muted-foreground">
                <span className="wb-num font-mono">#{t.id}</span><span aria-hidden>·</span>
                <span className="font-mono">{t.source.slice(5)}</span><span aria-hidden>·</span>
                <span>{projectName(projects, t.project_id, "")}</span><span aria-hidden>·</span>
                <span>{rel(t.created_ts, now)}</span>
              </div>
            </div>
            <div className="flex gap-2">
              <Button variant="ghost" className="h-10 rounded-full px-4" onClick={() => go(`task-${t.id}`)}>Read it</Button>
              <Button variant="outline" data-release={t.id} className="wb-press h-10 rounded-full px-4" onClick={() => onLetGo(t)}><Play className="size-4" /> Let go</Button>
            </div>
          </li>
        ))}
      </ul>
    </ListCard>
  );
}

// What both lists are drawn from. `showOrg`: every organization's are on the page, so each row names its own.
type ListOf<T> = { q: UseQueryResult<T>; projects: Project[]; now: number; showOrg: boolean; orgName: (id: string) => string };

function ScheduleList({ q, projects, now, showOrg, orgName, onRun, onOpen, onGive }: ListOf<Schedules> & {
  onRun: (s: Schedule) => void; onOpen: (s: Schedule) => void; onGive: (s: Schedule, p: Project) => void;
}) {
  const { go } = useNav();
  return (
    <ListCard id="schedule-list" title="Schedules" count={q.data?.schedules.length}
      actions={q.data && <OnPill on={q.data.on} />}>
      {q.isError ? <ErrorState name="schedules" body={(q.error as Error).message} onRetry={() => void q.refetch()} />
        : q.isPending ? <LoadingRows rows={3} label="Reading the workflow files for schedules" />
        : (
          <>
            <ScheduleSwitch s={q.data} />
            {q.data.schedules.length === 0 ? (
              <EmptyState icon={<AlarmClock className="size-5" />} title="No schedule yet"
                body="A schedule makes a new task at the times you choose, such as every weekday at nine. You write it in a workflow, and it shows here."
                action={<><Button variant="outline" className="h-10 rounded-full" onClick={() => go("workflows")}><WorkflowIcon className="size-4" /> Open workflows</Button><HowWritten /></>} />
            ) : (
              <ul className="divide-y border-t">
                {q.data.schedules.map((s) => {
                  const candidates = projects.filter((p) => p.org === s.org);
                  return (
                    <ScheduleRow key={schedKey(s)} s={s} on={q.data.on} now={now} showOrg={showOrg} orgName={orgName(s.org)}
                      project={projectName(projects, s.project_id, "")} onRun={() => onRun(s)} onOpen={() => onOpen(s)}
                      candidates={candidates} onGive={(id) => { const p = candidates.find((x) => x.id === id); if (p) onGive(s, p); }} />
                  );
                })}
              </ul>
            )}
          </>
        )}
    </ListCard>
  );
}

function HookList({ q, projects, now, showOrg, orgName, onEdit, onKey, onRemove }: ListOf<Hooks> & {
  onEdit: (h: Hook | null) => void; onKey: (h: Hook) => void; onRemove: (h: Hook) => void;
}) {
  return (
    <ListCard id="hook-list" title="Webhooks" count={q.data?.hooks.length}
      actions={q.data && <Pill tone={q.data.start === "wait" ? "green" : "amber"} icon={q.data.start === "wait" ? Hand : Play}>{q.data.start === "wait" ? "Items wait for you" : "Items run by themselves"}</Pill>}>
      {q.isError ? <ErrorState name="hooks" body={(q.error as Error).message} onRetry={() => void q.refetch()} />
        : q.isPending ? <LoadingRows rows={2} label="Reading the webhooks" />
        : (
          <>
            <HookRules h={q.data} />
            {q.data.hooks.length === 0 ? (
              <EmptyState icon={<Webhook className="size-5" />} title="No webhook yet"
                body="A webhook is an address another program posts to, such as a forge when an issue is opened. Each signed request makes one item in the project and workflow you choose."
                action={<Button variant="outline" className="h-10 rounded-full" onClick={() => onEdit(null)}><Plus className="size-4" /> New webhook</Button>} />
            ) : (
              <ul className="divide-y border-t">
                {q.data.hooks.map((h) => (
                  <HookRow key={h.id} h={h} now={now} its={projects.find((p) => p.path === h.project)} project={projectName(projects, h.project_id, h.project)} orgName={showOrg ? orgName(hookOrg(h, projects)) : null}
                    onEdit={() => onEdit(h)} onKey={() => onKey(h)} onRemove={() => onRemove(h)} />
                ))}
              </ul>
            )}
            <HowToSend />
          </>
        )}
    </ListCard>
  );
}

// ------------------------------------------------------------------------------------------------- time

/** A time in the person's own zone: "today, 09:00", "tomorrow, 09:00", or the day and the time. */
function localTime(ts: number): string {
  const t = new Date(ts * 1000), today = new Date();
  const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const hm = t.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
  const diff = Math.round((day(t) - day(today)) / 86_400_000);
  if (diff === 0) return `today, ${hm}`;
  if (diff === 1) return `tomorrow, ${hm}`;
  return t.toLocaleString(undefined, { weekday: "short", month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
}

// ------------------------------------------------------------------------------------------------- schedules

function OnPill({ on }: { on: boolean }) {
  return <Pill tone={on ? "green" : "amber"} icon={on ? CircleCheck : CircleAlert}>{on ? "On on this machine" : "Off on this machine"}</Pill>;
}

/** With no schedule yet: where in a workflow's file one is written. */
const HowWritten = () => (
  <FoldOut id="schedule-written" label="Details: how it is written" className="max-w-sm">
    <p>In the workflow’s file, under <span className="font-mono">schedules:</span>, with its times as a cron line: <span className="font-mono">0 9 * * 1-5</span> is every weekday at nine, in UTC unless the schedule names a time zone.</p>
  </FoldOut>
);

/** Whether schedules fire here, and when they do not, how to turn them on: in Settings, or in a terminal. */
function ScheduleSwitch({ s }: { s: Schedules }) {
  if (s.on) {
    return (
      <p id="schedules-state" data-on="true" className="-mt-1 px-5 pb-3 text-sm text-muted-foreground">
        {s.said} Each one is written in its workflow file: change or remove it there.
      </p>
    );
  }
  return (
    <div id="schedules-state" data-on="false" className="mx-5 mb-4 grid grid-cols-1 gap-3 rounded-xl bg-wb-s-amber/10 p-4 text-sm">
      <div className="flex items-start gap-3">
        <AlarmClock className="mt-0.5 size-4 shrink-0 text-wb-s-amber" />
        <div className="grid gap-1">
          <p className="font-semibold">Schedules are off: none starts anything at its time, and Run now does not either.</p>
          <p className="text-muted-foreground">
            You turn them on in Settings. “Before you start” then asks you again, because work can start with nobody at the page.
          </p>
        </div>
      </div>
      <div className="grid justify-items-start gap-1 pl-7">
        <Button id="schedules-settings" variant="outline" className="wb-press h-10 rounded-full px-4" onClick={() => void openSettings("general")}>
          <SettingsIcon className="size-4" /> Open Settings
        </Button>
        <FoldOut id="schedules-terminal" label="For the terminal" className="w-full max-w-md">
          <p>The setting is <span className="font-mono text-foreground">{s.setting}</span>, under General. This command turns it on too:</p>
          <CopyText text={`workroom config set ${s.setting} on`} />
        </FoldOut>
      </div>
    </div>
  );
}

function ScheduleRow({ s, on, now, showOrg, orgName, project, onRun, onOpen, candidates, onGive }: {
  s: Schedule; on: boolean; now: number; showOrg: boolean; orgName: string; project: string; onRun: () => void; onOpen: () => void;
  candidates: Project[]; onGive: (id: number) => void;
}) {
  const live = s.fires && s.next_ts !== null;
  const [pick, setPick] = useState("");
  return (
    <li data-schedule={schedKey(s)} className="grid grid-cols-1 gap-3 px-5 py-4 @min-[46rem]/main:grid-cols-[minmax(0,1fr)_14rem_auto] @min-[46rem]/main:items-start @min-[46rem]/main:gap-5">
      <div className="flex min-w-0 items-start gap-3">
        <span className={cn("grid size-10 shrink-0 place-items-center rounded-xl", live ? "bg-primary/10 text-primary" : "bg-muted text-muted-foreground")}><Clock className="size-4" /></span>
        <div className="min-w-0 grid gap-1">
          <span className="truncate font-semibold" title={s.title}>{s.title}</span>
          <div className="flex min-w-0 flex-wrap gap-x-2 text-xs text-muted-foreground">
            <span className="font-mono">{s.id}</span><span aria-hidden>·</span>
            <span>workflow <span className="font-mono">{s.workflow}</span></span>
            {showOrg && <><span aria-hidden>·</span><span>{orgName}</span></>}
          </div>
          <div className="truncate font-mono text-xs text-muted-foreground" title={`${s.cron} (${s.tz})`}>{s.cron} · {s.tz}</div>
          <p className="text-sm text-muted-foreground">
            Makes an item{project ? <> in <span className="font-medium text-foreground">{project}</span></> : <> in the project that carries the word <span className="font-mono">{s.project}</span></>}
            {s.agent ? <>, run as <span className="font-medium text-foreground">{s.agent}</span></> : null}
            {s.overlap === "allow" ? ", each time." : ", unless the one it made last is still open."}
          </p>
          {s.prompt && s.prompt !== s.title && <p className="line-clamp-2 text-xs text-muted-foreground" title={s.prompt}>“{s.prompt}”</p>}
          {s.problem && (
            <p role="note" className="flex items-start gap-2 text-sm text-destructive"><AlertTriangle className="mt-0.5 size-4 shrink-0" /><span className="min-w-0 break-words">{s.problem}</span></p>
          )}
          <Mend change={s.change} project={s.project_id === null ? undefined : { id: s.project_id, name: project }} org={s.org} or={`give the word ${s.project} to one of its projects`} />
          {s.needs_project && (
            <div data-give-word={schedKey(s)} className="flex flex-wrap items-center gap-2">
              {candidates.length ? <>
                <Picker name="give-word" label={`The project that carries ${s.project}`} placeholder="Choose its project" value={pick} onChange={setPick} className="h-9 max-w-64"
                  options={candidates.map((p) => ({ value: String(p.id), label: p.name, description: p.path }))} />
                <Button variant="outline" className="wb-press h-9 rounded-full px-4" disabled={!pick} onClick={() => onGive(Number(pick))}>Give it the word {s.project}</Button>
              </> : <span className="text-xs text-muted-foreground">{orgName} has no project yet: add one, or move one into it on the Organizations page.</span>}
            </div>
          )}
          {s.lands && (
            <p data-lands={s.lands.then} className={cn("text-xs", s.lands.then === "nothing" ? "text-wb-s-amber" : "text-muted-foreground")}>
              {s.lands.then === "starts" ? <>Its items are made in {s.lands.name}, which starts on them at once.</>
                : s.lands.then === "asks" ? <>Its items are made in {s.lands.name}, where they wait for you.</>
                : <>Its items wait in {s.lands.name} until someone moves them: that step starts nothing by itself. To start them at once, add <span className="font-mono">step: ID</span> to the schedule, naming the step that does the work.</>}
            </p>
          )}
          {s.missed_ts !== null && (
            <p className="flex items-start gap-2 text-xs text-wb-s-amber"><CircleAlert className="mt-px size-3.5 shrink-0" />
              <span>Missed {localTime(s.missed_ts)}: Workroom was not looking then, so that time was let pass, not caught up.</span></p>
          )}
          {s.last && <LastItem last={s.last} />}
        </div>
      </div>
      <div className="grid gap-0.5" data-next={s.next_ts ?? ""}>
        <span className="text-xs text-muted-foreground">{live ? "Next" : on ? "Would be next" : "Would be next, when on"}</span>
        {s.next_ts !== null ? (
          <>
            <span className={cn("font-display text-lg font-bold tracking-tight", !live && "text-muted-foreground")}>{localTime(s.next_ts)}</span>
            <span className={cn("wb-num text-sm", live ? "text-primary" : "text-muted-foreground")}>{rel(s.next_ts, now)}</span>
          </>
        ) : <span className="text-sm text-muted-foreground">No time: see what is wrong.</span>}
      </div>
      <div className="flex flex-wrap gap-2 @min-[46rem]/main:justify-end">
        <Button variant="outline" data-fire={schedKey(s)} className="wb-press h-10 rounded-full px-4" onClick={onRun}><Play className="size-4" /> Run now</Button>
        <Button variant="ghost" className="h-10 rounded-full px-4" onClick={onOpen}><WorkflowIcon className="size-4" /> Open workflow</Button>
      </div>
    </li>
  );
}

function LastItem({ last }: { last: NonNullable<Last> }) {
  return (
    <p className="flex min-w-0 flex-wrap items-center gap-x-1.5 text-xs text-muted-foreground">
      <span>Made last:</span>
      <a href={`#task-${last.id}`} className="min-w-0 max-w-full truncate font-medium text-foreground underline-offset-2 hover:underline focus-visible:rounded focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" title={last.title}>
        <span className="wb-num font-mono">#{last.id}</span> {last.title}
      </a>
      <span>· {dateTime(last.created_ts)} · {last.ended ? "ended" : "still open"}</span>
    </p>
  );
}

// ------------------------------------------------------------------------------------------------- webhooks

// How the server begins the problem of a hook whose only problem is that it has no key yet.
const NO_KEY = "it has no key yet";
const kb = (n: number) => `${Math.round(n / 1024)} KB`;
const REFUSAL: Record<string, string> = {
  headers: "a header was missing or unreadable", time: "its time was more than five minutes off", signature: "no signature matched",
  "no length": "it did not say how long its body is. Set its sender to send a Content-Length header, and not to send the body in pieces (Transfer-Encoding: chunked)",
  "the hook has no key": "it had no key yet", "too large": "its body was too large", "could not be placed": "it was signed, but no item could be made",
};

/** What a hook's item does first, and what the address takes, in words. */
function HookRules({ h }: { h: Hooks }) {
  const unknown = h.unknown_since_start.refused + h.unknown_since_start.too_many;
  return (
    <div className="grid gap-2 px-5 pb-4 text-sm">
      <p id="hooks-start" data-start={h.start} className="flex items-start gap-2">
        {h.start === "wait" ? <Hand className="mt-0.5 size-4 shrink-0 text-wb-s-green" /> : <ShieldAlert className="mt-0.5 size-4 shrink-0 text-wb-s-amber" />}
        <span>
          {h.said}{" "}
          <span className="text-muted-foreground">
            {h.start === "wait"
              ? "Its text was written by someone else, and an agent may follow what it says; your eyes come first."
              : "Everything its workflow then does names the hook as who started it."}
          </span>{" "}
          <button type="button" className="font-medium text-primary underline-offset-2 hover:underline focus-visible:rounded focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" onClick={() => void openSettings("general")}>
            Change in Settings
          </button>
        </span>
      </p>
      <p className="text-muted-foreground">
        Each address takes a request signed with its key, sent within <span className="wb-num">{Math.round(h.limits.tolerance_secs / 60)}</span> minutes of this machine’s clock,
        with a body of at most <span className="wb-num">{kb(h.limits.body_bytes)}</span>, and at most <span className="wb-num">{h.limits.per_minute}</span> a minute.
        It needs no page password: the key is what lets a request in.
      </p>
      {unknown > 0 && (
        <p className="text-xs text-muted-foreground">
          <span className="wb-num">{whole(unknown)}</span> {unknown === 1 ? "request" : "requests"} to an address with no webhook {unknown === 1 ? "was" : "were"} refused since Workroom started.
        </p>
      )}
    </div>
  );
}

/** Under the server's reason, where a project's workspace is why nothing is made: what to change, and the way there. `or`:
 *  what else can be changed at this schedule or webhook. */
function Mend({ change, project, org, or }: { change: Change | null | undefined; project: { id: number; name: string } | undefined; org: string; or: string }) {
  if (!change || !project) return null;
  const words = change.what === "project" ? `Put ${project.name} in that workspace, ${or}, or give the workflow to the whole organization in its settings.`
    : change.what === "workspace" ? `Choose another for new tasks in the workspace of ${project.name}, or none. What ${project.name} chooses itself comes first.`
    : `Choose another workflow for ${project.name}, or its usual one.`;
  return <div data-mend={change.what} className="flex flex-col gap-2"><p className="text-sm">{words}</p><ChangeThere change={change} project={project.id} org={org} /></div>;
}

function HookRow({ h, now, its, project, orgName, onEdit, onKey, onRemove }: {
  h: Hook; now: number; its: Project | undefined; project: string; orgName: string | null; onEdit: () => void; onKey: () => void; onRemove: () => void;
}) {
  const address = `${location.origin}${h.path}`;
  const n = h.since_start;
  // "No key yet" is said by the pill and its button; any other problem (its project gone or moved, its workflow
  // missing) is the server's first word on the hook, and is said even while it has no key.
  const problem = !h.has_key && h.problem?.startsWith(NO_KEY) ? null : h.problem;
  return (
    <li data-hook={h.id} className="relative grid gap-3 px-5 py-4">
      <div className="flex min-w-0 items-start gap-3 pr-12">
        <span className={cn("grid size-10 shrink-0 place-items-center rounded-xl", h.has_key && !h.problem ? "bg-primary/10 text-primary" : "bg-muted text-muted-foreground")}><Webhook className="size-4" /></span>
        <div className="grid min-w-0 flex-1 gap-1">
          <div className="flex min-w-0 flex-wrap items-center gap-2">
            <span className="truncate font-mono font-semibold" title={h.id}>{h.id}</span>
            {h.has_key ? <Pill tone="green" icon={KeyRound}>Has a key</Pill> : <Pill tone="amber" icon={CircleAlert}>No key yet: takes nothing</Pill>}
          </div>
          <p className="text-sm text-muted-foreground">
            Makes an item in <span className="font-medium text-foreground" title={h.project}>{project}</span>
            {orgName && <> ({orgName})</>}, on {h.workflow ? <>the workflow <span className="font-mono text-foreground">{h.workflow}</span></> : "the project’s usual workflow"},
            titled {h.title ? <>by <span className="font-mono text-foreground">{h.title}</span> in the body</> : "by the request’s id"}.
          </p>
        </div>
      </div>
      <div className="absolute right-3 top-3">
        <RowMenu label={`More for ${h.id}`} actions={[
          { label: "Edit", icon: Pencil, run: onEdit, id: `hook-edit-${h.id}` },
          { label: h.has_key ? "Replace key" : "Make key", icon: KeyRound, run: onKey, id: `hook-key-${h.id}` },
          { label: "Remove", icon: Trash2, run: onRemove, danger: true, id: `hook-remove-${h.id}` },
        ]} />
      </div>
      <div className="grid gap-3 @min-[46rem]/main:pl-[3.25rem]">
        <div className="grid gap-1">
          <span className="text-xs font-medium text-muted-foreground">Address to post to</span>
          <CopyText text={address} what="address" className="max-w-2xl" />
        </div>
        {!h.has_key && (
          <div className="flex flex-wrap items-center gap-3">
            <Button variant="outline" data-make-key={h.id} className="wb-press h-10 rounded-full px-4" onClick={onKey}><KeyRound className="size-4" /> Make key</Button>
            <span className="text-xs text-muted-foreground">A webhook with no key refuses every request. The key is shown once.</span>
          </div>
        )}
        {problem && (
          <p role="note" className="flex items-start gap-2 text-sm text-destructive"><AlertTriangle className="mt-0.5 size-4 shrink-0" /><span className="min-w-0 break-words">{problem}</span></p>
        )}
        <Mend change={h.change} project={its} org={its?.org ?? "default"} or="choose another workflow for this webhook with Edit" />
        <div className="flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted-foreground">
          <span>Since Workroom started:</span>
          <span><span className="wb-num font-semibold text-foreground">{whole(n.taken)}</span> taken</span>
          <span><span className="wb-num font-semibold text-foreground">{whole(n.refused)}</span> refused</span>
          {n.too_many > 0 && <span><span className="wb-num font-semibold text-foreground">{whole(n.too_many)}</span> too many in a minute</span>}
          {n.last_refused_ts > 0 && <span>last refused {rel(n.last_refused_ts, now)}{REFUSAL[n.last_refusal] || n.last_refusal ? `: ${REFUSAL[n.last_refusal] ?? n.last_refusal}` : ""}</span>}
        </div>
        {h.last && <LastItem last={h.last} />}
      </div>
    </li>
  );
}

/** How a sender signs a request, in words: folded away until asked for. */
function HowToSend() {
  const [open, setOpen] = useState(false);
  return (
    <div className="border-t">
      <button type="button" id="hooks-how" aria-expanded={open} aria-controls="hooks-how-body" onClick={() => setOpen((v) => !v)}
        className="flex min-h-12 w-full items-center gap-2 px-5 py-3 text-left text-sm font-semibold transition-colors duration-(--wb-dur-micro) hover:bg-muted/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring">
        <ChevronRight className={cn("size-4 text-muted-foreground motion-safe:transition-transform motion-safe:duration-(--wb-dur)", open && "rotate-90")} />
        How to send a request
      </button>
      {open && (
        <div id="hooks-how-body" className="grid gap-3 px-5 pb-5 text-sm text-muted-foreground @min-[46rem]/main:pl-11">
          <p>
            A sender posts its body, as it is, to the hook’s address, signed the way of the Standard Webhooks spec: a sender
            or library that speaks it needs only the address and the key. Each request carries three headers:
          </p>
          <dl className="grid gap-2 @min-[36rem]/main:grid-cols-[11rem_minmax(0,1fr)]">
            <dt className="font-mono text-xs text-foreground @min-[36rem]/main:pt-0.5">webhook-id</dt>
            <dd>An id of the sender’s choosing, the same when it sends the same thing again: a second request with it makes nothing more.</dd>
            <dt className="font-mono text-xs text-foreground @min-[36rem]/main:pt-0.5">webhook-timestamp</dt>
            <dd>When it was sent, in seconds since 1970.</dd>
            <dt className="font-mono text-xs text-foreground @min-[36rem]/main:pt-0.5">webhook-signature</dt>
            <dd><span className="font-mono text-xs">v1,</span> and the base64 of an HMAC-SHA256 of the id, the time and the body, joined by dots, under the key’s bytes (what follows <span className="font-mono text-xs">whsec_</span>, read as base64).</dd>
          </dl>
          <p>
            A request taken is answered with the item it made; every refusal for a wrong or missing signature is the same <span className="font-mono text-xs">401 not taken</span>.
            A short example in Python with only its standard library, and one with curl and openssl, are in the documentation, <span className="font-mono text-xs">docs/intake.md</span>.
          </p>
        </div>
      )}
    </div>
  );
}

// ------------------------------------------------------------------------------------------------- the forms

type Form = { id: string; project: string; workflow: string; title: string };

// `projects`: the open organization's (every one while the page shows all), or the organization's the hook is of. A webhook made
// for a project of another organization than the one shown is shown too: the page then shows every one.
function HookDialog({ hook, projects, org, orgName, onClose, onElsewhere }: {
  hook: Hook | null; projects: Project[]; org: string; orgName: (id: string) => string; onClose: () => void; onElsewhere: () => void;
}) {
  const editing = hook !== null;
  // A hook whose project is gone or in another organization now has none here (project_id null): the person chooses
  // again, as nothing else says where its items should go. A project still at its path and of the hook's
  // organization (a hook whose workflow is the problem) is that project.
  const kept = hook && (hook.project_id ?? projects.find((p) => p.path === hook.project && (!hook.org || p.org === hook.org))?.id);
  const first = editing ? kept : projects.find((p) => p.org === org)?.id ?? projects[0]?.id;
  const [f, setF] = useState<Form>({ id: hook?.id ?? "", project: first ? String(first) : "", workflow: hook?.workflow ?? "", title: hook?.title ?? "" });
  const [tried, setTried] = useState(false);
  const [busy, setBusy] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);
  const project = projects.find((p) => String(p.id) === f.project);
  const flows = useWorkflowsFor(project);
  const gets = useNewTasksGet(project).data?.workflow;
  const set = <K extends keyof Form>(k: K, v: Form[K]) => setF((s) => ({ ...s, [k]: v }));

  const many = new Set(projects.map((p) => p.org)).size > 1;
  const projectOptions: PickOption[] = projects.map((p) => ({ value: String(p.id), label: p.name, description: p.path, group: many ? orgName(p.org) : undefined }));
  const list = flows.data?.workflows ?? [];
  // The one the hook has stays shown in its own project, also when it cannot be used there any more. One picked for another
  // project is let go where this one may not use it.
  const own = hook && f.project === String(kept) ? hook.workflow : "";
  const lost = !!flows.data && !!f.workflow && !list.some((w) => w.id === f.workflow);
  useEffect(() => { if (lost && f.workflow !== own) setF((s) => ({ ...s, workflow: "" })); }, [lost, f.workflow, own]);
  const flowOptions: PickOption[] = [
    { value: "", label: "The project’s usual workflow", description: gets && getsWords(gets) },
    ...list.map((w) => ({ value: w.id, label: w.name ?? w.id, description: w.id })),
    ...(lost && f.workflow === own ? [{ value: own, label: own, description: "It cannot be used in this project" }] : []),
  ];

  const missing: Partial<Record<keyof Form, string>> = {};
  if (!editing && !f.id.trim()) missing.id = "Give it an id, such as inbox.";
  else if (!editing && !/^[a-z][a-z0-9-]*$/.test(f.id.trim())) missing.id = "A lower-case letter, then lower-case letters, digits and dashes.";
  if (!f.project) missing.project = projects.length ? "Choose the project its items are made in."
    : editing ? "Its organization has no project now. Add one there, or remove this webhook and make one where its project is." : "Add a project first: a webhook makes its items in one.";
  if (f.title.trim() && !f.title.trim().startsWith("/")) missing.title = "A pointer starts with /, such as /issue/title.";
  const shown = tried ? missing : {};

  const save = async () => {
    setTried(true); setRefused(null);
    if (Object.keys(missing).length) return;
    setBusy(true);
    const body = { project_id: Number(f.project), workflow: f.workflow, title: f.title.trim() };
    const { r, error } = editing
      ? await send(at(hook.org || (project?.org ?? org), `/api/hooks/${enc(hook.id)}`), body, KEYS, `Saved ${hook.id}.`)
      : await send(at(project?.org ?? org, "/api/hooks"), { id: f.id.trim(), ...body }, KEYS, `Made ${f.id.trim()}. It takes nothing until it has a key.`);
    setBusy(false);
    if (r && project && (project.org || "default") !== org) onElsewhere();
    if (r) onClose(); else setRefused(error);
  };

  return (
    <FormDialog id="hook-form" open onOpenChange={(o) => !o && onClose()} busy={busy} onSubmit={() => void save()}
      title={editing ? `Edit ${hook.id}` : "New webhook"} submit={editing ? "Save" : "Make webhook"}
      description={editing ? "Where its items are made, and how they are titled. Its address and key stay as they are."
        : "An address another program posts to. Each signed request makes one item, in the project and workflow you choose here."}>
      {!editing && (
        <Field label="Id" error={shown.id} hint={<>Part of its address: <span className="font-mono">/hooks/{f.id.trim() || "ID"}</span>. Lower-case letters, digits and dashes.</>}>
          {(p) => <TextInput {...p} name="id" mono autoComplete="off" spellCheck={false} placeholder="inbox" value={f.id} onChange={(e) => set("id", e.target.value)} />}
        </Field>
      )}
      <div className="grid gap-1.5">
        <span className="text-sm font-semibold">Project</span>
        <p className="-mt-1 text-xs text-muted-foreground">Where its items are made. The workflows below are those this project may use.</p>
        <Picker name="hook-project" label="Project" options={projectOptions} value={f.project} placeholder="Choose a project"
          onChange={(v) => setF((s) => ({ ...s, project: v, workflow: projects.find((p) => String(p.id) === v)?.org === (project?.org ?? (hook?.org || undefined)) ? s.workflow : "" }))} className="h-10 max-w-none" />
        {editing && !kept && !shown.project && (
          <p data-hook-project-lost className="text-xs text-wb-s-amber">
            Its project, <span className="font-mono">{hook.project}</span>, is gone or in another organization now. Choose where its items are made.
          </p>
        )}
        {shown.project && <p role="alert" className="text-xs font-medium text-destructive">{shown.project}</p>}
      </div>
      <div className="grid gap-1.5">
        <span className="text-sm font-semibold">Workflow</span>
        <Picker name="hook-workflow" label="Workflow" options={flowOptions} value={f.workflow} onChange={(v) => set("workflow", v)} className="h-10 max-w-none" />
        <ForOthers id="hook-for-others" workflows={flows.data?.for_others} />
        {flows.isError && <p className="text-xs text-destructive">The workflows did not load: {(flows.error as Error).message}</p>}
      </div>
      <Field label="Title from the body" optional error={shown.title}
        hint={<>A JSON pointer to a text or number in the request’s body, such as <span className="font-mono">/issue/title</span>. Left empty, an item is titled by the request’s id.</>}>
        {(p) => <TextInput {...p} name="title" mono autoComplete="off" spellCheck={false} placeholder="/issue/title" value={f.title} onChange={(e) => set("title", e.target.value)} />}
      </Field>
      <Refusal text={refused} />
    </FormDialog>
  );
}

/** A key, shown this once. It lives only in the state of this dialog: closing it forgets it. */
function SecretDialog({ shown, onClose }: { shown: { id: string; secret: string; said: string; replaced: boolean } | null; onClose: () => void }) {
  return (
    <Dialog open={shown !== null} onOpenChange={(o) => { if (!o) onClose(); }}>
      <DialogContent id="hook-secret" className="max-h-[calc(100dvh-2rem)] gap-5 overflow-y-auto rounded-2xl p-5 sm:max-w-lg [&_h2]:m-0 [&_p]:m-0">
        {shown && (
          <>
            <DialogHeader>
              <DialogTitle className="text-balance font-display text-xl font-bold tracking-tight">{shown.replaced ? "The new key" : "The key"} of {shown.id}</DialogTitle>
              <DialogDescription>Give it to the program that sends to this webhook. Whoever holds it can make items in its project.</DialogDescription>
            </DialogHeader>
            <p role="alert" className="flex items-start gap-2 rounded-lg bg-wb-s-amber/10 px-3 py-2 text-sm text-foreground">
              <ShieldAlert className="mt-0.5 size-4 shrink-0 text-wb-s-amber" /><span>{shown.said}</span>
            </p>
            <CopyText id="hook-secret-value" text={shown.secret} what="key" />
            <DialogFooter className="-mx-5 -mb-5 rounded-b-2xl px-5">
              <Button type="button" className="wb-glow wb-press h-10 rounded-full px-5" onClick={onClose}>I have kept it</Button>
            </DialogFooter>
          </>
        )}
      </DialogContent>
    </Dialog>
  );
}
