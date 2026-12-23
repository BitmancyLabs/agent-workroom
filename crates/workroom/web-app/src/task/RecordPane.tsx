// The task's Record tab: the record's entries for this task (or all of the open organization's, which is the task's, and
// this computer's own; the Record page has the others'), and whether the record checks out.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { useHere } from "../lib/here";
import { RecordTable, VerifyBanner } from "../views/Record";

export function RecordPane({ id }: { id: number }) {
  const [all, setAll] = useState(false);
  const here = useHere();
  const org = here?.id;
  const q = useQuery({
    queryKey: ["task", id, "record", all ? org : null], enabled: !all || org !== undefined,
    queryFn: () => Promise.all([api("GET", all ? `/api/record?limit=1000&org=${encodeURIComponent(org!)}` : `/api/record?task=${id}&limit=400`), api("GET", "/api/record/verify")])
      .catch((e) => [{ entries: [], total: 0 }, { ok: false, problems: [{ problem: e.message }] }]),
  });
  const [rec, ver] = (q.data as any[]) ?? [null, null];
  return (
    <section id="pane-record">
      <div id="record-verify">{ver ? <VerifyBanner ver={ver} id="verify-banner" /> : null}</div>
      <label className="small dim"><input id="record-all" type="checkbox" checked={all} onChange={(e) => setAll(e.target.checked)} /> show every entry{here?.many ? ` of ${here.name}` : ""}, not this task's alone</label>
      <div id="record-body">{rec ? <RecordTable entries={rec.entries} /> : null}</div>
    </section>
  );
}
