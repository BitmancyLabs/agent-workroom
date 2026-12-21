// Global Settings as a full kit page (#settings / #settings/:section), replacing the legacy modal dialog.
// All server/config edits batch into a single sticky Save / Discard bar (Vercel/Discord pattern); browser-local
// preferences (Theme, Notifications) apply immediately.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useMemo, useState } from "react";
import { Button } from "@/components/ui/button";
import { ErrorState, LoadingRows } from "@/components/workbench/load-state";
import { ConsentNote } from "@/components/app/consent";
import { api } from "../lib/api";
import { loadConsent } from "../lib/consent";
import { loadState, useAppState } from "../lib/appState";
import { queryClient } from "../lib/query";
import { go, place, replace, useRoute } from "../lib/route";
import { setTheme, themeChoice, type Theme } from "../lib/theme";
import { notifyOn, turnNotifyOff, turnNotifyOn } from "../shell/notify";
import { toast } from "../shell/toast";
import { openSetup } from "../views/Setup";
import { Page } from "./Page";
import { Callout, MobileSectionStrip, ruleMeans, SaveBar, SectionCard, SettingFieldRow } from "./settings-kit";
import { defaultOf, GLOBAL_SETTINGS_NAV, openProjectSettings, reachLines } from "./settings-meta";

const AGENT_ADVANCED_KEYS = new Set(["agent.kinds", "agent.default", "agent.program", "agent.args", "agent.login_file", "agent.quiet_minutes", "agent.warm_minutes"]);

const BY_WORDS: Record<string, (r: any) => string> = {
  flag: (r) => `given with --${r.key} at the start`,
  environment: (r) => `from ${r.variable}`,
  file: () => "set in the settings file",
  default: () => "default",
};

let restarting = false;
function RestartBar({ waiting }: { waiting: number }) {
  const [busy, setBusy] = useState(restarting);
  const [said, setSaid] = useState<{ text: string; bad: boolean } | null>(null);
  if (!waiting && !busy) return null;
  const restart = async () => {
    setBusy(true); restarting = true; setSaid({ text: "Restarting…", bad: false });
    let r: any;
    try { r = await api("POST", "/api/restart", {}); }
    catch (e) { restarting = false; setBusy(false); setSaid({ text: (e as Error).message, bad: true }); return; }
    const next = new URL(location.href);
    if (r.port && String(r.port) !== (next.port || (next.protocol === "https:" ? "443" : "80"))) {
      next.port = String(r.port);
      setTimeout(() => (location.href = next.href), 4000);
      return;
    }
    await new Promise((ok) => setTimeout(ok, 1200));
    for (let i = 0; i < 120; i++) {
      const up = await fetch("/api/state").then((x) => x.ok || x.status === 401).catch(() => false);
      if (up) { location.reload(); return; }
      await new Promise((ok) => setTimeout(ok, 500));
    }
    restarting = false;
    setSaid({ text: "Workroom did not come back. Look where it runs (its terminal or its service).", bad: false });
  };
  const words = said?.text ?? `Where the page is served from changed. ${waiting === 1 ? "It is" : "These are"} used from the next start of Workroom; everything else applies without a restart.`;
  return (
    <Callout id="settings-restart" tone={said?.bad ? "amber" : "muted"} title="Restart required" body={words}
      action={<Button type="button" size="sm" className="rb-go wb-press rounded-full" disabled={busy} onClick={() => void restart()}>Restart Workroom</Button>} />
  );
}

/** Browser-local preferences (Theme, Notifications): applied immediately. */
function BrowserCard() {
  const [theme, setThemeNow] = useState<Theme>(themeChoice());
  const [notify, setNotify] = useState(notifyOn());
  const seg = (key: string, label: string, help: string, choices: [string, string][], current: string, pick: (v: string) => void, note?: string | null) => (
    <div className="space-y-2" data-key={key}>
      <div className="text-sm font-semibold">{label}</div>
      <p className="text-xs text-muted-foreground">{help}</p>
      <div className="inline-flex max-w-full flex-wrap rounded-2xl border bg-muted/40 p-0.5 sm:rounded-full" role="group" aria-label={label}>
        {choices.map(([v, words]) => (
          <button key={v} type="button" data-value={v} data-fid={`browser:${key}:${v}`} aria-pressed={current === v}
            onClick={() => { if (current !== v) pick(v); }}
            className={`wb-press h-8 rounded-full px-3 text-xs font-medium transition-colors duration-(--wb-dur-micro) focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring sm:px-3.5 ${current === v ? "bg-background text-foreground shadow-sm" : "text-muted-foreground hover:text-foreground"}`}>
            {words}
          </button>
        ))}
      </div>
      <p className="font-mono text-[11px] text-muted-foreground">Kept in this browser · applies immediately</p>
      {note ? <p className="text-xs text-wb-s-amber">{note}</p> : null}
    </div>
  );
  return (
    <SectionCard title="This browser" body="Stored only in this browser. Changes apply right away.">
      {seg("browser.theme", "Theme", "Light or dark, or match your system setting.", [["system", "As the system"], ["light", "Light"], ["dark", "Dark"]], theme,
        (v) => { setTheme(v as Theme); setThemeNow(v as Theme); })}
      {typeof Notification !== "undefined" ? seg("browser.notify", "Notifications", "A browser notification when an agent waits on you and this page is not in view.", [["off", "Off"], ["on", "On"]], notify ? "on" : "off",
        (v) => { (v === "on" ? turnNotifyOn() : Promise.resolve(turnNotifyOff())).catch((e) => toast(e.message, true)).finally(() => setNotify(notifyOn())); },
        Notification.permission === "denied" ? "This browser blocks notifications from this page: allow them in its site settings." : null) : null}
    </SectionCard>
  );
}

function ReachCard() {
  const st = useAppState();
  const lines = reachLines(st);
  if (!lines.length) return null;
  return (
    <SectionCard id="settings-reach" title="What each account reaches now" body="The allow-list above applies to accounts without a dedicated server. Model servers and API keys reach only their own endpoint.">
      <ul className="space-y-1.5 text-sm">
        {lines.map((l) => <li key={l.word} data-word={l.word} className="text-muted-foreground">{l.text}</li>)}
      </ul>
    </SectionCard>
  );
}

function ProjectsOwnCard({ labelOf }: { labelOf: (key: string) => string }) {
  const st = useAppState();
  const projects: any[] = st?.projects ?? [];
  return (
    <SectionCard title="Projects" body="Each project stays in its own folder. Workroom keeps working copies in the data folder under worktrees.">
      {!projects.length ? <p className="text-sm text-muted-foreground">No projects yet.</p> : (
        <ul className="divide-y">
          {projects.map((p) => {
            const own: string[] = p.own_settings ?? [];
            return (
              <li key={p.id} data-project={p.id} className="flex flex-wrap items-start justify-between gap-3 py-3 first:pt-0 last:pb-0">
                <div className="min-w-0 flex-1">
                  <div className="truncate text-sm font-semibold">{p.name ?? p.path}</div>
                  <div className="truncate font-mono text-xs text-muted-foreground" title={p.path}>{p.path}</div>
                  <div className="mt-0.5 text-xs text-muted-foreground">
                    {own.length ? `Overrides: ${own.map(labelOf).join(", ")}.` : "Inherits all global settings."}
                  </div>
                </div>
                <Button type="button" variant="outline" size="sm" data-open-project={p.id} className="wb-press rounded-full" onClick={() => openProjectSettings(p.id)}>
                  Project settings
                </Button>
              </li>
            );
          })}
        </ul>
      )}
    </SectionCard>
  );
}

export default function SettingsPage() {
  const route = useRoute();
  const st = useAppState();
  const requested = route.path[0] || "general";
  const section = GLOBAL_SETTINGS_NAV.some((p) => p.id === requested) ? requested : "general";
  const setSection = (s: string) => replace(place("settings", [s]));

  const [v, setV] = useState<any>(null);
  const [loadErr, setLoadErr] = useState<string | null>(null);
  const [draft, setDraft] = useState<Record<string, string | null>>({});
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [saveErr, setSaveErr] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [showKeys, setShowKeys] = useState(false);
  const [agentAdvOpen, setAgentAdvOpen] = useState<boolean | null>(null);

  const load = async () => {
    setLoadErr(null);
    try { setV(await api("GET", "/api/settings")); }
    catch (e) { setLoadErr((e as Error).message); }
  };
  useEffect(() => { void load(); }, []);

  const dirtyKeys = useMemo(() => {
    if (!v) return [];
    return Object.keys(draft).filter((k) => {
      const r = v.settings.find((x: any) => x.key === k);
      return r && draft[k] !== r.file_value;
    });
  }, [draft, v]);

  const setDraftValue = (key: string, val: string | null) => {
    setSaveErr(null);
    setErrors((e) => { if (!e[key]) return e; const n = { ...e }; delete n[key]; return n; });
    setDraft((d) => {
      const r = v?.settings?.find((x: any) => x.key === key);
      if (r && val === r.file_value) { const n = { ...d }; delete n[key]; return n; }
      return { ...d, [key]: val };
    });
  };

  const discard = () => { setDraft({}); setErrors({}); setSaveErr(null); };

  const saveAll = async () => {
    if (!v || !dirtyKeys.length || saving) return;
    setSaving(true); setSaveErr(null);
    const nextErrors: Record<string, string> = {};
    const remaining: Record<string, string | null> = {};
    let latest = v;
    let savedAny = false;
    for (const key of dirtyKeys) {
      const val = draft[key];
      try {
        latest = await api("POST", "/api/settings", val === null ? { key, unset: true } : { key, value: val });
        savedAny = true;
      } catch (e) {
        nextErrors[key] = (e as Error).message;
        remaining[key] = val;
      }
    }
    setV(latest);
    setDraft(remaining);
    setErrors(nextErrors);
    if (Object.keys(nextErrors).some((k) => AGENT_ADVANCED_KEYS.has(k))) setAgentAdvOpen(true);
    setSaving(false);
    if (savedAny) {
      void loadState().catch(() => {});
      void loadConsent(false).catch(() => {});
      void queryClient.invalidateQueries();
    }
    const errCount = Object.keys(nextErrors).length;
    if (errCount) setSaveErr(`${errCount} ${errCount === 1 ? "setting" : "settings"} could not be saved. See below.`);
    else if (savedAny) toast("Settings saved.");
  };

  if (loadErr) {
    return (
      <Page title="Settings" purpose="Global defaults that apply to every project.">
        <ErrorState name="settings" body={loadErr} onRetry={() => void load()} />
      </Page>
    );
  }
  if (!v) {
    return (
      <Page title="Settings" purpose="Global defaults that apply to every project.">
        <LoadingRows rows={5} label="Loading settings" />
      </Page>
    );
  }

  const newWork = (st?.kinds ?? []).find((k: any) => k.default && !k.own);
  const defaultKind = (st?.kinds ?? []).find((k: any) => k.default);
  const kindNote = newWork ? `New work runs as ${newWork.name} (New work runs as, below). A task runs this login only when it is chosen for it.` : null;

  const renderRow = (r: any) => {
    const def = defaultOf(r);
    const wins = ["environment", "flag"].includes(r.by);
    const own = r.key in draft ? draft[r.key] : r.file_value;
    const shown = own ?? (wins ? r.value : r.choices ? def : r.value ?? def);
    const row = r.key === "agent.kinds" && !wins
      ? { ...r, options: v.agent_choices, own_kind: v.settings.find((x: any) => x.key === "agent.kind")?.value || "claude" }
      : r;
    return (
      <SettingFieldRow key={r.key} r={row} scope={{
        id: "all",
        own,
        dirty: dirtyKeys.includes(r.key),
        inherited: wins ? r.value : r.value ?? def,
        readonly: !r.page_can_change,
        overridden: wins,
        from: BY_WORDS[r.by]?.(r) ?? r.by,
        resetWords: "Reset to default",
        unsetWords: def ? `Default (${def})` : "Default",
        means: ruleMeans(r.key, shown),
        note: !r.page_can_change ? `Changed in a terminal: workroom config set ${r.key} VALUE`
          : wins && r.file_value !== null ? `The file says "${r.file_value}", but ${r.by === "flag" ? `--${r.key}` : r.variable} wins over it.`
          : wins ? `${r.by === "flag" ? `--${r.key}` : r.variable} decides this, over the file.`
          : r.key === "agent.kind" ? kindNote : null,
        error: errors[r.key] ?? null,
        showKeys,
        onChange: (val) => setDraftValue(r.key, val),
      }} />
    );
  };

  const rowsOf = (sec: string) => v.settings.filter((r: any) => r.section === sec);
  const agentPrimary = rowsOf("agent").filter((r: any) => !AGENT_ADVANCED_KEYS.has(r.key));
  const agentAdv = rowsOf("agent").filter((r: any) => AGENT_ADVANCED_KEYS.has(r.key));
  const agentAdvNeedsOpen = agentAdv.some((r: any) => !!errors[r.key] || dirtyKeys.includes(r.key) || ["environment", "flag"].includes(r.by));
  const agentAdvIsOpen = agentAdvOpen ?? agentAdvNeedsOpen;
  const overridden = v.settings.filter((r: any) => ["environment", "flag"].includes(r.by));
  const waiting = v.settings.filter((r: any) => r.restart).length;
  const labelOf = (k: string) => v.settings.find((r: any) => r.key === k)?.label ?? k;
  const sectionTitle = (id: string) => GLOBAL_SETTINGS_NAV.find((p) => p.id === id)?.label ?? id;

  return (
    <div id="settings-page" className="contents">
      <Page
        title="Settings"
        purpose="Global defaults that apply to every project. Each project can override rules, network, and folders in its own settings."
        actions={
          <div className="flex flex-wrap items-center gap-2">
            <Button id="settings-details-toggle" variant="outline" size="sm" className="wb-press rounded-full" aria-pressed={showKeys} onClick={() => setShowKeys((x) => !x)}>
              {showKeys ? "Hide config keys" : "Show config keys"}
            </Button>
            <Button id="setup-open" variant="ghost" size="sm" className="wb-press rounded-full" onClick={() => openSetup()}>
              Run setup again
            </Button>
          </div>
        }
      >
        <MobileSectionStrip id="settings-mobile-nav" pages={GLOBAL_SETTINGS_NAV} active={section} onOpen={setSection} />
        <RestartBar waiting={waiting} />
        <ConsentNote id="settings-consent" needed={!!v.consent_needed} />
        {v.problem ? <Callout tone="amber" title="Settings file cannot be used" body={v.problem} /> : null}

        <div className="space-y-4 pb-24">
          {section === "general" ? (
            <>
              <BrowserCard />
              <SectionCard title="Git & workspace" body="How Workroom interacts with your repositories when tasks start.">
                {rowsOf("general").map(renderRow)}
              </SectionCard>
            </>
          ) : null}

          {section === "rules" ? (
            <SectionCard title="Default rules" body="What agents may do without asking. Stricter rules take effect immediately; looser rules apply on the next turn.">
              <Callout id="settings-rules-guide" title="How Rules, Mode, and Always allowed work together"
                body={<><strong>Deny</strong> always wins. When file edits are set to <strong>Ask</strong>, a task’s mode can let edits go freely inside the sandbox. Commands that only read follow their own rule below. Any <strong>Always allowed</strong> grant fills in on top of Ask rules.</>} />
              {rowsOf("rules").map(renderRow)}
            </SectionCard>
          ) : null}

          {section === "network" ? (
            <>
              <SectionCard title="Network allow-list" body="Every sandboxed session routes outbound traffic through a proxy. Everything not listed is refused.">
                {rowsOf("network").map(renderRow)}
              </SectionCard>
              <ReachCard />
            </>
          ) : null}

          {section === "agent" ? (
            <>
              <SectionCard title="Agents & accounts" body="Accounts, API keys, and local model servers live on the Accounts page.">
                <Callout id="settings-accounts-callout" title="Accounts & default agent"
                  body={<>{defaultKind ? <>New work runs as <strong>{defaultKind.name}</strong>. </> : null}Add logins, API keys, or local model servers — and pick which agents are offered or default — on the Accounts page.</>}
                  action={<Button id="settings-open-accounts" type="button" variant="outline" size="sm" className="wb-press rounded-full" onClick={() => go("accounts")}>Open Accounts</Button>} />
                {agentPrimary.map(renderRow)}
              </SectionCard>
              <SectionCard title="Advanced agent settings" body="Offered agents, custom binary paths, ACP flags, sign-in file, and turn timing.">
                <details id="settings-agent-advanced" open={agentAdvIsOpen}>
                  <summary className="cursor-pointer text-sm font-semibold text-muted-foreground hover:text-foreground"
                    onClick={(e) => { e.preventDefault(); setAgentAdvOpen(!agentAdvIsOpen); }}>
                    {agentAdvIsOpen ? "Hide advanced settings" : "Show advanced settings"}
                  </summary>
                  <div className="mt-4 space-y-5">{agentAdv.map(renderRow)}</div>
                </details>
              </SectionCard>
            </>
          ) : null}

          {section === "automation" ? (
            <SectionCard title="Automation" body="Control whether workflows can start work on a schedule or from webhooks.">
              {rowsOf("automation").map(renderRow)}
            </SectionCard>
          ) : null}

          {section === "advanced" ? (
            <>
              <SectionCard title="Server & storage" body="Where the page listens, HTTPS, data folder, and daily backups.">
                {rowsOf("advanced").map(renderRow)}
                <div className="border-t pt-4">
                  <div className="text-sm font-semibold">Settings file</div>
                  <p className="mt-0.5 text-xs text-muted-foreground">Every setting here and each project’s overrides live in one TOML file.</p>
                  <div className="mt-1 break-all font-mono text-xs text-foreground">{v.file ?? "None: set HOME or WORKROOM_CONFIG."}</div>
                </div>
              </SectionCard>
              <ProjectsOwnCard labelOf={labelOf} />
              <SectionCard title="Decided by the environment" body="Environment variables or start flags currently overriding the settings file.">
                {overridden.length ? (
                  <ul className="divide-y" id="settings-env-list">
                    {overridden.map((r: any) => (
                      <li key={r.key} data-env-key={r.key} className="flex flex-wrap items-center justify-between gap-2 py-2.5 first:pt-0 last:pb-0 text-sm">
                        <span className="min-w-0 flex-1">
                          <strong>{r.label ?? r.key}</strong>{" "}
                          <span className="font-mono text-xs text-muted-foreground">{r.by === "flag" ? `--${r.key}` : r.variable}</span>
                          {r.value !== null && r.value !== undefined && r.value !== "" ? <>{" = "}<span className="font-mono text-xs">{r.value}</span></> : null}
                        </span>
                        <button type="button" className="text-xs font-medium text-primary hover:underline" onClick={() => setSection(r.section)}>
                          {`See in ${sectionTitle(r.section)}`}
                        </button>
                      </li>
                    ))}
                  </ul>
                ) : <p className="text-sm text-muted-foreground">None: every setting comes from the settings file or its default.</p>}
              </SectionCard>
            </>
          ) : null}
        </div>
        <SaveBar id="settings-save-bar" count={dirtyKeys.length} busy={saving} error={saveErr} onSave={() => void saveAll()} onDiscard={discard} />
      </Page>
    </div>
  );
}
