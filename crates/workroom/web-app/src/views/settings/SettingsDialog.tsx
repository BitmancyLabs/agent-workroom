// Settings, and a project's own settings. The settings file, as the server reads it now, in sections a person reads: a
// plain label and one line of help first, the file's own key small beneath, and the control that fits the setting
// (Allow / Ask / Deny for a rule, a list for places and folders, a box for a name). A change saves at once and says
// "Saved" beside itself, with when it is used: a rule at once, the rest from an agent's next turn. Only where the page
// is served from waits for a restart, gathered in one bar with a Restart button. A change that lets agents do more
// than "Before you start" said when it was accepted is said in a bar of its own, which opens it. Errors are shown on
// the row that caused them.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useState } from "react";
import { ConsentNote } from "@/components/app/consent";
import { WaitingDialog } from "@/components/app/fetched";
import { api } from "../../lib/api";
import { loadState, useAppState } from "../../lib/appState";
import { openOrgOf, useHere } from "../../lib/here";
import { ScopeLine, useScope } from "@/components/app/scope";
import { byId, hide, onShown } from "../../lib/overlay";
import { go } from "../../lib/route";
import { GONE_WORDS, restartWorkroom } from "../../lib/restart";
import { CHOICE_WORDS, RULE_WORDS } from "../../lib/settingWords";
import { LevelsPicture } from "../Levels";
import { setTheme, themeChoice, type Theme } from "../../lib/theme";
import { notifyOn, turnNotifyOff, turnNotifyOn } from "../../shell/notify";
import { toast } from "../../lib/toast";
import { openProjectSettings, queueSection, queueSettings, settingsFns, settingsN } from "../../lib/openSettings";
import { finds, rowsFound, wordsOf } from "../../lib/settingsFind";
import { NothingFound, SettingsSearch } from "@/components/app/settings-search";
import { SettingsChanges } from "../SettingsChanges";
import { afterSave, closeSettings, Unusable } from "./bothWindows";
import { defaultOf, SettingRow, useSaver, type Scope } from "./controls";
import { COPIES_WORDS, DatabaseCopies } from "./DatabaseCopies";
import { KEYBOARD, KeyboardRows, keysFound } from "./Keyboard";
import { NAME_WORDS, NameRow } from "./NameRow";
import { putCodeAway, SIGNING_IN, SIGNING_IN_WORDS, SigningIn, useNewCode } from "./SigningIn";
import { REACH_WORDS, reachLines, ReachRows } from "./Reach";
import { WebSearchSetting } from "./SearchAccount";

// Start Workroom again from the page. While an agent or a check is at work the restart waits for them, and the line
// under the page's top bar says for which (shell/Restarting.tsx); with none, the page loads again on the new start.
let restarting = false;
function RestartBar({ id, waiting }: { id: string; waiting: number }) {
  const planned = !!useAppState()?.restart?.waiting;
  const [busy, setBusy] = useState(restarting);
  const [said, setSaid] = useState<{ text: string; bad: boolean } | null>(null);
  const restart = async () => {
    setBusy(true); restarting = true; setSaid({ text: "Restarting…", bad: false });
    let bad = "";
    try {
      const how = await restartWorkroom();
      if (how === "loading") return;
      if (how === "gone") bad = GONE_WORDS;
      else await loadState().catch(() => {});
    } catch (e) { bad = (e as Error).message; }
    restarting = false; setBusy(false); setSaid(bad ? { text: bad, bad: true } : null);
  };
  const words = said?.text ?? (planned ? "Workroom restarts once running commands have ended. The line at the top of the page says what it waits for."
    : `Where the page is served from changed. ${waiting === 1 ? "It is" : "These are"} used from the next start of Workroom; everything else is used without one.`);
  return (
    <div id={id} className="restart-bar" hidden={!waiting && !busy}>
      <span className={`rb-text${said?.bad ? " bad-text" : ""}`}>{words}</span>
      <button className="rb-go primary" type="button" disabled={busy || planned} onClick={() => void restart()}>Restart Workroom</button>
    </div>
  );
}

// The projects, each with its folder and what it sets of its own, and a way to its settings. Settings that are not
// a project's own are every project's.
function ProjectsOwn({ onOpen, labelOf }: { onOpen: (id: number) => void; labelOf: (key: string) => string }) {
  const count = useAppState()?.projects?.length ?? 0;
  const here = useHere();
  const scope = useScope();
  const projects: any[] = scope.st?.projects ?? [];
  if (!count) return <p className="dim small">No projects yet.</p>;
  return (
    <>
    <div className="kit"><ScopeLine id="settings-projects-scope" scope={scope} more={count - (here?.projects.length ?? 0)} /></div>
    <ul className="plain own-list">{projects.map((p) => {
      const own: string[] = p.own_settings ?? [];
      return (
        <li key={p.id} data-project={p.id}>
          <div className="row"><b className="grow">{p.name || p.path}</b>
            <button type="button" className="link" data-open-project={p.id} onClick={() => onOpen(p.id)}>Settings of this project</button></div>
          <div className="mono small dim">{p.path}</div>
          <div className="small">{own.length ? `Its own: ${own.map(labelOf).join(", ")}. The rest as every project.` : "Nothing of its own: as every project."}</div>
        </li>
      );
    })}</ul>
    </>
  );
}

// Two choices kept in this browser, not in the settings file: the look, and notifications.
// The settings kept in this browser, as BrowserRows shows them: key, label and help, which the search reads too.
const BROWSER_SETTINGS: Record<string, [string, string]> = {
  "browser.theme": ["Look", "Light or dark, or as this device is set."],
  "browser.notify": ["Notifications", "A browser notification when an agent waits on you and this page is not in view."],
};
const browserKeys = () => Object.keys(BROWSER_SETTINGS).filter((k) => k !== "browser.notify" || typeof Notification !== "undefined");

function BrowserRows({ keys }: { keys: string[] }) {
  const [theme, setThemeNow] = useState<Theme>(themeChoice());
  const [notify, setNotify] = useState(notifyOn());
  const seg = (key: string, choices: [string, string][], current: string, pick: (v: string) => void, note?: string | null) => { const [label, help] = BROWSER_SETTINGS[key]; return !keys.includes(key) ? null : (
    <div className="setting" data-key={key}>
      <div className="setting-text"><div className="setting-label">{label}</div><div className="setting-help">{help}</div>
        <div className="setting-key">kept in this browser</div>{note ? <div className="setting-note">{note}</div> : null}</div>
      <div className="setting-control"><div className="seg setting-seg" role="group" aria-label={label}>
        {choices.map(([v, words]) => <button key={v} type="button" data-value={v} data-fid={`browser:${key}:${v}`} aria-pressed={String(current === v) as "true" | "false"} className={current === v ? "on" : undefined}
          onClick={() => { if (current !== v) pick(v); }}>{words}</button>)}</div></div>
    </div>
  ); };
  if (!keys.length) return null;
  return (
    <>
      <h3 className="settings-sub text-balance">This browser</h3>
      {seg("browser.theme", [["system", "As the system"], ["light", "Light"], ["dark", "Dark"]], theme,
        (v) => { setTheme(v as Theme); setThemeNow(v as Theme); })}
      {keys.includes("browser.notify") ? seg("browser.notify", [["off", "Off"], ["on", "On"]], notify ? "on" : "off",
        (v) => { (v === "on" ? turnNotifyOn() : Promise.resolve(turnNotifyOff())).catch((e) => toast(e.message, true)).finally(() => setNotify(notifyOn())); },
        Notification.permission === "denied" ? "This browser blocks notifications from this page: allow them in its site settings." : null) : null}
    </>
  );
}

// Where a second organization is made: with one, nothing else on the page speaks of them.
const ORGS_WORDS: [string, string] = ["Organizations", "A set of projects, agents, workflows and notes that is kept apart from the others, such as one for each business you run. With more than one, you switch between them at the top of the side column."];
// What the search finds in their place: a workspace is added on the same page, and nothing else in Settings says so.
const WORKSPACES_WORDS = "Add a workspace A part of an organization, such as marketing or research, to list its projects under. workspaces";
function OrgsRow({ workspaces }: { workspaces: boolean }) {
  const here = useHere();
  if (workspaces) return (
    <div className="setting">
      <div className="setting-text"><div className="setting-label">Workspaces</div><div className="setting-help">A part of an organization, such as marketing or research, to list its projects under. They are on the Organizations page.</div></div>
      <div className="setting-control"><button id="settings-workspaces" type="button" onClick={() => { hide("settings"); go("orgs"); }}>{here?.workspaces.length ? "Manage workspaces" : "Add a workspace"}</button></div>
    </div>
  );
  return (
    <div className="setting">
      <div className="setting-text"><div className="setting-label">{ORGS_WORDS[0]}</div><div className="setting-help">{ORGS_WORDS[1]}</div></div>
      <div className="setting-control"><button id="settings-orgs" type="button" onClick={() => { hide("settings"); go("orgs"); }}>{here && !here.many ? "Add a second one" : "Manage organizations"}</button></div>
    </div>
  );
}

// ------------------------------------------------------------------ every project's settings

const BY_WORDS: Record<string, (r: any) => string> = { flag: (r) => `given with --${r.key} at the start`, environment: (r) => `from ${r.variable}`, file: () => "set on this computer, in the settings file", default: () => "Workroom's default" };

export function SettingsDialog({ openSetup }: { openSetup: () => void }) {
  const [v, setV] = useState<any>(queueSettings);
  const [section, setSection] = useState(queueSection);
  const [n, setN] = useState(settingsN);
  const [typed, setTyped] = useState("");
  // A new backup code shows wherever the person is in here by then, also when Settings is opened once more meanwhile (`n`).
  // Once they go on, close Settings or pick another section, it is gone.
  const newCode = useNewCode();
  useEffect(() => { if (newCode) { setTyped(""); setSection(SIGNING_IN[0]); } }, [newCode, n]);
  useEffect(() => onShown(byId("settings"), () => { if (byId("settings")?.hidden) putCodeAway(); }), []);
  const toSection = (k: string) => { if (k !== SIGNING_IN[0]) putCodeAway(); setTyped(""); setSection(k); };
  const { marks, save } = useSaver();
  const st = useAppState();
  useEffect(() => {
    const fn = () => { setV(queueSettings); setN(settingsN); setSection(queueSection); setTyped(""); };
    settingsFns.add(fn);
    return () => { settingsFns.delete(fn); };
  }, []);
  if (!v) return <WaitingDialog id="settings" />;
  // New work runs as another account than the default login (agent.default): the default login's row says so, so the
  // two rows do not read as two answers to one question.
  const newWork = (st?.kinds ?? []).find((k: any) => k.default && !k.own);
  const kindNote = newWork ? `New work runs as ${newWork.name} (New work runs as, below). A task runs this login only when it is chosen for it.` : null;
  // While words are typed in the search, every section with something they find shows, with only that; else the one
  // picked on the left, whole.
  const words = wordsOf(typed), finding = words.length > 0;
  const titleOf = (k: string) => (k === "changes" ? "Changes" : v.sections.find((x: [string, string]) => x[0] === k)?.[1] ?? k);
  const webAccount = v.settings.find((x: any) => x.key === "web.account");
  const found = (k: string): any[] => rowsFound(words, v.settings.filter((r: any) => r.section === k && r.key !== "web.account"), (r: any) => (r.key === "web.search" ? [r.label, r.help, r.key, webAccount?.label ?? "", webAccount?.help ?? "", "web.account"] : [r.label, r.help, r.key]), [titleOf(k)]);
  const browserFound = browserKeys().filter((k) => finds(words, titleOf("general"), "This browser", k, ...BROWSER_SETTINGS[k]));
  const orgsFound = finds(words, titleOf("general"), ...ORGS_WORDS, WORKSPACES_WORDS), nameFound = finds(words, titleOf("general"), ...NAME_WORDS);
  const reachFound = reachLines(st).length > 0 && finds(words, titleOf("network"), REACH_WORDS), changesFound = finds(words, "Changes history record of the settings"), signingInFound = finds(words, ...SIGNING_IN_WORDS), extraFound = finds(words, titleOf("advanced"), "Settings file Projects of its own Decided by the environment", COPIES_WORDS);
  const keyRows = keysFound(words);
  const foundIn = (k: string): number => found(k).length + (k === "general" ? browserFound.length + (orgsFound ? 1 : 0) + (nameFound ? 1 : 0) : 0)
    + (k === KEYBOARD[0] ? keyRows.length : 0) + (k === SIGNING_IN[0] && signingInFound ? 1 : 0) + (k === "network" && reachFound ? 1 : 0) + (k === "changes" && changesFound ? 1 : 0) + (k === "advanced" && extraFound ? 1 : 0);
  const rows = (k: string) => found(k).map((r: any) => {
    const def = defaultOf(r);
    const wins = ["environment", "flag"].includes(r.by);
    const rule = RULE_WORDS[r.key]?.[1];
    const shown = r.file_value ?? (wins ? r.value : r.choices ? def : r.value ?? def);
    const scope: Scope = {
      id: "all", own: r.file_value, inherited: wins ? r.value : r.value ?? def, readonly: !r.page_can_change,
      from: BY_WORDS[r.by]?.(r) ?? r.by, source: r.by === "default" ? "builtin" : "computer", resetWords: "Reset to default", unsetWords: def ? `Default (${def})` : "Default",
      means: rule && shown && rule[shown] ? `${CHOICE_WORDS[shown] ?? shown}: ${rule[shown]}.` : "",
      note: r.not_as_set ? r.not_as_set : !r.page_can_change ? `Changed in a terminal: workroom config set ${r.key} VALUE` : wins && r.file_value !== null ? `The file says "${r.file_value}", but ${r.by === "flag" ? `--${r.key}` : r.variable} wins over it.` : wins ? `${r.by === "flag" ? `--${r.key}` : r.variable} decides this, over the file.` : r.key === "agent.kind" ? kindNote
        : r.list && r.project_can ? "Every project uses this list unless it sets its own, which takes this list's place: it does not add to it." : null,
      save: (value) => void save(`all:${r.key}`, async () => { setV(await api("POST", "/api/settings", value === null ? { key: r.key, unset: true } : { key: r.key, value })); afterSave(); }),
    };
    // agent.kinds is shown as switches, with what is installed: the server lists what it can name.
    const row = r.key === "agent.kinds" && !wins ? { ...r, options: v.agent_choices, own_kind: v.settings.find((x: any) => x.key === "agent.kind")?.value || v.settings.find((x: any) => x.key === "agent.kind")?.default || "" } : r;
    if (r.key === "web.search") return <WebSearchSetting key={r.key} row={row} scope={scope} marks={marks} v={v} words={finding ? words : []} networkTitle={titleOf("network")} save={save} setV={setV} afterSave={afterSave} />;
    return <SettingRow key={r.key} r={row} scope={scope} marks={marks} />;
  });
  const advanced = v.settings.filter((r: any) => r.by === "environment");
  // Three sections are the page's own: where the person is signed in, the keys, which this browser keeps, and the
  // settings' changes from the record.
  const sections: [string, string][] = [...v.sections, SIGNING_IN, KEYBOARD, ["changes", "Changes"]];
  const labelOf = (k: string) => v.settings.find((r: any) => r.key === k)?.label ?? k;
  const waiting = v.settings.filter((r: any) => r.restart);
  const total = finding ? sections.reduce((sum, [k]) => sum + foundIn(k), 0) : null;
  const shows = (k: string) => (finding ? foundIn(k) > 0 : section === k);
  return (
    <div className="panel settings" role="dialog" aria-modal="true" aria-labelledby="settings-title" key={n}>
      <div className="settings-head"><h2 className="text-balance" id="settings-title">Settings</h2><span className="grow"></span>
        <button id="setup-open" className="link" type="button" onClick={openSetup}>Run setup again</button>
        <button id="settings-close" className="primary" type="button" onClick={() => hide("settings")}>Done</button></div>
      <SettingsSearch id="settings-find" label="Search settings" value={typed} onChange={setTyped} found={total} />
      <RestartBar id="settings-restart" waiting={waiting.length} />
      <ConsentNote id="settings-consent" needed={!!v.consent_needed} before={closeSettings} />
      <div id="settings-levels-note" className="dim small settings-scope" hidden={finding}>
        <p>{"These are this computer's settings, for every project. A project's own settings, and each value's level, are in that project's settings."}</p>
        <details><summary className="cursor-pointer">How levels work</summary><div className="mt-2"><LevelsPicture here="computer" id="settings-levels-picture" /></div></details>
      </div>
      <Unusable problem={v.problem} />
      <p className="dim small settings-scope" hidden={finding}>These are every project's settings. A project can have its own rules, network and tools, in place of these: <button type="button" className="link" id="settings-to-projects" onClick={() => toSection("advanced")}>see each project</button>.</p>
      <div className="settings-grid">
        <nav id="settings-nav" className="settings-nav" aria-label="Sections of the settings">
          {sections.map(([k, title]) => {
            const count = k === "advanced" ? advanced.length : 0;
            return <button key={k} type="button" data-section={k} aria-current={String(!finding && section === k) as "true" | "false"} className={!finding && section === k ? "on" : undefined} onClick={() => toSection(k)}>
              {title}{waiting.some((r: any) => r.section === k) ? <span className="dot info" title="a change here waits for a restart"></span> : null}
              {count ? <span className="count" title="settings decided by the environment">{String(count)}</span> : null}</button>;
          })}
        </nav>
        <div id="settings-body" className="settings-body">
          {total === 0 ? <NothingFound id="settings-none" typed={typed} clear={() => setTyped("")} body="Try another word. What one project does its own way is in that project's settings." /> : null}
          {sections.map(([k, title]) => (
            <section key={k} className="settings-sec" data-section={k} hidden={!shows(k)}>
              <h3 className="text-balance">{title}</h3>{k === "general" && nameFound ? <NameRow marks={marks} save={save} /> : null}{rows(k)}{k === "general" && orgsFound ? <OrgsRow workspaces={finding && !finds(words, titleOf("general"), ...ORGS_WORDS)} /> : null}{k === "general" ? <BrowserRows keys={browserFound} /> : null}{k === "network" && reachFound ? <ReachRows /> : null}
              {k === SIGNING_IN[0] && shows(k) ? <SigningIn /> : null}
              {k === KEYBOARD[0] ? <KeyboardRows rows={keyRows} /> : null}
              {k === "changes" && shows(k) ? <SettingsChanges labelOf={labelOf} n={n} /> : null}
              {k === "advanced" && extraFound ? <div className="setting-extra">
                <div className="setting-label">Settings file</div>
                <div className="setting-help">Every setting on this page, and each project's own settings, each project in a section of its own. One file for all projects, in the usual place for settings on Linux.</div>
                <div className="mono small">{v.file ?? "None: set HOME or WORKROOM_CONFIG."}</div>
                <div className="setting-label spaced">Projects</div>
                <div className="setting-help">Each project stays in its own folder. Workroom keeps its tasks' working copies in the data folder above, under worktrees, never in the project's folder.</div>
                <ProjectsOwn onOpen={(id) => { hide("settings"); void openOrgOf(id).then((open) => { if (open) void openProjectSettings(id); }); }} labelOf={(k) => v.settings.find((r: any) => r.key === k)?.label ?? k} />
                <DatabaseCopies made={v.database_copies} />
                <div className="setting-label spaced">Decided by the environment</div>              </div> : null}
            </section>
          ))}
        </div>
      </div>
    </div>
  );
}
