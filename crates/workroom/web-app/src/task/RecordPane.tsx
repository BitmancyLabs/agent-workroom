// The task's Record tab: the record's entries for this task (or all of the open organization's, which is the task's, and
// this computer's own; the Record page has the others'), and whether the record checks out.
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useHere } from "../lib/here";
import { readRecord, RecordCheck, RecordEntries } from "../views/Record";

export function RecordPane({ id }: { id: number }) {
  const [all, setAll] = useState(false);
  const here = useHere();
  const org = here?.id;
  const q = useQuery({
    queryKey: ["task", id, "record", all ? org : null], enabled: !all || org !== undefined,
    queryFn: () => readRecord(all ? `/api/record?limit=1000&org=${encodeURIComponent(org!)}` : `/api/record?task=${id}&limit=400`),
  });
  const again = () => void q.refetch();
  return (
    <section id="pane-record">
      <div id="record-verify"><RecordCheck read={q.data} id="verify-banner" again={again} /></div>
      <label className="small dim"><input id="record-all" type="checkbox" checked={all} onChange={(e) => setAll(e.target.checked)} /> show every entry{here?.many ? ` of ${here.name}` : ""}, not this task's alone</label>
      <div id="record-body"><RecordEntries read={q.data} again={again} /></div>
    </section>
  );
}
