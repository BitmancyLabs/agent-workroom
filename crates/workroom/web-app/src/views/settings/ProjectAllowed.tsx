/* eslint-disable @typescript-eslint/no-explicit-any */
import { act, api } from "../../lib/api";
import { ago, dateTime } from "../../lib/time";
import { grantWords, UNNAMED } from "../../task/Asks";

// What a person allowed for every task of a project, in answer to an agent's request, each with a way to take it back.
// These are answers, not settings: they hold at once, are written to the record, and do not change "Before you start".
export function ProjectAllowed({ id, list, reload }: { id: number; list: any[]; reload: () => Promise<void> }) {
  return (
    <section className="settings-sec" data-section="allowed" id="ps-allowed"><h3 className="text-balance">Always allowed in this project</h3>
      <p className="dim small">{list.length ? "Your \"always allow\" answers for every task of this project. The rules above still win: a rule that refuses wins over these." : "Nothing yet. Answer a request with \"Always allow … in this project\" and it shows here."}</p>
      {list.map((r) => (
        <div className="row allowed-row" data-rule={r.id} key={r.id}>{r.tool === UNNAMED ? <span className="grow">{grantWords(r)}</span> : <span className="mono grow">{r.words}</span>}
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
