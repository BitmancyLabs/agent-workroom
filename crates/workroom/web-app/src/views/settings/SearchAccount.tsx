// Account chooser shown under web.search when "One of your accounts" is picked or active.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { Check, Circle } from "lucide-react";
import { api } from "../../lib/api";
import { usableIn } from "../../lib/accounts";
import { useHere } from "../../lib/here";
import { finds } from "../../lib/settingsFind";
import { cn } from "@/lib/utils";
import { SettingRow, type Scope } from "./controls";

export type SearchAccount = { id?: string; name?: string; orgs?: string[] | null; elsewhere?: boolean; can?: boolean; why?: string | null; note?: string | null };
export function searchAccountState(v: any, words: string[], networkTitle: string, pickAccount: boolean) {
  const searchRow = v.settings.find((x: any) => x.key === "web.search");
  const accountRow = v.settings.find((x: any) => x.key === "web.account");
  const searchVal = searchRow?.file_value ?? searchRow?.value ?? "";
  const wins = ["environment", "flag"].includes(accountRow?.by);
  const elsewhere = !!accountRow?.elsewhere;
  const current: string | null = wins ? (accountRow?.value ?? null) : (accountRow?.file_value ?? accountRow?.value ?? null);
  const envNote = wins ? (accountRow.file_value !== null ? `The file says "${accountRow.file_value}", but ${accountRow.variable} wins over it.` : `${accountRow.variable} decides this, over the file.`) : null;
  const matched = words.length > 0 && finds(words, networkTitle, accountRow?.label ?? "", accountRow?.help ?? "", "web.account");
  const show = pickAccount || searchVal === "account" || matched;
  const can = (v.search_accounts ?? []).some((a: any) => a.id === current && a.can);
  return { searchVal, current, elsewhere, envNote, show, can };
}
export async function pickSearchAccount(id: string) {
  let next = await api("POST", "/api/settings", { key: "web.account", value: id });
  if (next.settings.find((x: any) => x.key === "web.search")?.file_value !== "account")
    next = await api("POST", "/api/settings", { key: "web.search", value: "account" });
  return next;
}
export function WebSearchSetting({ row, scope, marks, v, words, networkTitle, save, setV, afterSave }: {
  row: any; scope: Scope; marks: any; v: any; words: string[]; networkTitle: string;
  save: (fid: string, call: () => Promise<void>) => Promise<void>; setV: (v: any) => void; afterSave: () => void;
}) {
  const [pickAccount, setPickAccount] = useState(false);
  const state = searchAccountState(v, words, networkTitle, pickAccount);
  const rowScope: Scope = {
    ...(pickAccount ? { ...scope, own: "account" } : scope),
    save: (value) => {
      if (value === "account" && !state.can) return setPickAccount(true);
      setPickAccount(false);
      scope.save(value);
    },
  };
  const onPick = (id: string) => void save("all:web.account", async () => {
    const next = await pickSearchAccount(id);
    setPickAccount(false); setV(next); afterSave();
  });
  return <div><SettingRow r={row} scope={rowScope} marks={marks} />
    <SearchAccountRow hidden={!state.show} accounts={v.search_accounts ?? []} current={state.current} elsewhere={state.elsewhere} active={state.searchVal === "account"} serverError={v.search_account_error ?? null}
      envNote={state.envNote} busy={marks.busy === "all:web.account" || marks.busy === "all:web.search"} error={marks.errors["all:web.account"] ?? null} onPick={onPick} />
  </div>;
}
export function SearchAccountRow({ hidden, accounts, current, elsewhere, active, serverError, envNote, busy, error, onPick }: {
  hidden?: boolean; accounts: SearchAccount[]; current: string | null; elsewhere?: boolean; active: boolean; serverError: string | null;
  envNote?: string | null; busy: boolean; error: string | null; onPick: (id: string) => void;
}) {
  const here = useHere();
  const usable = accounts.filter((a) => !a.elsewhere && (!here || usableIn({ orgs: a.orgs ?? undefined }, here.id)));
  const hiddenCount = accounts.length - usable.length;
  const blocked = active && !serverError && (!!elsewhere || (!!current && !usable.some((u) => u.id === current) && accounts.some((a) => a.elsewhere)));
  return (
    <div className="setting" data-key="web.account" data-search-accounts="" hidden={hidden}>
      <div className="setting-text">
        <div className="setting-label">Account that searches</div>
        <div className="setting-help">The search words go to the company behind that account, each search takes a little of its plan, and Workroom never uses paid extra use for it.</div>
        <div className="setting-key"><span className="mono">web.account</span></div>
        {envNote ? <div className="setting-note" data-search-env="">{envNote}</div> : null}
        {active && serverError ? <div className="setting-error" role="alert">{serverError}</div> : null}
        {blocked ? <div className="setting-error" role="alert">The chosen account is no longer allowed for this organization. Choose another account below, or switch Web searches go to above.</div> : null}
        {error ? <div className="setting-error" role="alert">{error}</div> : null}
        {!usable.some((a) => a.can) ? <div className="setting-note" data-search-no-account="">No account can search right now. Sign in to Claude Code (or add a Claude Code account with its own login folder) in Accounts.</div> : null}
        <ul className="plain mt-2 grid w-full min-w-0 gap-1.5" role="radiogroup" aria-label="Account that searches">
          {usable.map((a) => {
            const selected = active && current === a.id;
            const disabled = busy || !a.can || !!envNote;
            return (
              <li key={a.id} data-search-account={a.id} data-can={String(a.can)} className="min-w-0">
                <button type="button" role="radio" aria-checked={selected} disabled={disabled} onClick={() => { if (!disabled && !selected && a.id) onPick(a.id); }}
                  className={cn("flex w-full min-w-0 items-start gap-2 rounded-md border px-3 py-2 text-left text-sm transition-colors",
                    selected ? "border-primary bg-accent/40" : "border-border bg-background", a.can && !envNote ? "hover:bg-accent/50" : "cursor-not-allowed opacity-60")}>
                  {selected ? <Check className="mt-0.5 size-4 shrink-0 text-primary" aria-hidden /> : <Circle className="mt-0.5 size-4 shrink-0 text-muted-foreground" aria-hidden />}
                  <span className="min-w-0 flex-1 wrap-anywhere">
                    <span className="block font-medium">{a.name}{a.name !== a.id ? <>{" "}<span className="font-mono text-xs font-normal text-muted-foreground">{a.id}</span></> : null}</span>
                    {!a.can && a.why ? <span className="block text-xs text-muted-foreground">{a.why}</span> : null}
                    {a.can && a.note ? <span className="block text-xs text-muted-foreground" data-search-note="">{a.note}</span> : null}
                  </span>
                </button>
              </li>
            );
          })}
          {hiddenCount ? <li data-search-elsewhere="" className="text-xs text-muted-foreground">{hiddenCount === 1 ? "1 more account is" : `${hiddenCount} more accounts are`} only for other organizations.</li> : null}
        </ul>
      </div>
    </div>
  );
}
