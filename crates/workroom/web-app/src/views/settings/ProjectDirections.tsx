// Which messages between this project and others go without asking the person (`engine/messages/always.rs`): an answer they
// gave on a message's card, listed here in both projects, each with a Stop. Nothing here allows one.
import { useQuery } from "@tanstack/react-query";
import { act, api } from "../../lib/api";
import { otherName } from "../../lib/me";
import { useLiveReread } from "../../lib/soon";
import { ago, dateTime } from "../../lib/time";

type Direction = { id: number; project: number; name: string; ts: number; person_id: string };

export function ProjectDirections({ id }: { id: number }) {
  const key = ["project-directions", id];
  const q = useQuery<{ out: Direction[]; in: Direction[] }>({ queryKey: key, queryFn: () => api("GET", `/api/projects/${id}/directions`) });
  useLiveReread([key], (e) => e.kind === "state", { ms: 150, mode: "debounce" });
  const row = (d: Direction, words: string) => (
    <div className="row allowed-row direction-row" data-direction={d.id} key={d.id}><span className="grow wrap-anywhere">{words}</span>
      <span className="dim small direction-who" title={dateTime(d.ts)}>{`allowed by ${otherName(d.person_id) ?? "you"}, ${ago(d.ts)} ago`}</span>
      <button className="direction-stop" type="button" aria-label={`Stop: ${words}`} onClick={async () => {
        await act(() => api("POST", `/api/projects/${id}/directions/${d.id}/stop`, {}), "Stopped: the next message asks you again. One that was sent stays sent.");
        await q.refetch();
      }}>Stop</button></div>
  );
  const none = q.data && !q.data.out.length && !q.data.in.length;
  return (
    <section className="settings-sec" data-section="directions" id="ps-directions"><h3 className="text-balance">Messages between projects</h3>
      <p className="dim small">A message to another project waits on a card for your yes. On the card you can always allow messages from the one project to the other. They then go without being shown to you first, and both projects list it here.</p>
      {q.isError ? <p className="small" role="alert">{`This could not be read: ${(q.error as Error).message}`}</p> : null}
      {none ? <p id="ps-directions-none" className="small">Nothing is always allowed: every message asks you.</p> : null}
      {q.data?.out.map((d) => row(d, `Agents of this project can message ${d.name} without asking you`))}
      {q.data?.in.map((d) => row(d, `Agents of ${d.name} can message this project without asking you`))}
    </section>
  );
}
