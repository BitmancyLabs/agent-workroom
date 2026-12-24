// The settings' changes, newest first, as the record has them (GET /api/record?actions=settings.): when, who and what,
// in the record's own words, a setting named by its label on this page. Those about another organization's accounts,
// projects and the like are a number until all are asked for. Shown in Settings, under Changes.
import { useQuery } from "@tanstack/react-query";
import { ScopeLine, useScope } from "@/components/app/scope";
import { api } from "../lib/api";
import { actionWords, useRecordActions, whoWords } from "../lib/recordWords";

const SHOWN = 100;

const when = (at: number) => new Date(at * 1000).toLocaleString([], { dateStyle: "medium", timeStyle: "short" });

// What changed, in a few words: a setting by its label and what it was set to; anything else in the record's words.
export function changeWords(e: any, labelOf: (key: string) => string): string {
  const d = e.detail ?? {};
  const label = d.key ? labelOf(d.key) : "";
  const where = d.project ? ` in the project ${String(d.project).split("/").pop()}` : "";
  if (e.action === "settings.set" || e.action === "settings.project.set") return `set ${label} to ${d.value === "" ? "nothing" : d.value}${where}`;
  if (e.action === "settings.unset") return `set ${label} back to the default`;
  if (e.action === "settings.project.unset") return `set ${label}${where} back to every project's`;
  return actionWords(e);
}

// How the change was made, when not on this page: with workroom config in a terminal.
const viaWords = (e: any) => (e.detail?.via && e.detail.via !== "page" ? ` (${e.detail.via === "cli" ? "with workroom config" : e.detail.via})` : "");

export function SettingsChanges({ labelOf, n }: { labelOf: (key: string) => string; n: number }) {
  useRecordActions();
  const scope = useScope();
  const q = useQuery({ queryKey: ["settings-changes", n, scope.query], queryFn: () => api("GET", `/api/record?actions=settings.&limit=${SHOWN}${scope.query}`) });
  const entries: any[] = [...(q.data?.entries ?? [])].reverse();
  return (
    <div id="settings-changes" className="setting-extra">
      <div className="setting-help">Each change of these settings made on this page or with workroom config, newest first, from the record. A change made by editing the settings file by hand is not listed.</div>
      <div className="kit"><ScopeLine id="settings-changes-scope" scope={scope} more={scope.all ? undefined : q.data?.elsewhere ?? 0} /></div>
      {q.isError ? <div className="dim small">The record could not be read: {(q.error as Error).message}</div>
        : !entries.length ? <div className="dim small">{q.isLoading ? "Reading the record…" : "No change of the settings is in the record yet."}</div>
        : <ul className="plain settings-changes">{entries.map((e) => (
          <li key={e.seq ?? `${e.ts}-${e.action}`} data-action={e.action} data-key={e.detail?.key ?? ""} className="small">
            <span className="dim mono">{when(e.ts)}</span>{" "}<b>{whoWords(e)}</b>{" "}{changeWords(e, labelOf)}{viaWords(e)}
          </li>))}</ul>}
      {(q.data?.total ?? 0) > SHOWN ? <div className="dim small">The last {SHOWN} of {q.data.total}; the Record has every one.</div> : null}
    </div>
  );
}
