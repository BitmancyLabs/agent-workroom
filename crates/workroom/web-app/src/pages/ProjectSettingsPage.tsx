// Project Settings as a full kit page (#project/:id/settings / #project/:id/settings/:section).
// All config edits batch into one sticky Save / Discard bar; runtime & lifecycle actions (Shared folders, Always
// allowed Take back, Pause / Archive) act immediately with confirmation/toast.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useMemo, useState } from "react";
import { Archive, ArchiveRestore, Pause, Play } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { Textarea } from "@/components/ui/textarea";
import { ErrorState, LoadingRows } from "@/components/workbench/load-state";
import { useConfirm } from "@/components/workbench/confirm";
import { ConsentNote } from "@/components/app/consent";
import { act, api } from "../lib/api";
import { loadConsent } from "../lib/consent";
import { loadState, useAppState } from "../lib/appState";
import { useOrgs } from "../lib/org";
import { queryClient } from "../lib/query";
import { go, place, replace, useRoute } from "../lib/route";
import { Choose, type Option } from "../lib/Choose";
import { CHOICE_WORDS } from "../lib/settingWords";
import { ago, dateTime } from "../lib/time";
import { intakeReplaceAsk, useWorkflows } from "../lib/workflows";
import { toast } from "../shell/toast";
import { SharedFolders } from "../task/Shares";
import { effortsOf } from "../task/chatView";
import { baseModelOptions, newTaskAgentOptions, ownKindOf, useNamedAgents } from "../views/NewTask";
import { setProjectHeld } from "./ProjectControls";
import { Page } from "./Page";
import { Callout, MobileSectionStrip, ruleMeans, SaveBar, SectionCard, SettingFieldRow } from "./settings-kit";
import { defaultOf, PROJECT_SETTINGS_NAV, SECTION_MAP } from "./settings-meta";

const PROJECT_ADVANCED_KEYS = new Set(["agent.kind", "agent.program", "agent.args"]);

const wordsOf = (x: string | null | undefined) => (x === null || x === undefined ? "the default" : x === "" ? "none" : CHOICE_WORDS[x] ?? x);

type Draft = Record<string, string | null | boolean | number>;

function effortOptions(st: any, kind: string, model: string): Option[] {
  const levels: [string, string][] = effortsOf(st?.agent_reports?.[kind], model);
  return levels.length ? [["", "Agent's default", "How hard it thinks when no level is named"], ...levels.map(([v, n]): Option => [v, n, ""])] : [];
}

export default function ProjectSettingsPage({ projectId, section: rawSection }: { projectId: number; section?: string }) {
  const st = useAppState();
  const route = useRoute();
  const resolved = SECTION_MAP[rawSection || route.path[2] || "basics"] ?? "basics";
  const setSection = (s: string) => replace(place("project", [String(projectId), "settings", s]));

  const [v, setV] = useState<any>(null);
  const [loadErr, setLoadErr] = useState<string | null>(null);
  const [draft, setDraft] = useState<Draft>({});
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [saveErr, setSaveErr] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [showKeys, setShowKeys] = useState(false);
  const [advOpen, setAdvOpen] = useState<boolean | null>(null);
  const [confirmDialog, confirm] = useConfirm();

  const project = st?.projects?.find((p: any) => p.id === projectId);
  const agents = useNamedAgents(String(projectId));
  const orgs = (useOrgs().data?.orgs ?? []).filter((o) => o.ok);
  const currentOrg = String(draft["meta:org"] ?? v?.org ?? project?.org ?? "default");
  const flows = useWorkflows(currentOrg).data?.workflows ?? [];

  const load = async () => {
    setLoadErr(null);
    try { setV(await api("GET", `/api/projects/${projectId}/settings`)); }
    catch (e) { setLoadErr((e as Error).message); }
  };
  useEffect(() => { setDraft({}); setErrors({}); setSaveErr(null); void load(); }, [projectId]); // eslint-disable-line react-hooks/exhaustive-deps

  // Saved baseline values for every editable field on this project.
  const base = useMemo<Draft>(() => {
    if (!v || !project) return {};
    const savedNeeds = String(project.check_needs ?? "").split(",").filter(Boolean);
    const savedRounds = project.check_fix === undefined || project.check_fix === null || project.check_fix === "" ? "2" : String(project.check_fix);
    const out: Draft = {
      "about:name": project.name ?? "",
      "about:about": project.about ?? "",
      "meta:org": v.org ?? project.org ?? "default",
      "meta:workflow": v.workflow ?? "",
      "meta:intake": v.intake ?? "",
      "new:kind": project.task_kind ?? "",
      "new:model": project.task_model ?? "",
      "new:effort": project.task_effort ?? "",
      "instructions:text": project.instructions ?? "",
      "lead:on": project.lead_on === 1,
      "lead:agent": project.lead_agent ?? "",
      "lead:may": project.lead_may === "propose" ? "propose" : "make",
      "lead:wakes": String(project.lead_wakes ?? 24),
      "setup:command": project.task_setup ?? "",
      "check:command": project.check_command ?? "",
      "check:prepare": project.check_prepare ?? "",
      "check:carry": project.check_carry ?? "",
      "check:when": project.check_when === "asked" ? "asked" : "turn",
      "check:fix": savedRounds,
      "check:nested": savedNeeds.includes("nested"),
      "check:browsers": savedNeeds.includes("browsers"),
      "check:ci": project.check_ci === "github",
      "after:command": project.after_finish ?? "",
    };
    for (const r of v.settings ?? []) out[`toml:${r.key}`] = r.value ?? null;
    return out;
  }, [v, project]);

  const get = <T extends Draft[string]>(k: string): T => ((k in draft ? draft[k] : base[k]) as T);
  const set = (k: string, val: Draft[string]) => {
    setSaveErr(null);
    setErrors((e) => { if (!e[k]) return e; const n = { ...e }; delete n[k]; return n; });
    setDraft((d) => {
      if (val === base[k]) { const n = { ...d }; delete n[k]; return n; }
      return { ...d, [k]: val };
    });
  };
  const dirtyKeys = useMemo(() => Object.keys(draft).filter((k) => draft[k] !== base[k]), [draft, base]);
  const discard = () => { setDraft({}); setErrors({}); setSaveErr(null); };

  const saveAll = async () => {
    if (!v || !project || !dirtyKeys.length || saving) return;
    setSaving(true); setSaveErr(null);
    const nextErrors: Record<string, string> = {};
    const remaining: Draft = {};
    let latest = v;
    let savedAny = false;
    const keepKeys = (keys: string[], msg: string) => { for (const k of keys) { nextErrors[k] = msg; remaining[k] = draft[k]; } };

    // 1. Name & goal
    const aboutKeys = dirtyKeys.filter((k) => k.startsWith("about:"));
    if (aboutKeys.length) {
      const name = String(get("about:name") ?? "").trim();
      const about = String(get("about:about") ?? "").trim();
      if (!name) keepKeys(["about:name"], "A project needs a name.");
      else {
        try { await api("POST", `/api/projects/${projectId}/about`, { name, about }); savedAny = true; }
        catch (e) { keepKeys(aboutKeys, (e as Error).message); }
      }
    }

    // 2. Org, workflow & schedule tag
    if (dirtyKeys.includes("meta:intake")) {
      const oldWord = String(base["meta:intake"] ?? "");
      const newWord = String(get("meta:intake") ?? "").trim();
      let proceed = true;
      if (oldWord && newWord && newWord !== oldWord) {
        proceed = await confirm(intakeReplaceAsk(project.name, oldWord, newWord));
      }
      if (!proceed) { remaining["meta:intake"] = draft["meta:intake"]; }
      else {
        try {
          latest = await api("POST", `/api/projects/${projectId}/settings`, newWord ? { key: "intake", value: newWord } : { key: "intake", unset: true });
          savedAny = true;
        } catch (e) { keepKeys(["meta:intake"], (e as Error).message); }
      }
    }
    if (dirtyKeys.includes("meta:org")) {
      const toOrg = String(get("meta:org") ?? "");
      try {
        latest = await api("POST", `/api/projects/${projectId}/settings`, { key: "org", value: toOrg });
        savedAny = true;
      } catch (e) { keepKeys(["meta:org"], (e as Error).message); }
    }
    if (dirtyKeys.includes("meta:workflow")) {
      const wf = String(get("meta:workflow") ?? "");
      try {
        latest = await api("POST", `/api/projects/${projectId}/settings`, wf ? { key: "workflow", value: wf } : { key: "workflow", unset: true });
        savedAny = true;
      } catch (e) { keepKeys(["meta:workflow"], (e as Error).message); }
    }

    // 3. Defaults for new tasks
    const newKeys = dirtyKeys.filter((k) => k.startsWith("new:"));
    if (newKeys.length) {
      try {
        await api("POST", `/api/projects/${projectId}/new-tasks`, {
          kind: String(get("new:kind") ?? ""),
          model: String(get("new:model") ?? ""),
          effort: String(get("new:effort") ?? ""),
        });
        savedAny = true;
      } catch (e) { keepKeys(newKeys, (e as Error).message); }
    }

    // 4. Instructions
    if (dirtyKeys.includes("instructions:text")) {
      try {
        await api("POST", `/api/projects/${projectId}/instructions`, { text: String(get("instructions:text") ?? "") });
        savedAny = true;
      } catch (e) { keepKeys(["instructions:text"], (e as Error).message); }
    }

    // 5. Coordinator
    const leadKeys = dirtyKeys.filter((k) => k.startsWith("lead:"));
    if (leadKeys.length) {
      try {
        const r = await api("POST", `/api/projects/${projectId}/coordinator`, {
          on: Boolean(get("lead:on")),
          agent: String(get("lead:agent") ?? ""),
          may: String(get("lead:may") ?? "make"),
          wakes: Number(get("lead:wakes") ?? 24),
        });
        if (typeof r?.started === "string") toast(`Saved, but coordinator could not start: ${r.started}`, true);
        savedAny = true;
      } catch (e) { keepKeys(leadKeys, (e as Error).message); }
    }

    // 6. Setup before the agent starts
    if (dirtyKeys.includes("setup:command")) {
      try {
        await api("POST", `/api/projects/${projectId}/setup`, { command: String(get("setup:command") ?? "") });
        savedAny = true;
      } catch (e) { keepKeys(["setup:command"], (e as Error).message); }
    }

    // 7. Check command
    const checkKeys = dirtyKeys.filter((k) => k.startsWith("check:"));
    if (checkKeys.length) {
      try {
        const rounds = String(get("check:fix") ?? "2");
        const nested = Boolean(get("check:nested"));
        const browsers = Boolean(get("check:browsers"));
        const inCi = Boolean(get("check:ci"));
        const needsChanged = dirtyKeys.includes("check:nested") || dirtyKeys.includes("check:browsers");
        const needsNow = [...(nested ? ["nested"] : []), ...(browsers ? ["browsers"] : [])];
        await api("POST", `/api/projects/${projectId}/check-command`, {
          command: String(get("check:command") ?? ""),
          prepare: String(get("check:prepare") ?? ""),
          carry: String(get("check:carry") ?? ""),
          when: String(get("check:when") ?? "turn"),
          ...(dirtyKeys.includes("check:fix") ? { fix_rounds: Number(rounds) } : {}),
          ...(needsChanged ? { needs: needsNow } : {}),
          ...(dirtyKeys.includes("check:ci") ? { in_ci: inCi } : {}),
        });
        savedAny = true;
      } catch (e) { keepKeys(checkKeys, (e as Error).message); }
    }

    // 8. After Finish
    if (dirtyKeys.includes("after:command")) {
      try {
        await api("POST", `/api/projects/${projectId}/after-finish`, { command: String(get("after:command") ?? "") });
        savedAny = true;
      } catch (e) { keepKeys(["after:command"], (e as Error).message); }
    }

    // 8. TOML project overrides
    for (const k of dirtyKeys.filter((x) => x.startsWith("toml:"))) {
      const key = k.slice(5);
      const val = get(k) as string | null;
      try {
        latest = await api("POST", `/api/projects/${projectId}/settings`, val === null ? { key, unset: true } : { key, value: val });
        savedAny = true;
      } catch (e) { keepKeys([k], (e as Error).message); }
    }

    setV(latest);
    setDraft(remaining);
    setErrors(nextErrors);
    if (Object.keys(nextErrors).some((k) => k.startsWith("toml:") && PROJECT_ADVANCED_KEYS.has(k.slice(5)))) setAdvOpen(true);
    setSaving(false);
    if (savedAny) {
      await loadState().catch(() => {});
      void loadConsent(false).catch(() => {});
      void queryClient.invalidateQueries();
    }
    const errCount = Object.keys(nextErrors).length;
    if (errCount) setSaveErr(`${errCount} ${errCount === 1 ? "change" : "changes"} could not be saved. See below.`);
    else if (savedAny) toast("Project settings saved.");
  };

  if (loadErr) {
    return (
      <Page title="Project settings" purpose="Settings for this project.">
        <ErrorState name="project-settings" body={loadErr} onRetry={() => void load()} />
      </Page>
    );
  }
  if (!v || !project) {
    return (
      <Page title="Project settings" purpose="Settings for this project.">
        <LoadingRows rows={5} label="Loading project settings" />
      </Page>
    );
  }

  const name = project.name ?? v.path;
  const renderTomlRow = (r: any) => {
    const dk = `toml:${r.key}`;
    const own = get(dk) as string | null;
    const every = r.every_project ?? defaultOf(r);
    const shown = own ?? every;
    return (
      <SettingFieldRow key={r.key} r={r} scope={{
        id: `p${projectId}`,
        own,
        dirty: dirtyKeys.includes(dk),
        inherited: every,
        from: own === null ? `inherits global default: ${wordsOf(every)}` : "this project's own",
        resetWords: "Use global default",
        unsetWords: `Global default (${wordsOf(every)})`,
        means: ruleMeans(r.key, shown),
        error: errors[dk] ?? null,
        showKeys,
        onChange: (val) => set(dk, val),
      }} />
    );
  };

  const ruleRows = (v.settings ?? []).filter((r: any) => r.section === "rules");
  const netRows = (v.settings ?? []).filter((r: any) => r.section === "network");
  const folderRows = (v.settings ?? []).filter((r: any) => r.section === "agent" && !PROJECT_ADVANCED_KEYS.has(r.key));
  const advRows = (v.settings ?? []).filter((r: any) => PROJECT_ADVANCED_KEYS.has(r.key));
  const advNeedsOpen = advRows.some((r: any) => get(`toml:${r.key}`) !== null || !!errors[`toml:${r.key}`]);
  const advIsOpen = advOpen ?? advNeedsOpen;

  const orgOptions: Option[] = orgs.length ? orgs.map((o) => [o.id, o.name || o.id, o.about || ""]) : [[currentOrg, currentOrg, ""]];
  const usualFlow = flows.find((w) => w.default);
  const flowOptions: Option[] = [
    ["", `Organization default${usualFlow ? ` (${usualFlow.name ?? usualFlow.id})` : ""}`, "Uses whichever workflow is default in this organization"],
    ...flows.filter((w) => w.ok && !w.default).map((w): Option => [w.id, w.name ?? w.id, w.about || `${w.steps ?? 0} steps`]),
  ];

  const kindOptions = newTaskAgentOptions(st, String(projectId));
  const kindVal = String(get("new:kind") ?? "");
  const kindNow = kindOptions.some(([x]) => x === kindVal) ? kindVal : "";
  const runs = kindNow || ownKindOf(st, String(projectId));
  const modelVal = String(get("new:model") ?? "");
  const models = baseModelOptions(st, String(projectId), runs);
  const modelOpts: Option[] = modelVal && !models.some(([x]) => x === modelVal) ? [...models, [modelVal, modelVal, "Saved earlier"]] : models;
  const effortVal = String(get("new:effort") ?? "");
  const efforts = effortOptions(st, runs, modelVal);
  const effortOpts: Option[] = effortVal && efforts.length && !efforts.some(([x]) => x === effortVal) ? [...efforts, [effortVal, effortVal, "Saved earlier"]] : efforts;

  const lead = (st?.tasks ?? []).find((t: any) => t.id === project.lead_task && t.lead_of === project.id);
  const leadAgentOptions: Option[] = [
    ["", "The project's own agent", "What a task of this project runs when nobody chooses"],
    ...agents.map((a: any): Option => [a.id, a.name, a.about || "A named agent from the Agents page"]),
  ];
  const mayOptions: Option[] = [
    ["make", "Starts tasks itself", "It makes a task in this project and starts it, at most 3 a turn and 10 open"],
    ["propose", "Proposes them to you", "Each task it would start waits in Needs you for your Start"],
  ];

  const paused = (project.paused_ts ?? 0) > 0;
  const archived = (project.archived_ts ?? 0) > 0;
  const pauseToggle = async () => {
    if (!paused && !(await confirm({ name: "project-pause", title: `Pause ${project.name}?`, body: "Every turn running in it stops, its coordinator's too. No task starts or is made in it, by you, its coordinator, a schedule or a hook, until you resume it. Messages wait in their task's box.", yes: "Pause" }))) return;
    await setProjectHeld(project, "pause", !paused);
  };
  const archiveToggle = async () => {
    if (!archived && !(await confirm({ name: "project-archive", title: `Archive ${project.name}?`, body: "It leaves the side column and its tasks are archived. Running turns stop and nothing starts in it until you unarchive it from the Tasks list or the search. Its folder, branches and conversations stay.", yes: "Archive", danger: true }))) return;
    await setProjectHeld(project, "archive", !archived);
  };

  return (
    <div id="project-settings-page" data-project={projectId} className="contents">
      <Page
        title={`Settings of ${name}`}
        purpose="Anything not set here inherits from global Settings. Rules apply immediately; other changes start on the next turn."
        actions={
          <Button id="ps-details-toggle" variant="outline" size="sm" className="wb-press rounded-full" aria-pressed={showKeys} onClick={() => setShowKeys((x) => !x)}>
            {showKeys ? "Hide config keys" : "Show config keys"}
          </Button>
        }
      >
        <MobileSectionStrip id="ps-mobile-nav" pages={PROJECT_SETTINGS_NAV} active={resolved} onOpen={setSection} />
        <ConsentNote id="ps-consent" needed={!!v.consent_needed} />
        {v.problem ? <Callout tone="amber" title="Settings file cannot be used" body={v.problem} /> : null}

        <div className="space-y-4 pb-24">
          {resolved === "basics" ? (
            <>
              <SectionCard id="ps-basics" title="Basics" body="How this project is named, what it is for, and which organization and workflow its new tasks use. Its folder on disk never moves.">
                <div className="space-y-1.5">
                  <Label htmlFor="ps-name" className="text-sm font-semibold">Name</Label>
                  <Input id="ps-name" value={String(get("about:name") ?? "")} maxLength={80} autoComplete="off" className="max-w-md" onChange={(e) => set("about:name", e.target.value)} />
                  <p className="text-xs text-muted-foreground">Shown in the side column and to agents working on this project.</p>
                  {errors["about:name"] ? <p role="alert" className="text-xs font-medium text-destructive">{errors["about:name"]}</p> : null}
                </div>
                <div className="space-y-1.5">
                  <Label htmlFor="ps-about" className="text-sm font-semibold">One-line goal</Label>
                  <Input id="ps-about" value={String(get("about:about") ?? "")} maxLength={300} placeholder="e.g. Keep the shop site fast and prices right" autoComplete="off" className="max-w-lg" onChange={(e) => set("about:about", e.target.value)} />
                  <p className="text-xs text-muted-foreground">Short summary of what this project is for. Told to every agent working on it.</p>
                  {errors["about:about"] ? <p role="alert" className="text-xs font-medium text-destructive">{errors["about:about"]}</p> : null}
                </div>
                <div className="space-y-1.5" id="ps-org">
                  <Label className="text-sm font-semibold">Organization</Label>
                  <Choose id="ps-org-pick" name="ps-org-pick" label="Organization" variant="field" className="w-full max-w-xs"
                    value={orgOptions.some(([x]) => x === currentOrg) ? currentOrg : orgOptions[0][0]} options={orgOptions} onChange={(x) => set("meta:org", x)} />
                  <p className="text-xs text-muted-foreground">Determines which standing notes, named agents, goals, and workflows new tasks can use.</p>
                  {errors["meta:org"] ? <p role="alert" className="text-xs font-medium text-destructive">{errors["meta:org"]}</p> : null}
                </div>
                <div className="space-y-1.5" id="ps-workflow">
                  <Label className="text-sm font-semibold">Default workflow</Label>
                  <Choose id="ps-workflow-pick" name="ps-workflow-pick" label="Default workflow" variant="field" className="w-full max-w-xs"
                    value={String(get("meta:workflow") ?? "")} options={flowOptions} onChange={(x) => set("meta:workflow", x)} />
                  <p className="text-xs text-muted-foreground">The steps new tasks of this project start on. Existing tasks keep the workflow they started with.</p>
                  {errors["meta:workflow"] ? <p role="alert" className="text-xs font-medium text-destructive">{errors["meta:workflow"]}</p> : null}
                </div>
              </SectionCard>
              <SectionCard id="ps-intake" title="Schedule tag" body="Workflow files do not store machine folder paths, so schedules target a project by this short tag.">
                <div className="space-y-1.5">
                  <Label htmlFor="ps-intake-word" className="text-sm font-semibold">Tag</Label>
                  <div className="flex flex-wrap items-center gap-2">
                    <Input id="ps-intake-word" className="max-w-xs font-mono text-sm" aria-label="Schedule tag for this project" placeholder="nightly"
                      value={String(get("meta:intake") ?? "")} spellCheck={false} autoComplete="off" onChange={(e) => set("meta:intake", e.target.value)} />
                    {get("meta:intake") ? <Button type="button" variant="ghost" size="sm" id="ps-intake-clear" className="rounded-full" onClick={() => set("meta:intake", "")}>Clear tag</Button> : null}
                  </div>
                  <p className="text-xs text-muted-foreground">
                    {get("meta:intake") ? <>Workflow schedules naming <span className="font-mono">{String(get("meta:intake"))}</span> create items in this project.</> : "Leave empty if no schedule targets this project."}
                  </p>
                  {errors["meta:intake"] ? <p role="alert" className="text-xs font-medium text-destructive">{errors["meta:intake"]}</p> : null}
                </div>
              </SectionCard>
            </>
          ) : null}

          {resolved === "new-tasks" ? (
            <SectionCard id="ps-new-tasks" title="Defaults for new tasks" body="Which agent, model, and thinking level new tasks start with when nobody chooses. Picking one in New task overrides this for that task.">
              <div className="space-y-1.5">
                <Label className="text-sm font-semibold">Agent</Label>
                <Choose id="ps-new-kind" name="ps-new-kind" label="Agent" variant="field" className="w-full max-w-xs" value={kindNow} options={kindOptions}
                  onChange={(val) => { set("new:kind", val); set("new:model", ""); set("new:effort", ""); }} />
                <p className="text-xs text-muted-foreground">The agent program or account new tasks run by default. Rules and network overrides live under Permissions &amp; access.</p>
              </div>
              <div className="space-y-1.5">
                <Label className="text-sm font-semibold">Model</Label>
                <Choose id="ps-new-model" name="ps-new-model" label="Model" variant="field" className="w-full max-w-xs"
                  value={modelOpts.some(([x]) => x === modelVal) ? modelVal : ""} options={modelOpts} onChange={(val) => set("new:model", val)} />
                <p className="text-xs text-muted-foreground">Leave as default to let the agent program decide.</p>
              </div>
              {effortOpts.length ? (
                <div className="space-y-1.5">
                  <Label className="text-sm font-semibold">Thinking</Label>
                  <Choose id="ps-new-effort" name="ps-new-effort" label="Thinking" variant="field" className="w-full max-w-xs"
                    value={effortOpts.some(([x]) => x === effortVal) ? effortVal : ""} options={effortOpts} onChange={(val) => set("new:effort", val)} />
                  <p className="text-xs text-muted-foreground">How hard the model thinks, as the agent offers it.</p>
                </div>
              ) : null}
              {errors["new:kind"] || errors["new:model"] || errors["new:effort"] ? (
                <p role="alert" className="text-xs font-medium text-destructive">{errors["new:kind"] || errors["new:model"] || errors["new:effort"]}</p>
              ) : null}
            </SectionCard>
          ) : null}

          {resolved === "context" ? (
            <SectionCard id="ps-instructions" title="Agent context" body="Standing words told to every agent working on this project, beside the repository's own AGENTS.md or CLAUDE.md.">
              <div className="space-y-1.5">
                <Label htmlFor="ps-instructions-text" className="text-sm font-semibold">Instructions</Label>
                <Textarea id="ps-instructions-text" className="min-h-36" rows={7} value={String(get("instructions:text") ?? "")}
                  placeholder="e.g. This is the shop's website. Keep pages fast on phones. Ask before changing prices." spellCheck
                  aria-label="Instructions for every agent on this project" onChange={(e) => set("instructions:text", e.target.value)} />
                <div className="text-xs text-muted-foreground wb-num">{`${String(get("instructions:text") ?? "").length} of 8000 characters`}</div>
                {errors["instructions:text"] ? <p role="alert" className="text-xs font-medium text-destructive">{errors["instructions:text"]}</p> : null}
              </div>
              <Callout id="ps-context-order" title="What agents read (in order)"
                body={
                  <ol className="mt-1 list-decimal space-y-0.5 pl-4">
                    <li><strong className="text-foreground">Organization notes</strong> — shared across every project in the organization</li>
                    <li><strong className="text-foreground">Goal notes</strong> — when a task belongs to a goal</li>
                    <li><strong className="text-foreground">Named agent instructions</strong> — when started as a named agent</li>
                    <li><strong className="text-foreground">Project goal &amp; instructions</strong> — set in Basics and above</li>
                    <li><strong className="text-foreground">Project MEMORY.md</strong> — notes saved by agents or you (<button type="button" className="text-primary underline-offset-2 hover:underline" onClick={() => go(place("project", [String(projectId)]))}>open project page</button>)</li>
                    <li><strong className="text-foreground">Repo AGENTS.md / CLAUDE.md</strong> — committed files in the repository</li>
                  </ol>
                } />
            </SectionCard>
          ) : null}

          {resolved === "coordinator" ? (
            <SectionCard id="ps-coordinator" title="Coordinator" body="An agent with its own conversation that reads where each task stands, starts or proposes tasks, and wakes on project updates — never on a timer. It cannot answer a permission request, merge, finish or discard a task, or change rules or settings.">
              <div className="flex items-start justify-between gap-4">
                <div>
                  <Label htmlFor="ps-lead-on" className="text-sm font-semibold">On</Label>
                  <p className="mt-0.5 text-xs text-muted-foreground">When turned on, its conversation starts and looks at the project.</p>
                </div>
                <Switch id="ps-lead-on" checked={Boolean(get("lead:on"))} onCheckedChange={(on) => set("lead:on", on)} aria-label="Turn the project's coordinator on" />
              </div>
              <div className="space-y-1.5">
                <Label className="text-sm font-semibold">Runs as</Label>
                <Choose id="ps-lead-agent" name="ps-lead-agent" label="Runs as" variant="field" className="w-full max-w-xs"
                  value={leadAgentOptions.some(([x]) => x === get("lead:agent")) ? String(get("lead:agent")) : ""} options={leadAgentOptions} onChange={(val) => set("lead:agent", val)} />
                <p className="text-xs text-muted-foreground">A named agent of this project's organization, or the project's own agent.</p>
              </div>
              <div className="space-y-1.5">
                <Label className="text-sm font-semibold">Work it finds</Label>
                <Choose id="ps-lead-may" name="ps-lead-may" label="Work it finds" variant="field" className="w-full max-w-xs"
                  value={String(get("lead:may") ?? "make")} options={mayOptions} onChange={(val) => set("lead:may", val)} />
              </div>
              <div className="space-y-1.5">
                <Label htmlFor="ps-lead-wakes" className="text-sm font-semibold">Max wake-ups per day</Label>
                <Input id="ps-lead-wakes" type="number" min={1} max={200} className="max-w-36 font-mono text-sm" value={String(get("lead:wakes") ?? 24)} onChange={(e) => set("lead:wakes", e.target.value)} />
                <p className="text-xs text-muted-foreground">Limit on how many times project updates may wake the coordinator per day (1 to 200).</p>
              </div>
              {lead ? (
                <div className="flex flex-wrap gap-2 pt-1">
                  <Button id="ps-lead-open" type="button" variant="outline" size="sm" className="wb-press rounded-full" onClick={() => go(`task-${lead.id}`)}>Open its conversation</Button>
                  {project.lead_on === 1 ? (
                    <Button id="ps-lead-new" type="button" variant="ghost" size="sm" className="wb-press rounded-full"
                      onClick={async () => {
                        if (await act(() => api("POST", `/api/projects/${projectId}/coordinator`, { new: true }), "A new conversation started; the old one stays as a quick chat.")) {
                          await loadState().catch(() => {});
                        }
                      }}>New conversation</Button>
                  ) : null}
                </div>
              ) : null}
              {errors["lead:on"] || errors["lead:agent"] || errors["lead:may"] || errors["lead:wakes"] ? (
                <p role="alert" className="text-xs font-medium text-destructive">{errors["lead:on"] || errors["lead:agent"] || errors["lead:may"] || errors["lead:wakes"]}</p>
              ) : null}
            </SectionCard>
          ) : null}

          {resolved === "checks" ? (
            <>
              <SectionCard id="ps-setup" title="Setup before the agent starts" body="Runs on a task's work copy before the agent starts in a new sandbox, with no network and no sign-in.">
                <div className="space-y-1.5" data-key="task_setup">
                  <Label htmlFor="ps-setup-command" className="text-sm font-semibold">Setup command</Label>
                  <Input id="ps-setup-command" className="max-w-lg font-mono text-sm" value={String(get("setup:command") ?? "")} placeholder="e.g. npm ci (none)" autoComplete="off" spellCheck={false} onChange={(e) => set("setup:command", e.target.value)} />
                  <p className="text-xs text-muted-foreground">Installs packages before the first turn so the agent need not ask for them. Empty: none.</p>
                  {errors["setup:command"] ? <p role="alert" className="text-xs font-medium text-destructive">{errors["setup:command"]}</p> : null}
                </div>
              </SectionCard>
              <SectionCard id="ps-check" title="Check after each turn" body="Runs inside a sandbox with no network and no sign-in on each task's commit. Nothing is merged or refused because of it.">
                <div className="space-y-1.5" data-key="check.command">
                  <Label htmlFor="ps-check-command" className="text-sm font-semibold">Check command</Label>
                  <Input id="ps-check-command" className="max-w-lg font-mono text-sm" value={String(get("check:command") ?? "")} placeholder="e.g. make test (none)" autoComplete="off" spellCheck={false} onChange={(e) => set("check:command", e.target.value)} />
                  <p className="text-xs text-muted-foreground">Any command that exits 0 when the work is fine. Leave empty for no check.</p>
                </div>
                <div className="space-y-1.5" data-key="check.prepare">
                  <Label htmlFor="ps-check-prepare" className="text-sm font-semibold">Prepare first</Label>
                  <Input id="ps-check-prepare" className="max-w-lg font-mono text-sm" value={String(get("check:prepare") ?? "")} placeholder="e.g. npm ci (none)" autoComplete="off" spellCheck={false} onChange={(e) => set("check:prepare", e.target.value)} />
                  <p className="text-xs text-muted-foreground">Runs before the check. If it fails, the check could not run (distinct from failing).</p>
                </div>
                <div className="space-y-1.5" data-key="check.carry">
                  <Label htmlFor="ps-check-carry" className="text-sm font-semibold">Folders it needs from the work</Label>
                  <Input id="ps-check-carry" className="max-w-lg font-mono text-sm" value={String(get("check:carry") ?? "")} placeholder="e.g. node_modules (none)" autoComplete="off" spellCheck={false} onChange={(e) => set("check:carry", e.target.value)} />
                  <p className="text-xs text-muted-foreground">Ignored folders carried from the task's work copy, separated by commas.</p>
                </div>
                <div className="flex items-start justify-between gap-4" data-key="check.when">
                  <div>
                    <Label htmlFor="ps-check-asked" className="text-sm font-semibold">Run manually only</Label>
                    <p className="mt-0.5 text-xs text-muted-foreground">Off: runs automatically after each turn that commits work. On: runs only when you press Run the check on a task.</p>
                  </div>
                  <Switch id="ps-check-asked" checked={get("check:when") === "asked"} onCheckedChange={(on) => set("check:when", on ? "asked" : "turn")} aria-label="Run the check only when asked" />
                </div>
                <div className="space-y-1.5" data-key="check.fix">
                  <Label className="text-sm font-semibold">Send a failure back to the agent</Label>
                  <Choose id="ps-check-fix" name="ps-check-fix" label="Send a failure back to the agent" variant="field" className="w-full max-w-xs"
                    value={String(get("check:fix") ?? "2")}
                    options={["0", "1", "2", "3", "4", "5"].map((n): Option => [n, n === "0" ? "Never" : n === "1" ? "Once" : `${n} times`, ""])}
                    onChange={(val) => set("check:fix", val)} />
                  <p className="text-xs text-muted-foreground">Sends failed test names and output back to the agent automatically; your own message resets the count.</p>
                </div>
                <div className="flex items-start justify-between gap-4" data-key="check.nested">
                  <div>
                    <Label htmlFor="ps-check-nested" className="text-sm font-semibold">It starts sandboxes of its own</Label>
                    <p className="mt-0.5 text-xs text-muted-foreground">Allows bubblewrap, containers, or sandboxed browsers inside the check (still no network or sign-in). Turn on only if needed.</p>
                  </div>
                  <Switch id="ps-check-nested" checked={Boolean(get("check:nested"))} onCheckedChange={(on) => set("check:nested", on)} aria-label="The check starts sandboxes of its own" />
                </div>
                <div className="flex items-start justify-between gap-4" data-key="check.ci">
                  <div>
                    <Label htmlFor="ps-check-ci" className="text-sm font-semibold">Run it in the project's CI on GitHub</Label>
                    <p className="mt-0.5 text-xs text-muted-foreground">Pushes commits to <span className="font-mono">workroom-check/*</span>, reads checks via <span className="font-mono">gh</span>, then deletes the branch. Runs outside Workroom's sandbox with network—give those branches no secrets. Changes to <span className="font-mono">.github/</span> are not pushed.</p>
                  </div>
                  <Switch id="ps-check-ci" checked={Boolean(get("check:ci"))} onCheckedChange={(on) => set("check:ci", on)} aria-label="Run the check in the project's CI on GitHub" />
                </div>
                <div className="flex items-start justify-between gap-4" data-key="check.browsers">
                  <div>
                    <Label htmlFor="ps-check-browsers" className="text-sm font-semibold">It uses a browser</Label>
                    <p className="mt-0.5 text-xs text-muted-foreground">Shows the check this machine's Playwright browsers (read-only) and fonts for page tests.</p>
                  </div>
                  <Switch id="ps-check-browsers" checked={Boolean(get("check:browsers"))} onCheckedChange={(on) => set("check:browsers", on)} aria-label="The check uses a browser" />
                </div>
                {errors["check:command"] || errors["check:prepare"] || errors["check:carry"] || errors["check:when"] || errors["check:fix"] || errors["check:nested"] || errors["check:browsers"] || errors["check:ci"] ? (
                  <p role="alert" className="text-xs font-medium text-destructive">{errors["check:command"] || errors["check:prepare"] || errors["check:carry"] || errors["check:when"] || errors["check:fix"] || errors["check:nested"] || errors["check:browsers"] || errors["check:ci"]}</p>
                ) : null}
              </SectionCard>
              <SectionCard id="ps-after" title="After Finish" body={`Runs once you finish a task and its work is merged into ${project.base_branch || "the base branch"}.`}>
                <Callout tone="amber" title="Runs outside the sandbox" body="This command runs directly on this machine with your own permissions and environment after you press Finish." />
                <div className="space-y-1.5">
                  <Label htmlFor="ps-after-command" className="text-sm font-semibold">Command after Finish</Label>
                  <Input id="ps-after-command" className="max-w-lg font-mono text-sm" value={String(get("after:command") ?? "")} placeholder="e.g. make deploy (none)" autoComplete="off" spellCheck={false} onChange={(e) => set("after:command", e.target.value)} />
                  <p className="text-xs text-muted-foreground">Given WORKROOM_TASK, WORKROOM_BRANCH, WORKROOM_BASE, WORKROOM_MERGE_COMMIT, and WORKROOM_PROJECT. Empty: nothing runs.</p>
                  {errors["after:command"] ? <p role="alert" className="text-xs font-medium text-destructive">{errors["after:command"]}</p> : null}
                </div>
              </SectionCard>
            </>
          ) : null}

          {resolved === "permissions" ? (
            <>
              <SectionCard title="Rules" body="Override global rules for this project only. Stricter rules take effect immediately.">
                {ruleRows.map(renderTomlRow)}
              </SectionCard>
              <SectionCard title="Network" body="Override which sites agents on this project may reach through the proxy.">
                {netRows.map(renderTomlRow)}
              </SectionCard>
              <SectionCard title="Tool & reference folders" body="Static read-only folder overrides for every task in this project.">
                {folderRows.map(renderTomlRow)}
                {advRows.length ? (
                  <details id="ps-agent-advanced" className="border-t pt-4" open={advIsOpen}>
                    <summary className="cursor-pointer text-sm font-semibold text-muted-foreground hover:text-foreground"
                      onClick={(e) => { e.preventDefault(); setAdvOpen(!advIsOpen); }}>Advanced: agent program &amp; ACP overrides</summary>
                    <p className="mt-1 text-xs text-muted-foreground">These replace the underlying program, binary path, or ACP startup flags for this project. To pick a default agent, model, or thinking level for new tasks, use <strong>Defaults for new tasks</strong>.</p>
                    <div className="mt-4 space-y-5">{advRows.map(renderTomlRow)}</div>
                  </details>
                ) : null}
              </SectionCard>
              <SectionCard id="ps-shares" title="Shared folders" body="Folders every task of this project may read at /opt/ref/NAME. Applied immediately (does not change Before you start).">
                <div className="legacy"><SharedFolders id="ps-share-list" projectId={projectId} st={st} /></div>
              </SectionCard>
              <SectionCard id="ps-allowed" title="Always allowed in this project" body="Your 'always allow' answers for every task of this project. Deny rules above still win. Changes apply immediately.">
                {(v.allowed ?? []).length ? (
                  <ul className="divide-y">
                    {(v.allowed ?? []).map((r: any) => (
                      <li key={r.id} data-rule={r.id} className="allowed-row flex flex-wrap items-center gap-3 py-2.5 first:pt-0 last:pb-0">
                        <span className="min-w-0 flex-1 font-mono text-xs">{r.words}</span>
                        <span className="allowed-when font-mono text-[11px] text-muted-foreground"
                          title={r.until_ts ? `Given ${dateTime(r.created_ts)}; it lapses ${dateTime(r.until_ts)} and then asks again` : `Given ${dateTime(r.created_ts)}; it holds until you take it back`}>
                          {r.until_ts ? `until ${new Date(r.until_ts * 1000).toLocaleDateString(undefined, { month: "short", day: "numeric" })}` : ago(r.created_ts)}
                        </span>
                        <Button type="button" variant="outline" size="sm" className="allowed-remove wb-press rounded-full" onClick={async () => {
                          const ok = await act(() => api("POST", `/api/projects/${projectId}/rules/${r.id}/remove`, {}), "Taken back: those requests ask again.");
                          if (ok) await load();
                        }}>Take back</Button>
                      </li>
                    ))}
                  </ul>
                ) : <p className="text-sm text-muted-foreground">Nothing yet. Answer a request with “Always allow … in this project” and it appears here.</p>}
              </SectionCard>
            </>
          ) : null}

          {resolved === "pause" ? (
            <SectionCard id="ps-pause" title="Pause or archive" body="Lifecycle actions apply immediately after confirmation. Folder, branches, and conversations are always kept.">
              <div className="flex flex-wrap gap-3">
                <Button id="ps-pause-toggle" type="button" variant="outline" className="wb-press rounded-full" onClick={() => void pauseToggle()}>
                  {paused ? <><Play />Resume</> : <><Pause />Pause</>}
                </Button>
                <Button id="ps-archive-toggle" type="button" variant="outline" className="wb-press rounded-full" onClick={() => void archiveToggle()}>
                  {archived ? <><ArchiveRestore />Unarchive</> : <><Archive />Archive</>}
                </Button>
              </div>
              <p className="text-xs text-muted-foreground">Paused stops running turns and blocks new work until resumed. Archived also hides the project and its tasks from the side column.</p>
            </SectionCard>
          ) : null}

          {showKeys ? (
            <SectionCard id="ps-file" title="Config file details" body="Where this project's settings and working copies live on disk.">
              <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-2 text-xs">
                <dt className="text-muted-foreground">Project folder</dt><dd className="break-all font-mono">{v.path}</dd>
                <dt className="text-muted-foreground">TOML section</dt><dd className="break-all font-mono">{v.file ? `${v.file} · [projects."${v.path}"]` : "none yet"}</dd>
                <dt className="text-muted-foreground">Worktrees</dt><dd className="break-all font-mono">{v.worktrees ?? ""}</dd>
                <dt className="text-muted-foreground">Terminal</dt><dd className="font-mono">workroom config project DIR set KEY VALUE</dd>
              </dl>
            </SectionCard>
          ) : null}
        </div>
        <SaveBar id="ps-save-bar" count={dirtyKeys.length} busy={saving} error={saveErr} onSave={() => void saveAll()} onDiscard={discard} />
        {confirmDialog}
      </Page>
    </div>
  );
}
