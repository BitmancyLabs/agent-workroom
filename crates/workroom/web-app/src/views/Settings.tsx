// Settings, and a project's own settings. The settings file, as the server reads it now, in sections a person reads: a
// plain label and one line of help first, the file's own key small beneath, and the control that fits the setting
// (Allow / Ask / Deny for a rule, a list for places and folders, a box for a name). A change saves at once and says
// "Saved" beside itself, with when it is used: a rule at once, the rest from an agent's next turn. Only where the page
// is served from waits for a restart, gathered in one bar with a Restart button. A change that lets agents do more
// than "Before you start" said when it was accepted is said in a bar of its own, which opens it. Errors are shown on
// the row that caused them.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { ConsentNote } from "@/components/app/consent";
import { act, api } from "../lib/api";
import { loadConsent } from "../lib/consent";
import { getAppState, loadState, useAppState } from "../lib/appState";
import { byId, hide, show } from "../lib/overlay";
import { queryClient } from "../lib/query";
import { Choose, type Option } from "../lib/Choose";
import { CHOICE_WORDS, choiceLabel, RULE_WORDS } from "../lib/settingWords";
import { looserThan, valueWords, type LevelRow } from "../lib/levels";
import { LevelsPicture, WhereFrom } from "./Levels";
import { Lock } from "lucide-react";
import { setTheme, themeChoice, type Theme } from "../lib/theme";
import { ago, dateTime, rel } from "../lib/time";
import { notifyOn, turnNotifyOff, turnNotifyOn } from "../shell/notify";
import { toast } from "../shell/toast";
import { ListControl, NetworkPresets, withPort } from "../components/app/list-control";
import { FolderPick } from "../components/app/folder-pick";
import { useConfirm } from "@/components/workbench/confirm";
import { Switch } from "@/components/ui/switch";
import { Textarea } from "@/components/ui/textarea";
import { intakeReplaceAsk } from "../lib/workflows";
import { SharedFolders } from "../task/Shares";
import { useNamedAgents } from "./NewTask";
import { ProjectNewTasks, ProjectPauseArchive } from "../pages/ProjectControls";
import { go, place } from "../lib/route";
import { PROJECT_PARTS } from "../lib/projectParts";
import { finds, rowsFound, wordsOf } from "../lib/settingsFind";
import { NothingFound, SettingsSearch } from "@/components/app/settings-search";
import { SettingsChanges } from "./SettingsChanges";

// The lists a setting can be: how its items are joined in the file, and what an item looks like.
const LISTS: Record<string, [string, string]> = { "agent.kinds": [",", "an agent program (copilot, say) or an account's id"], "agent.fallback": [",", "an account's id, or claude for the default login, in order"], "agent.egress": [",", "a site, e.g. registry.npmjs.org (port 443 unless you add :PORT)"], "agent.tools": [":", "a folder, e.g. /opt/tools/bin"], "agent.extra_ro": [",", "or type SOURCE=WHERE, e.g. /srv/data=/data"] };
// The default, as the setting's own description gives it: "(default ask)", "(default: `claude` found on PATH)". Words
// after a colon in it explain the default and are not part of it: "(default none: an item waits)" is "none".
export function defaultOf(r: any): string | null {
  const m = /\(default:? ([^);]*)/.exec(r.what ?? "");
  return m ? m[1].split(": ")[0].trim() : null;
}
const nothing = (key: string) => (key === "agent.egress" ? "Nothing: agents reach no network at all." : "None.");

// Where a row's value lives:
//   own       the value set here (the file's for every project, the project's for one), null when not set
//   inherited the value in force when nothing is set here
//   save(v)   v null takes the value out
// `source`: the level the value in use comes from, for its chip (lib/levels.ts). `limit`: an organization's limit over a
// rule, whose looser words are locked here, with `limitBy` naming the organization.
type Scope = { id: string; own: string | null; inherited: string | null; readonly?: boolean; from: string; source?: string; resetWords: string; unsetWords: string;
  means?: string; note?: string | null; limit?: string | null; limitBy?: string; save: (v: string | null) => void };
type Marks = { busy: string | null; saved: Record<string, number>; errors: Record<string, string | null> };

// What a dialog's rows share: which one is saving, which saved a moment ago, and what was refused where.
function useSaver() {
  const [marks, setMarks] = useState<Marks>({ busy: null, saved: {}, errors: {} });
  const timers = useRef(new Set<ReturnType<typeof setTimeout>>());
  useEffect(() => () => { for (const t of timers.current) clearTimeout(t); }, []);
  const save = async (fid: string, call: () => Promise<void>) => {
    setMarks((m) => ({ ...m, busy: fid, errors: { ...m.errors, [fid]: null } }));
    try {
      await call();
      // A setting can change what any page shows (schedules on or off, where hook items start): what is open is
      // asked for again.
      void queryClient.invalidateQueries();
      setMarks((m) => ({ ...m, saved: { ...m.saved, [fid]: Date.now() } }));
      const t = setTimeout(() => { timers.current.delete(t); setMarks((m) => { const saved = { ...m.saved }; delete saved[fid]; return { ...m, saved }; }); }, 4000);
      timers.current.add(t);
    } catch (e) { setMarks((m) => ({ ...m, errors: { ...m.errors, [fid]: (e as Error).message } })); }
    finally { setMarks((m) => ({ ...m, busy: null })); }
  };
  return { marks, save };
}

// A name or a number: saved when the box is left or Enter is pressed (the browser's own change event, which React's
// onChange is not). An empty box takes the value out.
function TextControl({ own, inherited, label, fid, save }: { own: string | null; inherited: string | null; label: string; fid: string; save: (v: string | null) => void }) {
  const ref = useRef<HTMLInputElement>(null);
  const latest = useRef({ own, save });
  latest.current = { own, save };
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const commit = () => { const v = el.value.trim(); if (v !== (latest.current.own ?? "")) latest.current.save(v || null); };
    el.addEventListener("change", commit);
    return () => el.removeEventListener("change", commit);
  }, []);
  return <input ref={ref} type="text" className="mono" defaultValue={own ?? ""} placeholder={inherited ?? ""} aria-label={label} data-fid={fid} autoComplete="off" spellCheck={false}
    onKeyDown={(e) => { if (e.key === "Enter") e.currentTarget.blur(); }} />;
}

// What agent.kinds can name, as the server lists it: each program that runs with its own default login, then each
// account, with whether its program is found on this machine.
type KindChoice = { word: string; name: string; kind: string; account: boolean; program: string; found: boolean };

// agent.kinds as one switch for each program and account, each saying whether its program is installed. A word the
// list names that is neither (a typing mistake, an account taken out) is shown too, so it can be switched off. The
// default login's own program is offered always, so its switch is on and cannot be turned off here.
function KindsControl({ items, options, own, label, fid, busy, save }: { items: string[]; options: KindChoice[]; own: string; label: string; fid: (p: string) => string; busy: boolean; save: (list: string[]) => void }) {
  const unknown = items.filter((w) => !options.some((o) => o.word === w));
  const set = (word: string, on: boolean) => save(on ? [...items.filter((w) => w !== word), word] : items.filter((w) => w !== word));
  const row = (word: string, name: string, status: React.ReactNode, found: boolean | null) => {
    const always = word === own;
    const id = `kinds-${word}`;
    return (
      <li key={word} data-kind={word} data-found={found === null ? "unknown" : String(found)} className="flex items-start gap-3 py-1.5">
        <Switch id={id} checked={always || items.includes(word)} disabled={busy || always} data-fid={fid(word)} aria-label={`Offer ${name} for a task`}
          onCheckedChange={(on) => set(word, on)} />
        <label htmlFor={id} className="grid gap-0.5 text-sm">
          <span>{name} <span className="font-mono text-xs text-muted-foreground">{word}</span></span>
          <span className="text-xs text-muted-foreground">{always ? "The default login’s program: offered always." : status}</span>
        </label>
      </li>
    );
  };
  return (
    <ul className="plain grid gap-1" role="group" aria-label={label}>
      {options.map((o) => row(o.word, o.account ? `${o.name} (account)` : o.name,
        o.found ? <span className="text-wb-s-green">{`Installed: ${o.program}`}</span> : `Not installed: ${o.program} was not found on this machine`, o.found))}
      {unknown.map((w) => row(w, w, "Neither an agent program nor an account: switch it off, or add the account", null))}
    </ul>
  );
}

// When a saved change is used, in a few words after "Saved", as the server words it for the setting (a switch of
// schedules is not used "from the next turn"). The server says it in full in its answer.
function savedWhen(r: any): string {
  if (r.at_start) return "";
  if (typeof r.used === "string") return r.used ? `, ${r.used}` : "";
  if (r.key.startsWith("rules.")) return ", stricter now, looser next turn";
  return ", used from the next turn";
}

// A read-only folder for agents, picked by looking: the agent sees it at the same path. SOURCE=WHERE, typed in the box
// above, stays for a folder to be seen somewhere else.
function ReadOnlyFolder({ id, items, save }: { id: string; items: string[]; save: (items: string[]) => void }) {
  const [open, setOpen] = useState(false);
  if (!open) return <div className="row"><button type="button" id={`${id}-pick`} onClick={() => setOpen(true)}>Add a folder…</button></div>;
  return <FolderPick id={`${id}-folders`} words="Let agents read this folder" onCancel={() => setOpen(false)} use={(p) => {
    if (/[,=]/.test(p)) { toast("A folder whose name holds a comma or = cannot be listed here: type it as SOURCE=WHERE in a terminal's settings file.", true); return; }
    setOpen(false);
    const item = `${p}=${p}`;
    if (!items.includes(item)) save([...items, item]);
  }} />;
}

// One row: label, help and key on the left, the control on the right.
function SettingRow({ r, scope, marks }: { r: any; scope: Scope; marks: Marks }) {
  const label: string = r.label ?? r.key, help: string = r.help ?? r.what;
  const own = scope.own;
  const shown = own ?? scope.inherited;
  const key = `${scope.id}:${r.key}`;
  const busy = marks.busy === key;
  const saved = !!marks.saved[key];
  const error = marks.errors[key];
  const fid = (part: string) => `${key}:${part}`;
  let control: React.ReactNode;
  if (scope.readonly) {
    control = <div className="setting-fixed mono small">{shown ?? ""}</div>;
  } else if (r.choices && r.key.startsWith("rules.")) {
    // A rule: its words side by side, the one in force pressed.
    control = <div className="seg setting-seg" role="group" aria-label={label}>
      {r.choices.map((c: string) => {
        // A word looser than the organization's limit could not be used here: it is locked, and says why.
        const locked = looserThan(c, scope.limit);
        return <button key={c} type="button" data-value={c} data-fid={fid(c)} data-locked={locked ? "" : undefined} aria-pressed={String(shown === c) as "true" | "false"}
          className={shown === c ? "on" : undefined} disabled={busy || locked} title={locked ? `${scope.limitBy} allows at most ${CHOICE_WORDS[scope.limit ?? ""] ?? scope.limit} here` : undefined}
          onClick={() => { if (own !== c) scope.save(c); }}>{locked ? <Lock className="mr-1 inline size-3" aria-hidden /> : null}{CHOICE_WORDS[c] ?? c}</button>;
      })}</div>;
  } else if (r.choices) {
    const def = scope.inherited;
    const options: Option[] = [["", def ? `${scope.unsetWords.replace(/ \(.*\)$/, "")} (${choiceLabel(r, def)[0]})` : scope.unsetWords, def ? choiceLabel(r, def)[1] : ""],
      ...r.choices.map((c: string): Option => [c, ...choiceLabel(r, c)])];
    control = <Choose name={`setting-${r.key}`} variant="field" className="w-64" label={label} options={options} value={own ?? ""} onChange={(x) => scope.save(x || null)} />;
  } else if (r.key === "agent.kinds" && r.options) {
    // The default ("none") is no name of the list.
    const listed = own === null && shown === defaultOf(r) ? "" : shown;
    const items = (listed ?? "").split(",").map((x: string) => x.trim()).filter(Boolean);
    control = <KindsControl items={items} options={r.options} own={r.own_kind ?? ""} label={label} fid={fid} busy={busy} save={(list) => scope.save(list.length ? list.join(",") : null)} />;
  } else if (LISTS[r.key]) {
    const [sep, hint] = LISTS[r.key];
    // Nothing set anywhere: the network list in force is the agent kind's own, which the description only names in
    // words ("the kind's, ..."), so the running list stands in for it. Adding to it then keeps the model's own host.
    // A default the description gives as a word ("none") is no item of the list: adding to it starts an empty one.
    const listed = own === null && r.key === "agent.egress" && (shown === null || shown === defaultOf(r)) ? (getAppState()?.agent?.network ?? []).join(sep)
      : own === null && shown !== null && shown === defaultOf(r) && /^(none|nothing)$/i.test(shown) ? "" : shown;
    const items = (listed ?? "").split(sep).map((x: string) => x.trim()).filter(Boolean);
    const saveList = (list: string[]) => scope.save(list.join(sep));
    control = <div className="setting-list-more">
      <ListControl label={label} items={items} hint={hint} empty={nothing(r.key)} fid={fid} normalize={r.key === "agent.egress" ? withPort : undefined} save={saveList} />
      {r.key === "agent.egress" ? <NetworkPresets items={items} save={saveList} fid={fid} /> : null}
      {r.key === "agent.extra_ro" ? <ReadOnlyFolder id={`${scope.id}-extra-ro`} items={items} save={saveList} /> : null}
    </div>;
  } else {
    control = <TextControl key={own ?? ""} own={own} inherited={scope.inherited} label={label} fid={fid("text")} save={scope.save} />;
  }
  return (
    <div className="setting" data-key={r.key}>
      <div className="setting-text">
        <div className="setting-label">{label}{saved ? <span className="saved">{`✓ Saved${savedWhen(r)}`}</span> : null}{r.restart ? <span className="pill info" title="Saved, and used from the next start of Workroom">after restart</span> : null}</div>
        <div className="setting-help">{help}{scope.means ? ` ${scope.means}` : ""}</div>
        <div className="setting-key"><span className="mono">{r.key}</span>{" · "}<span className="setting-source rounded-full border border-border px-2 py-0.5" data-source={scope.source ?? ""}>{scope.from}</span>
          {own !== null && !scope.readonly ? <>{" · "}<button className="link" type="button" data-fid={fid("reset")} onClick={() => scope.save(null)}>{scope.resetWords}</button></> : null}</div>
        {scope.note ? <div className="setting-note">{scope.note}</div> : null}
        {error ? <div className="setting-error" role="alert">{error}</div> : null}
      </div>
      <div className="setting-control">{control}</div>
    </div>
  );
}

// Start Workroom again from the page. The server refuses while an agent or a check is at work, and says why. The
// page waits for the new start to answer, then loads again.
let restarting = false;
function RestartBar({ id, waiting }: { id: string; waiting: number }) {
  const [busy, setBusy] = useState(restarting);
  const [said, setSaid] = useState<{ text: string; bad: boolean } | null>(null);
  const restart = async () => {
    setBusy(true); restarting = true; setSaid({ text: "Restarting…", bad: false });
    let r: any;
    try { r = await api("POST", "/api/restart", {}); }
    catch (e) { restarting = false; setBusy(false); setSaid({ text: (e as Error).message, bad: true }); return; }
    const next = new URL(location.href);
    if (r.port && String(r.port) !== (next.port || (next.protocol === "https:" ? "443" : "80"))) { next.port = String(r.port); setTimeout(() => (location.href = next.href), 4000); return; }
    await new Promise((ok) => setTimeout(ok, 1200));
    for (let i = 0; i < 120; i++) {
      const up = await fetch("/api/state").then((x) => x.ok || x.status === 401).catch(() => false);
      if (up) { location.reload(); return; }
      await new Promise((ok) => setTimeout(ok, 500));
    }
    restarting = false; setSaid({ text: "Workroom did not come back. Look where it runs (its terminal or its service).", bad: false });
  };
  const words = said?.text ?? `Where the page is served from changed. ${waiting === 1 ? "It is" : "These are"} used from the next start of Workroom; everything else is used without one.`;
  return (
    <div id={id} className="restart-bar" hidden={!waiting && !busy}>
      <span className={`rb-text${said?.bad ? " bad-text" : ""}`}>{words}</span>
      <button className="rb-go primary" type="button" disabled={busy} onClick={() => void restart()}>Restart Workroom</button>
    </div>
  );
}

// A saved change lets agents do more than "Before you start" said when it was accepted: no agent starts until it is
// read again. A change that only lets them do less needs nothing.
const closeSettings = () => { hide("settings"); hide("project-settings"); };
// The settings file was changed by hand into something Workroom cannot use.
const Unusable = ({ problem }: { problem?: string | null }) =>
  problem ? <div className="banner bad" role="alert">{problem}</div> : null;

// After a save: the page's picture of what agents run with, and whether "Before you start" holds, as the server has them now.
function afterSave() {
  void loadState().catch(() => {});
  void loadConsent(false).catch(() => {});
}

// The projects, each with its folder and what it sets of its own, and a way to its settings. Settings that are not
// a project's own are every project's.
function ProjectsOwn({ onOpen, labelOf }: { onOpen: (id: number) => void; labelOf: (key: string) => string }) {
  const st = useAppState();
  const projects: any[] = st?.projects ?? [];
  if (!projects.length) return <p className="dim small">No projects yet.</p>;
  return (
    <ul className="plain own-list">{projects.map((p) => {
      const own: string[] = p.own_settings ?? [];
      return (
        <li key={p.id} data-project={p.id}>
          <div className="row"><b className="grow">{p.name ?? p.path}</b>
            <button type="button" className="link" data-open-project={p.id} onClick={() => onOpen(p.id)}>Settings of this project</button></div>
          <div className="mono small dim">{p.path}</div>
          <div className="small">{own.length ? `Its own: ${own.map(labelOf).join(", ")}. The rest as every project.` : "Nothing of its own: as every project."}</div>
        </li>
      );
    })}</ul>
  );
}

// Two choices kept in this browser, not in the settings file: the look, and notifications.
// What each account a task on a project with no settings of its own can run reaches now, as the server builds its
// sandbox (`kinds` of the state): what new work runs as first. The network list is what an account with no server of
// its own reaches; one on a model server reaches only that server, and one with an API key only the key's place.
const placesOf = (k: any) => ((k.network ?? []).length ? k.network.map((x: string) => x.replace(/:443$/, "")).join(", ") : "nothing");
export function reachLines(st: any): { word: string; text: string }[] {
  const kinds: any[] = st?.kinds ?? [];
  return kinds.map((k) => ({ word: k.word, text: k.default ? `New work runs as ${k.name}, which reaches ${placesOf(k)}.` : `${k.name}, in a task you choose it for, reaches ${placesOf(k)}.` }));
}
const REACH_WORDS = "What each account reaches now";
function ReachRows() {
  const st = useAppState();
  const lines = reachLines(st);
  if (!lines.length) return null;
  return (
    <div className="setting-extra" id="settings-reach">
      <div className="setting-label">{REACH_WORDS}</div>
      <div className="setting-help">The list above is for an account with no server of its own. An account on a model server reaches only that server, and one with an API key only the key's place.</div>
      {lines.map((l) => <div key={l.word} className="setting-note" data-word={l.word}>{l.text}</div>)}
    </div>
  );
}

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

// ------------------------------------------------------------------ every project's settings

const BY_WORDS: Record<string, (r: any) => string> = { flag: (r) => `given with --${r.key} at the start`, environment: (r) => `from ${r.variable}`, file: () => "set on this computer, in the settings file", default: () => "Workroom's default" };
let settingsN = 0;
let queueSettings: any = null;
let queueSection = "rules";
const settingsFns = new Set<() => void>();
export async function openSettings(section?: string) {
  try {
    queueSettings = await api("GET", "/api/settings");
    if (section) queueSection = section;
    settingsN++;
    for (const fn of settingsFns) fn();
    show("settings");
    setTimeout(() => byId("settings-close")?.focus());
  } catch (e) { toast((e as Error).message, true); }
}

export function SettingsDialog({ openSetup }: { openSetup: () => void }) {
  const [v, setV] = useState<any>(queueSettings);
  const [section, setSection] = useState(queueSection);
  const [n, setN] = useState(settingsN);
  const [typed, setTyped] = useState("");
  const { marks, save } = useSaver();
  const st = useAppState();
  useEffect(() => {
    const fn = () => { setV(queueSettings); setN(settingsN); setSection(queueSection); setTyped(""); };
    settingsFns.add(fn);
    return () => { settingsFns.delete(fn); };
  }, []);
  if (!v) return null;
  // New work runs as another account than the default login (agent.default): the default login's row says so, so the
  // two rows do not read as two answers to one question.
  const newWork = (st?.kinds ?? []).find((k: any) => k.default && !k.own);
  const kindNote = newWork ? `New work runs as ${newWork.name} (New work runs as, below). A task runs this login only when it is chosen for it.` : null;
  // While words are typed in the search, every section with something they find shows, with only that; else the one
  // picked on the left, whole.
  const words = wordsOf(typed), finding = words.length > 0;
  const titleOf = (k: string) => (k === "changes" ? "Changes" : v.sections.find((x: [string, string]) => x[0] === k)?.[1] ?? k);
  const found = (k: string): any[] => rowsFound(words, v.settings.filter((r: any) => r.section === k), (r: any) => [r.label, r.help, r.key], [titleOf(k)]);
  const browserFound = browserKeys().filter((k) => finds(words, titleOf("general"), "This browser", k, ...BROWSER_SETTINGS[k]));
  const reachFound = reachLines(st).length > 0 && finds(words, titleOf("network"), REACH_WORDS), changesFound = finds(words, "Changes history record of the settings"), extraFound = finds(words, titleOf("advanced"), "Settings file Projects of its own Decided by the environment");
  const foundIn = (k: string): number => found(k).length + (k === "general" ? browserFound.length : 0)
    + (k === "network" && reachFound ? 1 : 0) + (k === "changes" && changesFound ? 1 : 0) + (k === "advanced" && extraFound ? 1 : 0);
  const rows = (k: string) => found(k).map((r: any) => {
    const def = defaultOf(r);
    const wins = ["environment", "flag"].includes(r.by);
    const rule = RULE_WORDS[r.key]?.[1];
    const shown = r.file_value ?? (wins ? r.value : r.choices ? def : r.value ?? def);
    const scope: Scope = {
      id: "all", own: r.file_value, inherited: wins ? r.value : r.value ?? def, readonly: !r.page_can_change,
      from: BY_WORDS[r.by]?.(r) ?? r.by, source: r.by === "default" ? "builtin" : "computer", resetWords: "Reset to default", unsetWords: def ? `Default (${def})` : "Default",
      means: rule && shown && rule[shown] ? `${CHOICE_WORDS[shown] ?? shown}: ${rule[shown]}.` : "",
      note: !r.page_can_change ? `Changed in a terminal: workroom config set ${r.key} VALUE` : wins && r.file_value !== null ? `The file says "${r.file_value}", but ${r.by === "flag" ? `--${r.key}` : r.variable} wins over it.` : wins ? `${r.by === "flag" ? `--${r.key}` : r.variable} decides this, over the file.` : r.key === "agent.kind" ? kindNote
        : r.list && r.project_can ? "Every project uses this list unless it sets its own, which takes this list's place: it does not add to it." : null,
      save: (value) => void save(`all:${r.key}`, async () => { setV(await api("POST", "/api/settings", value === null ? { key: r.key, unset: true } : { key: r.key, value })); afterSave(); }),
    };
    // agent.kinds is shown as switches, with what is installed: the server lists what it can name.
    const row = r.key === "agent.kinds" && !wins ? { ...r, options: v.agent_choices, own_kind: v.settings.find((x: any) => x.key === "agent.kind")?.value || v.settings.find((x: any) => x.key === "agent.kind")?.default || "" } : r;
    return <SettingRow key={r.key} r={row} scope={scope} marks={marks} />;
  });
  const advanced = v.settings.filter((r: any) => r.by === "environment");
  // Changes is the page's own section: the settings' changes from the record, not settings of their own.
  const sections: [string, string][] = [...v.sections, ["changes", "Changes"]];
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
      <div id="settings-levels-note" className="dim small" hidden={finding}>
        <p>{"These are this computer's settings, for every project. A project's own settings, and each value's level, are in that project's settings."}</p>
        <details><summary className="cursor-pointer">How levels work</summary><div className="mt-2"><LevelsPicture here="computer" id="settings-levels-picture" /></div></details>
      </div>
      <Unusable problem={v.problem} />
      <p className="dim small settings-scope" hidden={finding}>These are every project's settings. A project can have its own rules, network and tools, in place of these: <button type="button" className="link" id="settings-to-projects" onClick={() => setSection("advanced")}>see each project</button>.</p>
      <div className="settings-grid">
        <nav id="settings-nav" className="settings-nav" aria-label="Sections of the settings">
          {sections.map(([k, title]) => {
            const count = k === "advanced" ? advanced.length : 0;
            return <button key={k} type="button" data-section={k} aria-current={String(!finding && section === k) as "true" | "false"} className={!finding && section === k ? "on" : undefined} onClick={() => { setTyped(""); setSection(k); }}>
              {title}{waiting.some((r: any) => r.section === k) ? <span className="dot info" title="a change here waits for a restart"></span> : null}
              {count ? <span className="count" title="settings decided by the environment">{String(count)}</span> : null}</button>;
          })}
        </nav>
        <div id="settings-body" className="settings-body">
          {total === 0 ? <NothingFound id="settings-none" typed={typed} clear={() => setTyped("")} body="Try another word. What one project does its own way is in that project's settings." /> : null}
          {sections.map(([k, title]) => (
            <section key={k} className="settings-sec" data-section={k} hidden={!shows(k)}>
              <h3 className="text-balance">{title}</h3>{rows(k)}{k === "general" ? <BrowserRows keys={browserFound} /> : null}{k === "network" && reachFound ? <ReachRows /> : null}
              {k === "changes" && shows(k) ? <SettingsChanges labelOf={labelOf} n={n} /> : null}
              {k === "advanced" && extraFound ? <div className="setting-extra">
                <div className="setting-label">Settings file</div>
                <div className="setting-help">Every setting on this page, and each project's own settings, each project in a section of its own. One file for all projects, in the usual place for settings on Linux.</div>
                <div className="mono small">{v.file ?? "None: set HOME or WORKROOM_CONFIG."}</div>
                <div className="setting-label spaced">Projects</div>
                <div className="setting-help">Each project stays in its own folder. Workroom keeps its tasks' working copies in the data folder above, under worktrees, never in the project's folder.</div>
                <ProjectsOwn onOpen={(id) => { hide("settings"); void openProjectSettings(id); }} labelOf={(k) => v.settings.find((r: any) => r.key === k)?.label ?? k} />
                <div className="setting-label spaced">Decided by the environment</div>              </div> : null}
            </section>
          ))}
        </div>
      </div>
    </div>
  );
}

// ------------------------------------------------------------------ a project's own settings

// Each setting a project can have, with its own value, or the one every project has and a way back to it.
let projectQueued: any = null;
const projectFns = new Set<() => void>();
// `section`: the part to bring into view and focus (its first box), else the dialog's Done.
// `section` may also be one of the settings' own groups (rules, network, agent: their `data-section`), and `key` one
// setting's row, brought into view instead.
export async function openProjectSettings(id: number, section?: "check" | "instructions" | "coordinator" | "shares" | "new-tasks" | "pause" | "after" | "setup" | "packages" | "levels" | string, key?: string) {
  try {
    projectQueued = await api("GET", `/api/projects/${id}/settings`);
    for (const fn of projectFns) fn();
    show("project-settings");
    // The dialog draws on the next render, which the first opening may not have had yet: wait a few frames for it.
    let tries = 0;
    const place = () => {
      const part = key ? document.querySelector<HTMLElement>(`#ps-body .setting[data-key="${key}"]`)
        : section ? byId(`ps-${section}`) ?? document.querySelector<HTMLElement>(`#ps-body [data-section="${section}"]`) : byId("ps-close");
      if (!part && tries++ < 30) { requestAnimationFrame(place); return; }
      if ((section || key) && part) { part.scrollIntoView({ block: "start" }); part.querySelector<HTMLElement>("textarea, input")?.focus(); }
      else part?.focus();
    };
    setTimeout(place);
  } catch (e) { toast((e as Error).message, true); }
}
const words = (x: string | null | undefined) => (x === null || x === undefined ? "the default" : x === "" ? "none" : CHOICE_WORDS[x] ?? x);

export function ProjectSettingsDialog() {
  const st = useAppState();
  const [v, setV] = useState<any>(projectQueued);
  const [typed, setTyped] = useState("");
  const { marks, save } = useSaver();
  // Python packages is a part only where the project lists some: the search counts it only then.
  const pk = useQuery({ queryKey: ["project-packages", v?.project], queryFn: () => api("GET", `/api/projects/${v.project}/packages`), enabled: !!v });
  useEffect(() => {
    const fn = () => { setV(projectQueued); setTyped(""); };
    projectFns.add(fn);
    return () => { projectFns.delete(fn); };
  }, []);
  if (!v) return null;
  const project = st?.projects?.find((p: any) => p.id === v.project);
  const name = project?.name ?? v.path;
  // While words are typed in the search, only the parts and the rows they find show. A part is hidden, not taken away,
  // so what is typed in its boxes and not yet saved is kept.
  const look = wordsOf(typed), finding = look.length > 0;
  const partFound = (id: string, ...more: string[]) => finds(look, ...(PROJECT_PARTS.find(([k]) => k === id)?.slice(1) ?? []), ...more);
  const parts: Record<string, boolean> = {
    instructions: !!project && partFound("instructions"), "new-tasks": !!project && partFound("new-tasks"), coordinator: !!project && partFound("coordinator"),
    setup: !!project && partFound("setup"), packages: !!project && !!pk.data?.lists?.length && partFound("packages"), check: !!project && partFound("check"),
    shares: partFound("shares"), after: !!project && partFound("after"), intake: partFound("intake", "Schedules timers items hooks intake"),
    pause: !!project && partFound("pause"), allowed: partFound("allowed", "Always allowed in this project permissions take back"),
  };
  const found = (k: string): any[] => rowsFound(look, v.settings.filter((r: any) => r.section === k), (r: any) => [r.label, r.help, r.key],
    [...(PROJECT_PARTS.find(([id]) => id === k)?.slice(1) ?? []), v.sections.find((x: [string, string]) => x[0] === k)?.[1]]);
  const total = finding ? v.sections.reduce((sum: number, [k]: [string, string]) => sum + found(k).length, 0) + Object.values(parts).filter(Boolean).length : null;
  const groups: [string, string][] = v.sections.filter(([k]: [string, string]) => found(k).length > 0);
  return (
    <div className="panel settings narrow-settings" role="dialog" aria-modal="true" aria-labelledby="ps-title">
      <div className="settings-head"><h2 className="text-balance" id="ps-title">{`Settings of ${name}`}</h2><span className="grow"></span><button id="ps-close" className="primary" type="button" onClick={() => hide("project-settings")}>Done</button></div>
      <SettingsSearch id="ps-find" label="Search this project's settings" value={typed} onChange={setTyped} found={total} />
      <p className="dim small" hidden={finding}>An agent that works on this project runs with what is set here. What this project does not set, it takes from every project's settings. A change is used without a restart: a rule at once, the rest from the agent's next turn.</p>
      <ConsentNote id="ps-consent" needed={!!v.consent_needed} before={closeSettings} />
      <Unusable problem={v.problem} />
      <div id="ps-body" className="settings-body" key={v.project}>
        {total === 0 ? <NothingFound id="ps-none" typed={typed} clear={() => setTyped("")} body="Try another word. What holds for every project is in Settings." /> : null}
        <div hidden={finding}><WhereFrom lv={v.levels} bare open={(level, row) => {
          // Each level opens where its value is changed: Settings for this computer, Organizations, or the row below.
          if (level === "computer") { hide("project-settings"); void openSettings(row?.section ?? "agent"); }
          else if (level === "org") { hide("project-settings"); go(place("orgs")); }
          else {
            const at = row ? document.querySelector<HTMLElement>(`#ps-body .setting[data-key="${row.key}"]`) : byId("ps-new-tasks");
            at?.scrollIntoView({ block: "center" }); at?.querySelector<HTMLElement>("button, input")?.focus();
          }
        }} /></div>
        {project ? <div hidden={!parts.instructions}><ProjectInstructions key={project.id} p={project} /></div> : null}
        {project ? <div hidden={!parts["new-tasks"]}><ProjectNewTasks key={`nt${project.id}`} p={project} st={st} /></div> : null}
        {project ? <div hidden={!parts.coordinator}><ProjectCoordinator key={`${project.id}\n${project.lead_on}\n${project.lead_agent}\n${project.lead_may}\n${project.lead_wakes}`} p={project} st={st} /></div> : null}
        {groups.map(([k, title]) => (
          <section key={k} className="settings-sec" data-section={k}><h3 className="text-balance">{title}</h3>
            {found(k).map((r: any) => {
              const every = r.every_project ?? defaultOf(r);
              const rule = RULE_WORDS[r.key]?.[1];
              const shown = r.value ?? every;
              const lr: LevelRow | undefined = v.levels?.rows?.find((x: LevelRow) => x.key === r.key);
              const scope: Scope = {
                id: `p${v.project}`, own: r.value, inherited: every,
                from: r.value === null ? `inherits every project's: ${words(every)}` : "this project's own",
                source: r.value === null ? (lr?.levels.computer !== null && lr?.levels.computer !== undefined ? "computer" : "builtin") : "project",
                limit: lr?.levels.org ?? null, limitBy: v.levels?.org?.name,
                note: lr?.held ? `${v.levels.org.name} holds this to ${valueWords(lr, lr.in_use)} for every project in it, so ${valueWords(lr, r.value ?? every)} is not used here.`
                  : lr?.list ? (r.value !== null ? "This list takes the place of this computer's list: it does not add to it." : "Uses this computer's list. A list set here takes its place, not adds to it.") : null,
                resetWords: "Use every project's", unsetWords: `As every project (${words(every)})`,
                means: rule && shown && rule[shown] ? `${CHOICE_WORDS[shown] ?? shown}: ${rule[shown]}.` : "",
                save: (value) => void save(`p${v.project}:${r.key}`, async () => { setV(await api("POST", `/api/projects/${v.project}/settings`, value === null ? { key: r.key, unset: true } : { key: r.key, value })); afterSave(); }),
              };
              return <SettingRow key={r.key} r={r} scope={scope} marks={marks} />;
            })}
          </section>
        ))}
        {project ? <div hidden={!parts.setup}><ProjectSetup key={`setup:${project.id}\n${project.task_setup ?? ""}`} p={project} /></div> : null}
        {project ? <div hidden={!parts.packages}><ProjectPackages key={`packages:${project.id}`} p={project} tools={v.settings.find((r: any) => r.key === "agent.tools")} onSettings={(nv) => { setV(nv); afterSave(); }} /></div> : null}
        {project ? <div hidden={!parts.check}><ProjectCheck key={`${project.id}\n${project.check_command}\n${project.check_prepare}\n${project.check_carry}\n${project.check_when}\n${project.check_fix}\n${project.check_needs}\n${project.check_ci}`} p={project} /></div> : null}
        <section className="settings-sec" data-section="shares" id="ps-shares" hidden={!parts.shares}><h3 className="text-balance">Shared folders</h3>
          <p className="dim small">Folders every task of this project may read, such as another project's code or a folder of notes. Each is shown read-only at /opt/ref/NAME from the agent's next turn; it can never change them. An agent can also ask for a folder, and you allow it on a card. These are your answers, not settings: they do not change "Before you start".</p>
          <SharedFolders id="ps-share-list" projectId={v.project} st={st} />
        </section>
        {project ? <div hidden={!parts.after}><ProjectAfterFinish key={`${project.id}\n${project.after_finish ?? ""}`} p={project} /></div> : null}
        <div hidden={!parts.intake}><ProjectIntake key={`${v.project}:${v.intake ?? ""}`} id={v.project} name="This project" word={v.intake ?? ""} onSaved={(nv) => { setV(nv); afterSave(); }} /></div>
        {project ? <div hidden={!parts.pause}><ProjectPauseArchive key={`pa${project.id}`} p={project} /></div> : null}
        <div hidden={!parts.allowed}><ProjectAllowed id={v.project} list={v.allowed ?? []} reload={async () => setV(await api("GET", `/api/projects/${v.project}/settings`))} /></div>
      </div>
      <dl id="ps-file" className="facts small" hidden={finding}>
        <dt>The project</dt><dd className="mono">{v.path}</dd>
        <dt>Its own settings</dt><dd>{v.file ? <>in the settings file, <span className="mono">{v.file}</span>, under <span className="mono">{`[projects."${v.path}"]`}</span></> : "nowhere yet"}</dd>
        <dt>Its tasks' copies</dt><dd>{v.worktrees ? <>in Workroom's data folder, <span className="mono">{v.worktrees}</span>, one folder per task</> : ""}</dd>
        <dt>In a terminal</dt><dd className="mono">workroom config project DIR set KEY VALUE</dd>
      </dl>
    </div>
  );
}

// What a check's failure leads to, by the number of turns the agent may take to fix it (`check_fix`; 2 when not set).
const fixWords = (n: string) => n === "0" ? "Never: wait for me" : n === "1" ? "Agent tries once more" : `Agent tries up to ${n} more times${n === "2" ? " (the default)" : ""}`;

// The command Workroom runs on a task's work after each turn of the agent: any command that ends with 0 when the work is
// fine (tests, a linter, a build, a spell check). Empty means no check. It gets the files of the task's commit; a
// prepare step runs first, and the folders named last (ignored ones, such as installed packages) are carried in from
// the task's work copy. Saved together, with one button, as the server takes them.
function ProjectCheck({ p }: { p: any }) {
  const [command, setCommand] = useState(p.check_command ?? "");
  const [prepare, setPrepare] = useState(p.check_prepare ?? "");
  const [carry, setCarry] = useState(p.check_carry ?? "");
  const [asked, setAsked] = useState(p.check_when === "asked");
  // How many times in a row a failed check goes back to the agent (empty in the row: 2), and what it may use.
  const savedRounds = p.check_fix === undefined || p.check_fix === null || p.check_fix === "" ? "2" : String(p.check_fix);
  const [rounds, setRounds] = useState(savedRounds);
  const savedNeeds = String(p.check_needs ?? "").split(",").filter(Boolean);
  const [nested, setNested] = useState(savedNeeds.includes("nested"));
  const [browsers, setBrowsers] = useState(savedNeeds.includes("browsers"));
  const savedCi = p.check_ci === "github";
  const [inCi, setInCi] = useState(savedCi);
  const [why, setWhy] = useState("");
  const same = command.trim() === (p.check_command ?? "") && prepare.trim() === (p.check_prepare ?? "") && carry.trim() === (p.check_carry ?? "")
    && asked === (p.check_when === "asked") && rounds === savedRounds && nested === savedNeeds.includes("nested") && browsers === savedNeeds.includes("browsers") && inCi === savedCi;
  const save = async () => {
    setWhy("");
    try {
      // The rounds and the needs go only when changed, so a save of the command alone records nothing more.
      const needsNow = [...(nested ? ["nested"] : []), ...(browsers ? ["browsers"] : [])];
      await api("POST", `/api/projects/${p.id}/check-command`, { command, prepare, carry, when: asked ? "asked" : "turn",
        ...(rounds !== savedRounds ? { fix_rounds: Number(rounds) } : {}),
        ...(needsNow.join(",") !== savedNeeds.join(",") ? { needs: needsNow } : {}),
        ...(inCi !== savedCi ? { in_ci: inCi } : {}) });
      toast(!command.trim() ? "Saved: no check." : asked ? "Saved: Workroom runs it when you ask, with Run the check on a task."
        : "Saved: Workroom runs it after each turn of the agent.");
      await loadState().catch(() => {});
      void queryClient.invalidateQueries({ queryKey: ["task"] });
    } catch (e) { setWhy((e as Error).message); }
  };
  const field = (id: string, label: string, help: string, value: string, set: (x: string) => void, placeholder: string) => (
    <div className="setting" data-key={`check.${id}`}>
      <div className="setting-text"><label className="setting-label" htmlFor={`ps-check-${id}`}>{label}</label><div className="setting-help">{help}</div></div>
      <div className="setting-control"><input id={`ps-check-${id}`} type="text" className="mono" value={value} placeholder={placeholder} autoComplete="off" spellCheck={false}
        onChange={(e) => { set(e.target.value); setWhy(""); }} onKeyDown={(e) => { if (e.key === "Enter" && !same) void save(); }} /></div>
    </div>
  );
  return (
    <section className="settings-sec" data-section="check" id="ps-check"><h3 className="text-balance">Check after each turn</h3>
      <p className="dim small">Workroom runs this itself on the files of a task's commit after each turn of the agent, in a sandbox with no network and no sign-in, and shows whether it passed. Nothing is merged or refused because of it.</p>
      {field("command", "Check command", "Any command that ends with 0 when the work is fine: tests, a linter, a build. Run by bash, or by sh where the machine has no bash. Empty: no check.", command, setCommand, "e.g. make test (none)")}
      {/* Right under the command: what Workroom does when it fails is the first thing to know about a check. */}
      <div className="setting" data-key="check.fix">
        <div className="setting-text"><label className="setting-label" htmlFor="ps-check-fix">When the check fails</label><div className="setting-help">Workroom gives the agent what failed and lets it try again, up to this many turns in a row, before the task waits for you. Each of those turns uses your agent's usage. A message of yours starts the count again. Never: every failure waits for you.</div></div>
        <div className="setting-control"><select id="ps-check-fix" value={rounds} onChange={(e) => { setRounds(e.target.value); setWhy(""); }}>
          {["0", "1", "2", "3", "4", "5"].map((n) => <option key={n} value={n}>{fixWords(n)}</option>)}</select></div>
      </div>
      {field("prepare", "Prepare first", "Run before the check, such as an install or a build. When it fails, the check could not run: not the same as failing.", prepare, setPrepare, "e.g. npm ci (none)")}
      {field("carry", "Folders it needs from the work", "The check gets the commit's files only. Ignored folders it needs from the task's work copy, such as installed packages, separated by commas.", carry, setCarry, "e.g. node_modules (none)")}
      <div className="setting" data-key="check.when">
        <div className="setting-text"><label className="setting-label" htmlFor="ps-check-asked">Only when asked</label><div className="setting-help">Off: Workroom runs the check after each turn of the agent that committed work. On: only when you ask, with Run the check on a task, for a check that takes long.</div></div>
        <div className="setting-control"><Switch id="ps-check-asked" checked={asked} onCheckedChange={(on) => { setAsked(on); setWhy(""); }} aria-label="Run the check only when asked" /></div>
      </div>
      <div className="setting" data-key="check.nested">
        <div className="setting-text"><label className="setting-label" htmlFor="ps-check-nested">It starts sandboxes of its own</label><div className="setting-help">For tests that start bubblewrap, a container or a browser with its own sandbox. The check may then make namespaces of its own inside its sandbox, which lets the code it runs reach more of this machine's kernel; it still has no network and no sign-in. Turn it on only for a project whose tests need it.</div></div>
        <div className="setting-control"><Switch id="ps-check-nested" checked={nested} onCheckedChange={(on) => { setNested(on); setWhy(""); }} aria-label="The check starts sandboxes of its own" /></div>
      </div>
      <div className="setting" data-key="check.ci">
        <div className="setting-text"><label className="setting-label" htmlFor="ps-check-ci">Run it in the project's CI on GitHub</label><div className="setting-help">Instead of on this machine: Workroom pushes the files of each commit to check, as you, to the branch workroom-check/TASK of the project's GitHub remote, reads how its checks ended (with gh), then deletes the branch. The commit is as public as the repository. In CI the agent's code runs outside Workroom's sandbox, with the network and with any secret your CI gives a push to those branches: give them none. A commit that changes .github/ is not pushed; it can still change what the tests run (the Makefile, the tests themselves), so a passed check in CI is no more proof than one here. The project's CI must run on pushes to workroom-check/* branches. The agent's own runs of single tests (run_check) stay on this machine.</div></div>
        <div className="setting-control"><Switch id="ps-check-ci" checked={inCi} onCheckedChange={(on) => { setInCi(on); setWhy(""); }} aria-label="Run the check in the project's CI on GitHub" /></div>
      </div>
      <div className="setting" data-key="check.browsers">
        <div className="setting-text"><label className="setting-label" htmlFor="ps-check-browsers">It uses a browser</label><div className="setting-help">Shows the check this machine's Playwright browsers, read-only (PLAYWRIGHT_BROWSERS_PATH), and its fonts, for page tests.</div></div>
        <div className="setting-control"><Switch id="ps-check-browsers" checked={browsers} onCheckedChange={(on) => { setBrowsers(on); setWhy(""); }} aria-label="The check uses a browser" /></div>
      </div>
      <div className="row"><span className="grow" /><button id="ps-check-save" type="button" disabled={same} onClick={() => void save()}>Save the check</button></div>
      {why && <p className="del small" role="alert">{why}</p>}
    </section>
  );
}

// A command of the person's that Workroom runs on a task's work copy before its agent starts in a new sandbox (an
// install of the project's packages), in a sandbox of its own with no network, as the check. Empty: none.
function ProjectSetup({ p }: { p: any }) {
  const [command, setCommand] = useState(p.task_setup ?? "");
  const [why, setWhy] = useState("");
  const same = command.trim() === (p.task_setup ?? "");
  const save = async () => {
    setWhy("");
    try {
      await api("POST", `/api/projects/${p.id}/setup`, { command });
      toast(command.trim() ? "Saved: it runs before the agent starts in a new sandbox, from the next turn." : "Saved: no setup.");
      await loadState().catch(() => {});
    } catch (e) { setWhy((e as Error).message); }
  };
  return (
    <section className="settings-sec" data-section="setup" id="ps-setup"><h3 className="text-balance">Setup before the agent starts</h3>
      <p className="dim small">Workroom runs this on a task's work copy before the agent starts in a new sandbox (its first turn, and after the sandbox is made again), in a sandbox of its own with no network and no sign-in, as the check. What it installs is there when the agent starts, so the agent need not ask for packages it cannot download. When it fails, the conversation says so and the agent starts without it.</p>
      <div className="setting" data-key="task_setup">
        <div className="setting-text"><label className="setting-label" htmlFor="ps-setup-command">Setup command</label><div className="setting-help">One shell command, such as an install from the package cache the sandbox is shown. Run by bash, or by sh where the machine has no bash. Empty: none.</div></div>
        <div className="setting-control"><input id="ps-setup-command" type="text" className="mono" value={command} placeholder="e.g. npm ci (none)" autoComplete="off" spellCheck={false}
          onChange={(e) => { setCommand(e.target.value); setWhy(""); }} onKeyDown={(e) => { if (e.key === "Enter" && !same) void save(); }} /></div>
      </div>
      <div className="row"><span className="grow" /><button id="ps-setup-save" type="button" disabled={same} onClick={() => void save()}>Save the setup</button></div>
      {why && <p className="del small" role="alert">{why}</p>}
    </section>
  );
}

// The Python packages the project's lists pin, downloaded once by Workroom so that agents and checks, which have no
// network, install them from there (`engine/packages.rs`). Shown only for a project with such a list.
export function ProjectPackages({ p, tools, onSettings }: { p: any; tools?: any; onSettings?: (v: any) => void }) {
  const [got, setGot] = useState<any>(null);
  const [busy, setBusy] = useState(false);
  const load = () => api("GET", `/api/projects/${p.id}/packages`).then(setGot).catch(() => setGot(null));
  useEffect(() => { void load(); }, [p.id]);
  if (!got || !got.lists?.length) return null;
  const d = got.downloaded;
  const gap = got.gap;
  const failed = got.failed;
  const get = async () => {
    setBusy(true);
    try {
      const r = await api("POST", `/api/projects/${p.id}/packages`, {});
      setGot(r);
      toast(`Downloaded ${r.downloaded?.count ?? ""} files. Agents and checks use them from their next turn.`);
    } catch { await load(); }
    setBusy(false);
  };
  // Show agents the newer Python this computer has: its folder added to the project's tool folders.
  const showPython = async () => {
    // Shown outside the settings panel (a project's Settings tab), the project's list is read first, so it is added to.
    setBusy(true);
    try {
      const row = tools ?? (await api("GET", `/api/projects/${p.id}/settings`)).settings?.find((r: any) => r.key === "agent.tools");
      const shown = row ? (row.value ?? row.every_project ?? "") : "";
      const items = /^(none|nothing)$/i.test(shown) ? [] : String(shown).split(":").map((x) => x.trim()).filter(Boolean);
      onSettings?.(await api("POST", `/api/projects/${p.id}/settings`, { key: "agent.tools", value: [...items, gap.found.folder].join(":") }));
      await load();
      toast(`Agents of this project now have Python ${gap.found.version}.`);
    } catch (e) { toast((e as Error).message, true); }
    setBusy(false);
  };
  const size = d ? (d.bytes >= 1048576 ? `${(d.bytes / 1048576).toFixed(1)} MB` : `${Math.ceil(d.bytes / 1024)} KB`) : "";
  const named: { list: string; packages: { name: string; version: string }[] }[] = got.named ?? [];
  const count = (n: number) => `${n} ${n === 1 ? "package" : "packages"}`;
  return (
    <section className="settings-sec" data-section="packages" id="ps-packages"><h3 className="text-balance">Python packages</h3>
      <p className="dim small">Agents and checks have no network to download the packages this project needs, so Workroom can download them once, on this computer: exactly the versions its lists name, as ready-made files, checked against the lists. Nothing of the project runs. Agents and checks then install them from there.</p>
      <p className="small" id="ps-packages-what">{`It would download ${named.map((n) => `${count(n.packages.length)} from ${n.list}`).join(" and ")}${got.python && !gap ? `, for Python ${got.python.version}, the one agents have` : ""}.`}</p>
      <details id="ps-packages-list" className="small"><summary>Which packages</summary>
        {named.map((n) => <div key={n.list}><div className="dim">{n.list}</div><ul className="mono">{n.packages.map((x) => <li key={x.name}>{x.version ? `${x.name} ${x.version}` : x.name}</li>)}</ul></div>)}
      </details>
      {gap ? <div className="banner info small" id="ps-packages-gap" role="status">
        <p>{`${gap.words} Packages downloaded for that Python would not fit the project.`}</p>
        {gap.found ? <div className="row spaced"><span className="grow">{`Python ${gap.found.version} is on this computer.`}</span>
          <button id="ps-packages-python" type="button" disabled={busy} onClick={() => void showPython()}>{`Show Python ${gap.found.version} to agents`}</button></div>
          : <p>{`Install Python ${gap.needs} or newer, then add its folder to Tool folders below.`}</p>}
      </div> : null}
      <div className="row spaced"><span className="grow small" id="ps-packages-said">{d ? `Downloaded${d.about?.when ? ` ${rel(d.about.when)}` : ""}: ${d.count} ${d.count === 1 ? "file" : "files"}, ${size}${d.about?.python ? `, for Python ${d.about.python}` : ""}. Agents and checks install from them. Download again only after the lists change.` : "Not downloaded yet."}</span>
        <button id="ps-packages-get" type="button" disabled={busy || !!gap} onClick={() => void get()}>{busy ? "Working…" : d ? "Download again" : "Download packages"}</button></div>
      {d?.about?.left_out?.length ? <p className="small" id="ps-packages-left">{`Not downloaded: ${d.about.left_out.join(" ")}`}</p> : null}
      {failed && !busy && !gap ? <div id="ps-packages-failed" role="alert">
        <p className="del small">{`The last download did not work. ${failed.said}${d ? " The files downloaded before are kept." : ""}`}</p>
        {failed.details ? <details className="small"><summary>Details</summary><pre className="mono" style={{ maxHeight: 240, overflow: "auto" }}>{failed.details}</pre></details> : null}
      </div> : null}
    </section>
  );
}

// A command of the person's that Workroom runs once a task of this project is finished (merged): in the project folder,
// on this machine, outside the sandbox, such as a build and a restart of what the project runs. Empty: none.
function ProjectAfterFinish({ p }: { p: any }) {
  const [command, setCommand] = useState(p.after_finish ?? "");
  const [why, setWhy] = useState("");
  const same = command.trim() === (p.after_finish ?? "");
  const save = async () => {
    setWhy("");
    try {
      await api("POST", `/api/projects/${p.id}/after-finish`, { command });
      toast(command.trim() ? "Saved: Workroom runs it after each Finish of this project's tasks." : "Saved: nothing runs after Finish.");
      await loadState().catch(() => {});
    } catch (e) { setWhy((e as Error).message); }
  };
  return (
    <section className="settings-sec" data-section="after-finish" id="ps-after"><h3 className="text-balance">After Finish</h3>
      <p className="dim small">Once you finish a task and its work is in {p.base_branch || "the base branch"}, Workroom runs this in the project folder, on this machine and outside the sandbox, as you would in a terminal: a build, a restart of what the project runs, a deploy. It runs the work you just read and finished. The task's conversation says how it ended; it keeps going if it restarts Workroom itself.</p>
      <div className="setting" data-key="after_finish">
        <div className="setting-text"><label className="setting-label" htmlFor="ps-after-command">Command after Finish</label><div className="setting-help">One shell command, run by bash, or by sh where the machine has no bash. It is given WORKROOM_TASK, WORKROOM_BRANCH, WORKROOM_BASE, WORKROOM_MERGE_COMMIT and WORKROOM_PROJECT. Empty: nothing runs.</div></div>
        <div className="setting-control"><input id="ps-after-command" type="text" className="mono" value={command} placeholder="e.g. make deploy (none)" autoComplete="off" spellCheck={false}
          onChange={(e) => { setCommand(e.target.value); setWhy(""); }} onKeyDown={(e) => { if (e.key === "Enter" && !same) void save(); }} /></div>
      </div>
      <div className="row"><span className="grow" /><button id="ps-after-save" type="button" disabled={same} onClick={() => void save()}>Save</button></div>
      {why && <p className="del small" role="alert">{why}</p>}
    </section>
  );
}

// The person's standing words for every agent that works on this project, as a Claude project's instructions are. The
// project's own AGENTS.md or CLAUDE.md is still read; these are for what is not in the project's files.
function ProjectInstructions({ p }: { p: any }) {
  const saved: string = p.instructions ?? "";
  const [text, setText] = useState(saved);
  const [why, setWhy] = useState("");
  // Saved here or elsewhere (another page, the API): the box shows what is saved now.
  useEffect(() => { setText(saved); }, [saved]);
  const same = text.trim() === saved;
  const save = async () => {
    setWhy("");
    try {
      await api("POST", `/api/projects/${p.id}/instructions`, { text });
      toast(text.trim() ? "Saved: every agent on this project follows them from its next turn." : "Saved: no instructions.");
      await loadState().catch(() => {});
    } catch (e) { setWhy((e as Error).message); }
  };
  return (
    <section className="settings-sec" data-section="instructions" id="ps-instructions"><h3 className="text-balance">Instructions</h3>
      <p className="dim small">What every agent that works on this project should know or always do: its purpose, how you like things done, where to look. Agents are told them at the start of each turn, before the project's own AGENTS.md or CLAUDE.md, which are still read.</p>
      <Textarea id="ps-instructions-text" className="min-h-32" rows={6} value={text} placeholder="e.g. This is the shop's website. Keep pages fast on phones. Ask before changing prices." spellCheck
        aria-label="Instructions for every agent on this project" onChange={(e) => { setText(e.target.value); setWhy(""); }} />
      <div className="row"><span className="dim small grow">{`${text.length} of 8000 characters`}</span><button id="ps-instructions-save" type="button" disabled={same} onClick={() => void save()}>Save the instructions</button></div>
      {why && <p className="del small" role="alert">{why}</p>}
    </section>
  );
}

// The project's coordinator, as a Claude project has one: an agent with a conversation of its own that starts this
// project's tasks and steers them. Off until the person turns it on; it wakes on news of the project, never on a timer.
function ProjectCoordinator({ p, st }: { p: any; st: any }) {
  const agents = useNamedAgents(String(p.id));
  const [on, setOn] = useState(p.lead_on === 1);
  const [agent, setAgent] = useState<string>(p.lead_agent ?? "");
  // It only proposes until the person says it may start tasks: starting work, and spending on it, is theirs to choose.
  const savedMay = p.lead_may === "make" ? "make" : "propose";
  const [may, setMay] = useState<string>(savedMay);
  const [wakes, setWakes] = useState(String(p.lead_wakes ?? 24));
  const [why, setWhy] = useState("");
  const lead = (st?.tasks ?? []).find((t: any) => t.id === p.lead_task && t.lead_of === p.id);
  const same = on === (p.lead_on === 1) && agent === (p.lead_agent ?? "") && may === savedMay
    && wakes === String(p.lead_wakes ?? 24);
  const send = async (body: any, done: string) => {
    setWhy("");
    try {
      const r = await api("POST", `/api/projects/${p.id}/coordinator`, body);
      toast(typeof r.started === "string" ? `Saved, but its conversation could not start: ${r.started}` : done);
      await loadState().catch(() => {});
    } catch (e) { setWhy((e as Error).message); }
  };
  const save = () => void send({ on, agent, may, wakes: Number(wakes) },
    !on ? "Saved: the coordinator is off. Its conversation stays as a quick chat." : p.lead_on === 1 ? "Saved: the coordinator uses this from its next turn."
      : "Saved: the coordinator is on and looks at where the project stands.");
  const agentOptions: Option[] = [["", "The project's own agent", "What a task of this project runs when nobody chooses"],
    ...agents.map((a: any): Option => [a.id, a.name, a.about || "A named agent from the Agents page"])];
  const mayOptions: Option[] = [["propose", "Proposes them to you", "Each task it would start waits in Needs you for your Start"],
    ["make", "Starts tasks itself", "It makes a task in this project and starts it, at most 3 a turn and 10 open"]];
  return (
    <section className="settings-sec" data-section="coordinator" id="ps-coordinator"><h3 className="text-balance">Coordinator</h3>
      <p className="dim small">An agent with a conversation of its own that keeps this project moving: it reads where each task stands (in short, not whole conversations), proposes tasks (or starts them, when you let it), messages their agents, and tells you what needs you. Workroom wakes it when a task it started ends a turn, fails or waits for you, and when any task ends: never on a timer, and not when nothing changed. It cannot answer a permission request, merge, finish or discard a task, or change a workflow, a rule or a setting.</p>
      <div className="setting" data-key="coordinator.on">
        <div className="setting-text"><label className="setting-label" htmlFor="ps-lead-on">On</label><div className="setting-help">Turned on, its conversation starts and it looks at the project. Turned off, it stops and its conversation stays as a quick chat.</div></div>
        <div className="setting-control"><Switch id="ps-lead-on" checked={on} onCheckedChange={(v) => { setOn(v); setWhy(""); }} aria-label="Turn the project's coordinator on" /></div>
      </div>
      <div className="setting" data-key="coordinator.agent">
        <div className="setting-text"><div className="setting-label">Runs as</div><div className="setting-help">A named agent of this project's organization, or the project's own agent. A change applies to a new conversation.</div></div>
        <div className="setting-control"><Choose id="ps-lead-agent" name="ps-lead-agent" label="Runs as" variant="field" value={agentOptions.some(([v]) => v === agent) ? agent : ""} onChange={(v) => { setAgent(v); setWhy(""); }} options={agentOptions} /></div>
      </div>
      <div className="setting" data-key="coordinator.may">
        <div className="setting-text"><div className="setting-label">Work it finds</div><div className="setting-help">Whether it starts tasks itself, inside this project and its budgets, or only proposes them.</div></div>
        <div className="setting-control"><Choose id="ps-lead-may" name="ps-lead-may" label="Work it finds" variant="field" value={may} onChange={(v) => { setMay(v); setWhy(""); }} options={mayOptions} /></div>
      </div>
      <div className="setting" data-key="coordinator.wakes">
        <div className="setting-text"><label className="setting-label" htmlFor="ps-lead-wakes">News a day</label><div className="setting-help">How often in a day news of the project may start it (1 to 200). Past that, news waits for its next turn.</div></div>
        <div className="setting-control"><input id="ps-lead-wakes" type="number" min={1} max={200} className="mono" value={wakes} onChange={(e) => { setWakes(e.target.value); setWhy(""); }} /></div>
      </div>
      <div className="row">
        {lead ? <button id="ps-lead-open" type="button" onClick={() => { hide("project-settings"); go(`task-${lead.id}`); }}>Open its conversation</button> : null}
        {lead && p.lead_on === 1 ? <button id="ps-lead-new" type="button" onClick={() => void send({ new: true }, "A new conversation started; the old one stays as a quick chat.")}>New conversation</button> : null}
        <span className="grow" /><button id="ps-lead-save" type="button" disabled={same} onClick={save}>Save the coordinator</button>
      </div>
      {why && <p className="del small" role="alert">{why}</p>}
    </section>
  );
}

// The word a workflow's schedule names this project by (`intake = "WORD"`): a schedule's items are made in the project
// of its organization that carries the word it names. One word a project; empty: none.
function ProjectIntake({ id, name, word, onSaved }: { id: number; name: string; word: string; onSaved: (v: any) => void }) {
  const [text, setText] = useState(word);
  const [why, setWhy] = useState("");
  const [dialog, confirm] = useConfirm();
  const saveWord = async (value: string | null) => {
    setWhy("");
    if (value !== null && word && value !== word && !(await confirm(intakeReplaceAsk(name, word, value)))) return;
    try {
      onSaved(await api("POST", `/api/projects/${id}/settings`, value === null ? { key: "intake", unset: true } : { key: "intake", value }));
      void queryClient.invalidateQueries({ queryKey: ["schedules"] });
    } catch (e) { setWhy((e as Error).message); }
  };
  const same = text.trim() === word;
  return (
    <section className="settings-sec" data-section="intake" id="ps-intake"><h3 className="text-balance">Schedules</h3>
      <p className="dim small">{word ? <>A schedule that names the word <span className="mono">{word}</span> makes its items in this project.</> : "No schedule makes items in this project. A workflow's schedule names a project by a word: give this project the word one names."}</p>
      <div className="row">
        <input id="ps-intake-word" className="mono grow" aria-label="The word schedules name this project by" placeholder="nightly" value={text} spellCheck={false} autoComplete="off" onChange={(e) => { setText(e.target.value); setWhy(""); }} />
        <button id="ps-intake-save" type="button" disabled={same || !text.trim()} onClick={() => void saveWord(text.trim())}>Save</button>
        {word && <button id="ps-intake-clear" type="button" onClick={() => void saveWord(null)}>Take it away</button>}
      </div>
      {why && <p className="del small" role="alert">{why}</p>}
      {dialog}
    </section>
  );
}

// What a person allowed for every task of a project, in answer to an agent's request, each with a way to take it back.
// These are answers, not settings: they hold at once, are written to the record, and do not change "Before you start".
function ProjectAllowed({ id, list, reload }: { id: number; list: any[]; reload: () => Promise<void> }) {
  return (
    <section className="settings-sec" data-section="allowed" id="ps-allowed"><h3 className="text-balance">Always allowed in this project</h3>
      <p className="dim small">{list.length ? "Your \"always allow\" answers for every task of this project. The rules above still win: a rule that refuses wins over these." : "Nothing yet. Answer a request with \"Always allow … in this project\" and it shows here."}</p>
      {list.map((r) => (
        <div className="row allowed-row" data-rule={r.id} key={r.id}><span className="mono grow">{r.words}</span>
          <span className="dim small allowed-when" title={r.until_ts ? `Given ${dateTime(r.created_ts)}; it lapses ${dateTime(r.until_ts)} and then asks again` : `Given ${dateTime(r.created_ts)}; it holds until you take it back`}>
            {r.until_ts ? `until ${new Date(r.until_ts * 1000).toLocaleDateString(undefined, { month: "short", day: "numeric" })}` : ago(r.created_ts)}</span>
          <button className="allowed-remove" type="button" onClick={async () => {
            const ok = await act(() => api("POST", `/api/projects/${id}/rules/${r.id}/remove`, {}), "Taken back: those requests ask again.");
            if (ok) await reload();
          }}>Take back</button></div>
      ))}
    </section>
  );
}
