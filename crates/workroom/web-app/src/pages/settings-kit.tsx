// Shared building blocks for the full-page Global Settings and Project Settings views.
// Built to match the helm kit's SettingsForm visual grammar (two-column cards, sticky float Save/Discard bar, semantic
// tokens only) while supporting Workroom's rich controls (lists, presets, folder pickers, rules, switches, textareas).
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState, type ReactNode } from "react";
import { RotateCcw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { cn } from "@/lib/utils";
import type { SettingsPage as NavPage } from "@/components/workbench/settings-nav";
import { ListControl, NetworkPresets, withPort } from "../components/app/list-control";
import { FolderPick } from "../components/app/folder-pick";
import { Choose, type Option } from "../lib/Choose";
import { CHOICE_WORDS, choiceLabel, RULE_WORDS } from "../lib/settingWords";
import { getAppState } from "../lib/appState";
import { toast } from "../shell/toast";
import { defaultOf } from "./settings-meta";

// Lists a TOML setting can represent: separator and input hint.
export const LISTS: Record<string, [string, string]> = {
  "agent.kinds": [",", "an agent program (copilot, say) or an account's id"],
  "agent.fallback": [",", "an account's id, or claude for the default login, in order"],
  "agent.egress": [",", "a site, e.g. registry.npmjs.org (port 443 unless you add :PORT)"],
  "agent.tools": [":", "a folder, e.g. /opt/tools/bin"],
  "agent.extra_ro": [",", "or type SOURCE=WHERE, e.g. /srv/data=/data"],
};

const nothingFor = (key: string) => (key === "agent.egress" ? "Nothing: agents reach no network at all." : "None.");

export type KindChoice = { word: string; name: string; kind: string; account: boolean; program: string; found: boolean };

/** Two-column section card matching SettingsForm's visual layout. */
export function SectionCard({ id, title, body, children }: { id?: string; title: ReactNode; body?: ReactNode; children: ReactNode }) {
  return (
    <section id={id} className="wb-enter wb-lift grid grid-cols-[minmax(0,1fr)] gap-5 rounded-2xl border bg-card p-4 md:grid-cols-[minmax(0,15rem)_minmax(0,1fr)] md:gap-8 md:p-5">
      <div className="min-w-0">
        <h2 className="text-balance font-display text-lg font-bold tracking-tight">{title}</h2>
        {body ? <p className="mt-1 text-sm text-muted-foreground">{body}</p> : null}
      </div>
      <div className="min-w-0 space-y-5">{children}</div>
    </section>
  );
}

/** Compact callout inside a section card (info or warning, semantic tokens only). */
export function Callout({ id, tone = "muted", title, body, action }: { id?: string; tone?: "muted" | "amber"; title: ReactNode; body: ReactNode; action?: ReactNode }) {
  return (
    <div id={id} role={tone === "amber" ? "note" : undefined}
      className={cn("flex flex-wrap items-center justify-between gap-3 rounded-xl border p-3.5 text-sm",
        tone === "amber" ? "border-wb-s-amber/30 bg-wb-s-amber-bg text-foreground" : "border-border bg-muted/40 text-foreground")}>
      <div className="min-w-0 flex-1">
        <div className={cn("font-semibold", tone === "amber" && "text-wb-s-amber")}>{title}</div>
        <div className="mt-0.5 text-xs text-muted-foreground">{body}</div>
      </div>
      {action}
    </div>
  );
}

/** Horizontal section strip shown only on phones/tablets where the sidebar is collapsed behind a drawer. */
export function MobileSectionStrip({ pages, active, onOpen, id }: { pages: NavPage[]; active: string; onOpen: (id: string) => void; id?: string }) {
  return (
    <nav id={id} aria-label="Settings sections" className="flex flex-wrap gap-1.5 pb-1 md:hidden">
      {pages.map((p) => {
        const Icon = p.icon;
        const on = p.id === active;
        return (
          <button key={p.id} type="button" data-section={p.id} aria-current={on ? "page" : undefined} onClick={() => onOpen(p.id)}
            className={cn("wb-press inline-flex h-9 shrink-0 items-center gap-1.5 rounded-full border px-3 text-sm font-medium whitespace-nowrap transition-colors duration-(--wb-dur-micro) focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
              on ? "border-primary/40 bg-primary/10 text-primary" : "border-border bg-card text-muted-foreground hover:text-foreground")}>
            {Icon ? <Icon className="size-3.5" /> : null}
            {p.label}
          </button>
        );
      })}
    </nav>
  );
}

/** Sticky bottom unsaved-changes bar matching SettingsForm. */
export function SaveBar({ id, count, busy, error, onSave, onDiscard }: { id?: string; count: number; busy: boolean; error?: string | null; onSave: () => void; onDiscard: () => void }) {
  if (count === 0 && !busy) return null;
  return (
    <section id={id} aria-label="Unsaved changes"
      className="wb-float fixed inset-x-3 bottom-3 z-40 mx-auto flex max-w-2xl flex-wrap items-center gap-3 rounded-2xl border bg-card px-4 py-3 max-[640px]:bottom-[calc(4rem+env(safe-area-inset-bottom))]">
      <div className="mr-auto min-w-0 text-sm">
        <span className="wb-num font-semibold">{count}</span> unsaved {count === 1 ? "change" : "changes"}
        {error ? <p role="alert" className="mt-0.5 text-xs font-medium text-destructive">{error}</p> : null}
      </div>
      <Button type="button" variant="ghost" className="wb-press rounded-full" disabled={busy} onClick={onDiscard}>Discard</Button>
      <Button id={id ? `${id}-submit` : undefined} type="button" className="wb-glow wb-press rounded-full px-5" disabled={busy} onClick={onSave}>
        {busy ? "Saving…" : "Save changes"}
      </Button>
    </section>
  );
}

/** agent.kinds rendered as switches with installation status. */
function KindsControl({ items, options, own, label, fid, disabled, save }: {
  items: string[]; options: KindChoice[]; own: string; label: string; fid: (p: string) => string; disabled: boolean; save: (list: string[]) => void;
}) {
  const unknown = items.filter((w) => !options.some((o) => o.word === w));
  const set = (word: string, on: boolean) => save(on ? [...items.filter((w) => w !== word), word] : items.filter((w) => w !== word));
  const row = (word: string, name: string, status: ReactNode, found: boolean | null) => {
    const always = word === own;
    const id = `kinds-${word}`;
    return (
      <li key={word} data-kind={word} data-found={found === null ? "unknown" : String(found)} className="flex items-start gap-3 py-1.5">
        <Switch id={id} checked={always || items.includes(word)} disabled={disabled || always} data-fid={fid(word)} aria-label={`Offer ${name} for a task`}
          onCheckedChange={(on) => set(word, on)} />
        <label htmlFor={id} className="grid gap-0.5 text-sm">
          <span>{name} <span className="font-mono text-xs text-muted-foreground">{word}</span></span>
          <span className="text-xs text-muted-foreground">{always ? "The default login’s program: offered always." : status}</span>
        </label>
      </li>
    );
  };
  return (
    <ul className="grid gap-1" role="group" aria-label={label}>
      {options.map((o) => row(o.word, o.account ? `${o.name} (account)` : o.name,
        o.found ? <span className="text-wb-s-green">{`Installed: ${o.program}`}</span> : `Not installed: ${o.program} was not found on this machine`, o.found))}
      {unknown.map((w) => row(w, w, "Neither an agent program nor an account: switch it off, or add the account", null))}
    </ul>
  );
}

/** Browse button to add a read-only reference folder mounted at the same path. */
function ReadOnlyFolder({ id, items, save }: { id: string; items: string[]; save: (items: string[]) => void }) {
  const [open, setOpen] = useState(false);
  if (!open) return <Button type="button" variant="outline" size="sm" id={`${id}-pick`} className="wb-press rounded-full" onClick={() => setOpen(true)}>Add a folder…</Button>;
  return (
    <div className="legacy w-full">
      <FolderPick id={`${id}-folders`} words="Let agents read this folder" onCancel={() => setOpen(false)} use={(p) => {
        if (/[,=]/.test(p)) { toast("A folder whose name holds a comma or = cannot be listed here: type it as SOURCE=WHERE in a terminal's settings file.", true); return; }
        setOpen(false);
        const item = `${p}=${p}`;
        if (!items.includes(item)) save([...items, item]);
      }} />
    </div>
  );
}

export type FieldScope = {
  id: string;
  /** Draft value (when edited) or saved value; null means unset/inherit. */
  own: string | null;
  /** Whether the user has edited this field relative to the last saved value. */
  dirty?: boolean;
  /** Inherited or default value shown as placeholder/context. */
  inherited: string | null;
  readonly?: boolean;
  overridden?: boolean;
  from: string;
  resetWords: string;
  unsetWords: string;
  means?: string;
  note?: string | null;
  error?: string | null;
  showKeys?: boolean;
  onChange: (v: string | null) => void;
};

/** One TOML setting field row styled for the kit cards. */
export function SettingFieldRow({ r, scope }: { r: any; scope: FieldScope }) {
  const label: string = r.label ?? r.key;
  const help: string = r.help ?? r.what;
  const own = scope.own;
  const shown = own ?? scope.inherited;
  const key = `${scope.id}:${r.key}`;
  const fid = (part: string) => `${key}:${part}`;

  let control: ReactNode;
  if (scope.readonly) {
    control = <div className="max-w-md break-all font-mono text-xs text-muted-foreground">{shown ?? ""}</div>;
  } else if (r.choices && r.key.startsWith("rules.")) {
    control = (
      <div className="inline-flex max-w-full flex-wrap rounded-2xl border bg-muted/40 p-0.5 sm:rounded-full" role="group" aria-label={label}>
        {r.choices.map((c: string) => {
          const active = shown === c;
          return (
            <button key={c} type="button" data-value={c} data-fid={fid(c)} aria-pressed={active}
              onClick={() => scope.onChange(c)}
              className={cn("wb-press h-8 rounded-full px-3 text-xs font-medium transition-colors duration-(--wb-dur-micro) focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring sm:px-3.5",
                active ? "bg-background text-foreground shadow-sm" : "text-muted-foreground hover:text-foreground")}>
              {CHOICE_WORDS[c] ?? c}
            </button>
          );
        })}
      </div>
    );
  } else if (r.choices) {
    const def = scope.inherited;
    const options: Option[] = [
      ["", def ? `${scope.unsetWords.replace(/ \(.*\)$/, "")} (${choiceLabel(r, def)[0]})` : scope.unsetWords, def ? choiceLabel(r, def)[1] : ""],
      ...r.choices.map((c: string): Option => [c, ...choiceLabel(r, c)]),
    ];
    control = <Choose name={`setting-${r.key}`} variant="field" className="w-full max-w-xs" label={label} options={options} value={own ?? ""} onChange={(x) => scope.onChange(x || null)} />;
  } else if (r.key === "agent.kinds" && r.options) {
    const listed = own === null && shown === defaultOf(r) ? "" : shown;
    const items = (listed ?? "").split(",").map((x: string) => x.trim()).filter(Boolean);
    control = <KindsControl items={items} options={r.options} own={r.own_kind ?? "claude"} label={label} fid={fid} disabled={false} save={(list) => scope.onChange(list.length ? list.join(",") : null)} />;
  } else if (LISTS[r.key]) {
    const [sep, hint] = LISTS[r.key];
    const listed = own === null && r.key === "agent.egress" && (shown === null || shown === defaultOf(r)) ? (getAppState()?.agent?.network ?? []).join(sep)
      : own === null && shown !== null && shown === defaultOf(r) && /^(none|nothing)$/i.test(shown) ? "" : shown;
    const items = (listed ?? "").split(sep).map((x: string) => x.trim()).filter(Boolean);
    const saveList = (list: string[]) => scope.onChange(list.length ? list.join(sep) : r.key === "agent.egress" ? "" : null);
    control = (
      <div className="legacy flex flex-col items-start gap-2">
        <ListControl label={label} items={items} hint={hint} empty={nothingFor(r.key)} fid={fid} normalize={r.key === "agent.egress" ? withPort : undefined} save={saveList} />
        {r.key === "agent.egress" ? <NetworkPresets items={items} save={saveList} fid={fid} /> : null}
        {r.key === "agent.extra_ro" ? <ReadOnlyFolder id={`${scope.id}-extra-ro`} items={items} save={saveList} /> : null}
      </div>
    );
  } else {
    const inputId = `field-${scope.id}-${r.key.replace(/\./g, "-")}`;
    control = (
      <Input id={inputId} type="text" value={own ?? ""} placeholder={scope.inherited ?? ""} aria-label={label} data-fid={fid("text")}
        autoComplete="off" spellCheck={false} className="max-w-md font-mono text-sm"
        onChange={(e) => scope.onChange(e.target.value === "" ? null : e.target.value)} />
    );
  }

  return (
    <div className="setting space-y-2" data-key={r.key}>
      <div className="flex flex-wrap items-baseline gap-2">
        <Label className="setting-label text-sm font-semibold">{label}</Label>
        {scope.dirty ? <span className="rounded-full bg-wb-s-amber-bg px-2 py-0.5 font-mono text-[10.5px] font-medium text-wb-s-amber">unsaved</span> : null}
        {r.restart ? <span className="rounded-full bg-muted px-2 py-0.5 font-mono text-[10.5px] text-muted-foreground" title="Saved, and used from the next start of Workroom">after restart</span> : null}
        {own !== null && !scope.readonly ? (
          <button type="button" data-fid={fid("reset")} onClick={() => scope.onChange(null)}
            className="ml-auto inline-flex items-center gap-1 text-xs text-muted-foreground hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
            <RotateCcw className="size-3" />{scope.resetWords}
          </button>
        ) : null}
      </div>
      <p className="text-xs text-muted-foreground">{help}{scope.means ? ` ${scope.means}` : ""}</p>
      {control}
      {scope.showKeys || scope.id !== "all" ? (
        <div className="font-mono text-[11px] text-muted-foreground">
          {scope.showKeys ? <><span className="text-foreground/80">{r.key}</span> · {scope.from}</> : scope.from}
        </div>
      ) : null}
      {scope.note ? <p className="text-xs text-wb-s-amber">{scope.note}</p> : null}
      {scope.error ? <p role="alert" className="setting-error text-xs font-medium text-destructive">{scope.error}</p> : null}
    </div>
  );
}

/** Rule value meaning helper shared by Global & Project settings. */
export function ruleMeans(key: string, shown: string | null | undefined): string {
  const map = RULE_WORDS[key]?.[1];
  return map && shown && map[shown] ? `${CHOICE_WORDS[shown] ?? shown}: ${map[shown]}.` : "";
}
