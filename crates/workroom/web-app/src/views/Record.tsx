// The Record page (every step, each entry chained to the one before, and whether it checks out), the table a task's
// Record tab shows too, and the Sandbox page (what agents can and can't do, as "Before you start" says it).
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { useAppState } from "../lib/appState";
import { actionWords, detailWords, happenedAt, lateWords, useRecordActions, whoWords } from "../lib/recordWords";
import { showConsent, useConsent } from "../lib/consent";
import { titleIn } from "../lib/attempts";
import { openOrgOf, useHere } from "../lib/here";
import { FoldOut } from "@/components/app/fold-out";
import { ScopeLine, useScope } from "@/components/app/scope";
import { ErrorState } from "@/components/workbench/load-state";
import { CHOICE_WORDS, RULE_WORDS, useSettingWords } from "../lib/settingWords";
import { ConsentBody } from "./Consent";
import { openProjectSettings, openSettings } from "../lib/openSettings";
import { local } from "../lib/words";
import { clockTime } from "../lib/time";

function VerifyBanner({ ver, id }: { ver: any; id: string }) {
  return (
    <div className={`banner ${!ver.ok || ver.waiting?.only_in_memory ? "bad" : ver.waiting ? "info" : "ok"}`} id={id}>
      {ver.ok ? `The record checks out: ${ver.entries} entries, each chained to the one before, all ${ver.anchored} matched against the second copy.`
        : `The record does NOT check out: ${(ver.problems ?? []).map((p: any) => p.problem).join("; ")}`}
      {ver.waiting ? <div className="rec-waiting">{ver.waiting.words}</div> : null}
      {ver.command ? <FoldOut label="For the terminal: check it yourself"><div>This command makes the same check:</div><div className="small mono wrap-anywhere">{ver.command}</div></FoldOut> : null}
    </div>
  );
}
// The two reads a page with the record makes, each with what it gave or why it gave nothing (`unread`, `unchecked`): a
// read that failed says nothing of the record, so it is never told as one that does not check out.
type RecordRead = { rec?: any; ver?: any; unread: string; unchecked: string };
export async function readRecord(entries: string): Promise<RecordRead> {
  const [rec, ver] = await Promise.allSettled([api("GET", entries), api("GET", "/api/record/verify")]);
  const why = (r: PromiseSettledResult<any>) => (r.status === "rejected" ? String(r.reason?.message || "No answer came from Workroom") : "");
  return { rec: rec.status === "fulfilled" ? rec.value : undefined, ver: ver.status === "fulfilled" ? ver.value : undefined, unread: why(rec), unchecked: why(ver) };
}
const Unread = ({ title, why, again }: { title: string; why: string; again: () => void }) =>
  <div className="kit"><ErrorState name="record" title={title} body={why} onRetry={again} /></div>;
/** Whether the record checks out, or that it could not be read; with neither read, that is said once, here. */
export function RecordCheck({ read, id, again }: { read?: RecordRead; id: string; again: () => void }) {
  if (!read) return null;
  if (!read.unchecked) return <VerifyBanner ver={read.ver} id={id} />;
  return <Unread title={read.unread ? "The record could not be read" : "Whether the record checks out could not be read"}
    why={[...new Set([read.unread, read.unchecked].filter(Boolean))].join("; ")} again={again} />;
}
/** The entries, or that they could not be read. */
export function RecordEntries({ read, newestFirst = false, again }: { read?: RecordRead; newestFirst?: boolean; again: () => void }) {
  if (!read) return null;
  if (read.unread) return read.unchecked ? null : <Unread title="The entries could not be read" why={read.unread} again={again} />;
  return <RecordTable entries={newestFirst ? [...read.rec.entries].reverse() : read.rec.entries} />;
}
// The record as sentences ("You allowed Bash · Fix the login page"); each entry's own words, as written, fold out under it.
function RecordTable({ entries }: { entries: any[] }) {
  useSettingWords();
  useRecordActions();
  const st = useAppState();
  const titleOf = (id: string) => titleIn(st, Number(id)) || "a side question, or a task no longer listed";
  return (
    <table className="record">
      <thead><tr>{["#", "time", "who", "what"].map((x) => <th key={x}>{x}</th>)}</tr></thead>
      <tbody>{entries.map((e) => {
        const task = /^task\/(\d+)$/.exec(e.subject ?? "")?.[1];
        const words = local(actionWords(e));
        return (
          <tr key={e.seq} data-action={e.action}>
            <td className="r-seq">{e.seq}</td><td className="r-when">{clockTime(happenedAt(e))}{e.detail?.late ? <div className="dim small">written down later</div> : null}</td><td className="r-who">{whoWords(e)}</td>
            <td className="detail r-what"><details>
              <summary>{words.charAt(0).toUpperCase() + words.slice(1)}{task ? <span className="dim">{` · ${titleOf(task)}`}</span> : null}</summary>
              <div className="r-raw"><div><span className="dim">entry </span>{e.action}{e.subject ? <span className="dim">{` · ${e.subject}`}</span> : null}</div>{lateWords(e)}{detailWords(e.detail)}</div>
            </details></td>
          </tr>
        );
      })}</tbody>
    </table>
  );
}

// The record, newest first, read afresh each time the page is opened: the open organization's entries and this
// computer's own, or on the person's word all of them. Whether it checks out is always said of the whole.
export function RecordView() {
  const scope = useScope();
  const q = useQuery({
    queryKey: ["record-all", scope.query], refetchOnMount: "always",
    queryFn: () => readRecord(`/api/record?limit=500${scope.query}`),
  });
  const again = () => void q.refetch();
  return (
    <>
      <div className="view-head"><div><h1 className="text-balance">Record</h1><p className="dim">What was done here and by whom, step by step. If a line is changed afterwards, this page says so.</p></div></div>
      <div id="record-all-verify"><RecordCheck read={q.data} id="verify-all-banner" again={again} /></div>
      <div className="kit"><ScopeLine id="record-scope" scope={scope} more={scope.all ? undefined : q.data?.rec?.elsewhere ?? 0} /></div>
      <div id="record-all-body"><RecordEntries read={q.data} newestFirst again={again} /></div>
    </>
  );
}

// Where agents run and what they reach, as the page's state says.
// The sandbox in a few plain lines, for the header's popover.
export function SandboxFacts() {
  const a = useAppState()?.agent ?? {};
  const r: Record<string, string> = a.rules ?? {};
  const net: string[] = a.network ?? [];
  return (
    <dl className="facts">
      <dt>Where</dt><dd>{`On this machine, in a sandbox (${a.sandbox ?? "bubblewrap"}), on a copy of the task's files`}</dd>
      {a.some_open ? <><dt>Not all</dt><dd><b>The sandbox is off for some work.</b> Its agents run as you, and none of this holds them.</dd></> : null}
      <dt>Sees</dt><dd>its copy of the project only: not your home folder, keys or other projects</dd>
      <dt>Network</dt><dd>{net.length ? `only ${net.map((x) => x.replace(/:443$/, "")).join(", ")}` : "none at all"}</dd>
      {Object.keys(r).length ? <><dt>Rules</dt><dd>{Object.entries(r).map(([k, v]) => `${RULE_WORDS[`rules.${k}`]?.[0] ?? k.replaceAll("_", " ")}: ${CHOICE_WORDS[v] ?? v}`).join(" · ")}</dd></> : null}
    </dl>
  );
}

const RULE_KEYS = ["edits", "commands", "read_commands", "other_tools"];
// How a project's agents differ from every project's, in words: each rule and the network, only where they differ.
function differences(p: any, every: any): string[] {
  const out: string[] = [];
  const mine = p.agent ?? {};
  for (const k of RULE_KEYS) {
    const a = mine.rules?.[k], b = every.rules?.[k];
    if (a && b && a !== b) out.push(`${RULE_WORDS[`rules.${k}`]?.[0] ?? k}: ${CHOICE_WORDS[a] ?? a} (every project: ${CHOICE_WORDS[b] ?? b})`);
  }
  const net = (x: string[] | undefined) => (x ?? []).map((h) => h.replace(/:443$/, "")).join(", ");
  if (net(mine.network) !== net(every.network)) out.push(`Network: ${net(mine.network) || "none at all"} (every project: ${net(every.network) || "none"})`);
  if (mine.kind && every.kind && mine.kind !== every.kind) out.push(`Runs ${mine.kind}, not ${every.kind}`);
  const own: string[] = p.own_settings ?? [];
  if (own.some((k) => k === "agent.tools" || k === "agent.extra_ro")) out.push("Its own tool folders or read-only folders");
  return out;
}

// What agents can and can't do here, as the settings are now: the same words as "Before you start", with where to
// change each part, and each project that differs.
export function SandboxView() {
  const st = useAppState();
  const c = useConsent();
  const here = useHere();
  const scope = useScope();
  const projects: any[] = scope.st?.projects ?? [];
  return (
    <>
      <div className="view-head"><div><h1 className="text-balance">Sandbox</h1><p className="dim">What agents can and can't do on this machine, as your settings are now. This is the text of "Before you start".</p></div></div>
      <div id="sandbox-all" className="sandbox-page">
        {c ? <div id="sandbox-consent" className={`banner ${c.accepted ? "ok" : "info"}`}>
          {c.accepted ? `You accepted this${c.accepted_at ? ` on ${new Date(c.accepted_at * 1000).toLocaleString([], { dateStyle: "medium", timeStyle: "short" })}` : ""}.${c.covered ? " Agents can do no more now than then, so it holds." : ""}`
            : <>{c.changed?.length ? `Changed since you accepted it: ${c.changed.join(", ")}. ` : ""}No agent starts until you read it again.{" "}
              <button type="button" className="link" onClick={() => showConsent()}>Read and accept</button></>}
        </div> : null}
        <div className="row wrap sandbox-change">
          <span className="dim small">Change:</span>
          <button type="button" data-change="rules" onClick={() => void openSettings("rules")}>Rules</button>
          <button type="button" data-change="network" onClick={() => void openSettings("network")}>Network</button>
          <button type="button" data-change="agent" onClick={() => void openSettings("agent")}>Agent and folders</button>
        </div>
        {c?.text ? <div className="consent-body"><ConsentBody t={c.text} /></div> : <div className="panel"><SandboxFacts /></div>}
        <div className="cs-card" id="sandbox-projects"><div className="cs-head">By project</div>
          <div className="kit"><ScopeLine id="sandbox-scope" scope={scope} more={(st?.projects?.length ?? 0) - (here?.projects.length ?? 0)} /></div>
          {projects.length ? <ul className="plain">{projects.map((p) => {
            const diff = differences(p, st?.agent ?? {});
            return (
              <li key={p.id} data-project={p.id} className="sandbox-project">
                <div className="row"><b className="grow">{p.name || p.path}</b>
                  <button type="button" className="link" onClick={() => void openOrgOf(p.id).then((open) => { if (open) void openProjectSettings(p.id); })}>Settings of this project</button></div>
                {diff.length ? <ul className="plain small">{diff.map((d) => <li key={d}>{d}</li>)}</ul> : <div className="dim small">As every project.</div>}
              </li>
            );
          })}</ul> : <p className="dim small">No projects yet.</p>}
        </div>
      </div>
    </>
  );
}
