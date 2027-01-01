// What the person reads beside a request for a tool of a service on the internet (`mcp__ID__TOOL`): where the words go,
// what the service says of its tool, and, when that changed since they last had a say, the old words beside the new.
// The server gives it with the request (`service`, engine/services/table.rs). On the task's card and on Needs you alike.
import { CircleAlert } from "lucide-react";
import { writtenOut } from "../lib/unseen";
import { Fold, SaysOut } from "./WaitCard";

type Said = { description: string; takes: string[] };
export type Service = Said & { to: string; place: string; was?: Said };

const same = (a: Said, b: Said) => a.description === b.description && a.takes.join("\n") === b.takes.join("\n");
const Words = ({ label, s }: { label: string; s: Said }) => (
  <div className="whitespace-pre-line wrap-anywhere">
    <span className="font-semibold">{label} </span>{writtenOut(s.description) || "nothing."}{s.takes.length > 0 && <span className="block">It asks for: {writtenOut(s.takes.join(", "))}</span>}
    <SaysOut of={`${s.description}\n${s.takes.join(", ")}`} />
  </div>
);

export function ServiceAsk({ s }: { s?: Service | null }) {
  if (!s) return null;
  return (
    <div data-service-ask className="my-2 space-y-2 text-sm leading-5">
      <p>Workroom sends this to {s.to} ({s.place}) and gives the agent the answer.</p>
      {/* What changed is never folded away: it may stand at the end of a long text. */}
      {s.was ? (
        <div data-changed className="space-y-2 rounded-lg bg-wb-s-amber-bg px-3 py-2 text-foreground">
          <p className="font-medium"><CircleAlert className="mr-1.5 inline size-4 align-[-3px]" aria-hidden />The service changed what it says of this tool since you last had a say about it.</p>
          {same(s, s.was) && <p>The words below read the same: it changed something finer in how the tool is described to agents.</p>}
          <Words label="Before:" s={s.was} />
          <Words label="Now:" s={s} />
        </div>
      ) : <Fold><div className="text-muted-foreground"><Words label="The service says of the tool:" s={s} /></div></Fold>}
    </div>
  );
}

// A value a request holds, as text. One of several lines is quoted, so that it cannot pass for another thing the
// request says.
export const saidPlain = (v: unknown) => (typeof v === "string" && !/[\n\r]/.test(v) ? v : JSON.stringify(v));
/** What the call holds, a line for each thing it says; null when it is no such request. */
export function sentWords(p: { service?: Service | null; input?: Record<string, unknown> | null }): string | null {
  if (!p.service) return null;
  return Object.entries(p.input ?? {}).map(([k, v]) => `${k}: ${saidPlain(v)}`).join("\n") || "(nothing)";
}
