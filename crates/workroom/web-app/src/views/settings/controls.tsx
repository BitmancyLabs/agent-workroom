// The controls a setting is drawn with, in the Settings window and in a project's: one row, and the control that fits it.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useRef, useState } from "react";
import { getAppState } from "../../lib/appState";
import { queryClient } from "../../lib/query";
import { Choose, type Option } from "../../lib/Choose";
import { CHOICE_WORDS, choiceLabel } from "../../lib/settingWords";
import { usableIn } from "../../lib/accounts";
import { useHere } from "../../lib/here";
import { looserThan } from "../../lib/levels";
import { Lock } from "lucide-react";
import { toast } from "../../lib/toast";
import { ListControl, NETWORK_PRESETS, NetworkPresets, PACKAGE_PRESETS, withPort } from "../../components/app/list-control";
import { FolderPick } from "../../components/app/folder-pick";
import { Switch } from "@/components/ui/switch";

// The lists a setting can be: how its items are joined in the file, and what an item looks like.
const LISTS: Record<string, [string, string]> = { "agent.kinds": [",", "an agent program (copilot, say) or an account's id"], "agent.fallback": [",", "an account's id, or claude for the default login, in order"], "agent.turns_at_once": [",", "an account's id and how many turns, e.g. qwen=1"], "agent.keep_for_me": [",", "an account's id and the percent you keep, e.g. claude=20"], "agent.egress": [",", "a site, e.g. registry.npmjs.org (port 443 unless you add :PORT)"], "agent.commands_egress": [",", "a site, e.g. pypi.org (port 443 unless you add :PORT)"], "agent.tools": [":", "a folder, e.g. /opt/tools/bin"], "agent.extra_ro": [",", "or type SOURCE=WHERE, e.g. /srv/data=/data"] };
// The default, as the setting's own description gives it: "(default ask)", "(default: `claude` found on PATH)". Words
// after a colon in it explain the default and are not part of it: "(default none: an item waits)" is "none".
export function defaultOf(r: any): string | null {
  const m = /\(default:? ([^);]*)/.exec(r.what ?? "");
  return m ? m[1].split(": ")[0].trim() : null;
}
const PLACES = ["agent.egress", "agent.commands_egress"];
const nothing = (key: string) => (key === "agent.egress" ? "Nothing: agents reach no network at all."
  : key === "agent.commands_egress" ? "Nothing: only the agent program itself reaches the places above." : "None.");

// Where a row's value lives:
//   own       the value set here (the file's for every project, the project's for one), null when not set
//   inherited the value in force when nothing is set here
//   save(v)   v null takes the value out
// `source`: the level the value in use comes from, for its chip (lib/levels.ts). `limit`: an organization's limit over a
// rule, whose looser words are locked here, with `limitBy` naming the organization. `everyone`: the organization sets it for
// everyone, said in place of the choice; a value set here can then only be taken out.
export type Scope = { everyone?: string; id: string; own: string | null; inherited: string | null; readonly?: boolean; from: string; source?: string; resetWords: string; unsetWords: string;
  means?: string; note?: string | null; limit?: string | null; limitBy?: string; save: (v: string | null) => void };
type Marks = { busy: string | null; saved: Record<string, number>; errors: Record<string, string | null> };

// What a dialog's rows share: which one is saving, which saved a moment ago, and what was refused where.
export function useSaver() {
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
// `words`: a person's own words, in any script, not a value of the settings file.
export function TextControl({ own, inherited, label, fid, words, save }: { own: string | null; inherited: string | null; label: string; fid: string; words?: boolean; save: (v: string | null) => void }) {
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
  return <input ref={ref} type="text" className={words ? undefined : "mono"} dir={words ? "auto" : undefined} defaultValue={own ?? ""} placeholder={inherited ?? ""} aria-label={label} data-fid={fid} autoComplete="off" spellCheck={false}
    onKeyDown={(e) => { if (e.key === "Enter") e.currentTarget.blur(); }} />;
}

// What agent.kinds can name, as the server lists it: each program that runs with its own default login, then each
// account, with whether its program is found on this machine.
type KindChoice = { word: string; name: string; kind: string; account: boolean; program: string; found: boolean; orgs?: string[] | null };

// agent.kinds as one switch for each program and account, each saying whether its program is installed. A word the
// list names that is neither (a typing mistake, an account taken out) is shown too, so it can be switched off. The
// default login's own program is offered always, so its switch is on and cannot be turned off here.
function KindsControl({ items, options, own, label, fid, busy, save }: { items: string[]; options: KindChoice[]; own: string; label: string; fid: (p: string) => string; busy: boolean; save: (list: string[]) => void }) {
  // An account that only other organizations may use is not named here, and stays as it is.
  const here = useHere();
  const usable = options.filter((o) => !here || usableIn({ orgs: o.orgs ?? undefined }, here.id));
  const more = options.length - usable.length;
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
      {usable.map((o) => row(o.word, o.account ? `${o.name} (account)` : o.name,
        o.found ? <span className="text-wb-s-green">{`Installed: ${o.program}`}</span> : `Not installed: ${o.program} was not found on this machine`, o.found))}
      {unknown.map((w) => row(w, w, "Neither an agent program nor an account: switch it off, or add the account", null))}
      {more ? <li data-kinds-elsewhere className="py-1.5 text-xs text-muted-foreground">{`${more} more ${more === 1 ? "account is" : "accounts are"} only for other organizations.`}</li> : null}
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
export function SettingRow({ r, scope, marks }: { r: any; scope: Scope; marks: Marks }) {
  const label: string = r.label ?? r.key, help: string = r.help ?? r.what;
  const own = scope.own;
  const shown = own ?? scope.inherited;
  const key = `${scope.id}:${r.key}`;
  const busy = marks.busy === key;
  const saved = !!marks.saved[key];
  const error = marks.errors[key];
  const fid = (part: string) => `${key}:${part}`;
  let control: React.ReactNode;
  if (scope.everyone) {
    control = <div className="setting-everyone flex items-start gap-1.5 text-sm"><Lock className="mt-0.5 size-3.5 flex-none text-muted-foreground" aria-hidden /><span className="min-w-0 wrap-anywhere">{scope.everyone}</span></div>;
  } else if (scope.readonly) {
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
      <ListControl label={label} items={items} hint={hint} empty={nothing(r.key)} fid={fid} normalize={PLACES.includes(r.key) ? withPort : undefined} save={saveList} />
      {PLACES.includes(r.key) ? <NetworkPresets of={r.key === "agent.egress" ? NETWORK_PRESETS : PACKAGE_PRESETS} items={items} save={saveList} fid={fid} /> : null}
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
        <div className="setting-key"><span className="mono">{r.key}</span>{" · "}<span className="setting-source rounded-full border border-border px-2 py-0.5 wrap-anywhere" data-source={scope.source ?? ""}>{scope.from}</span>
          {own !== null && !scope.readonly ? <>{" · "}<button className="link" type="button" data-fid={fid("reset")} onClick={() => scope.save(null)}>{scope.resetWords}</button></> : null}</div>
        {scope.note ? <div className="setting-note">{scope.note}</div> : null}
        {error ? <div className="setting-error" role="alert">{error}</div> : null}
      </div>
      <div className="setting-control">{control}</div>
    </div>
  );
}
