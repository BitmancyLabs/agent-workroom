// The first few minutes, as a short path with a time on each step: an agent, a project, a first task. Each step is
// ticked from what is there, not from what was clicked, and the card goes once all three are done or it is hidden.
import { useState } from "react";
import { Check, Clock } from "lucide-react";
import { Button } from "@/components/ui/button";
import { useAccounts } from "../lib/queries";
import { readiness } from "../lib/accounts";
import { isChatProject } from "../lib/chats";
import { place, useNav } from "../lib/route";
import { openProjectDialog } from "./AddProject";
import { newTask } from "../lib/newTask";

const HIDDEN = "workroom.getting-started.hidden";

export function GettingStarted({ st }: { st: any }) { // eslint-disable-line @typescript-eslint/no-explicit-any
  const { go } = useNav();
  const [hidden, setHidden] = useState(() => { try { return localStorage.getItem(HIDDEN) === "1"; } catch { return false; } });
  const projects = (st?.projects ?? []).filter((p: { id: number }) => !isChatProject(st, p.id));
  const ran = (st?.tasks ?? []).some((t: { project_id: number; state: string }) => !isChatProject(st, t.project_id) && t.state !== "new");
  const busy = !st || hidden || (projects.length > 0 && ran);
  // Accounts are asked only while the card is shown: an agent counts once one is offered and ready to work.
  const accounts = useAccounts({ enabled: !busy }).data?.accounts ?? null;
  // A task that has run shows an agent works, whatever its sign-in says.
  const agent = ran || !!accounts?.some((a) => a.offered && readiness(a).tone === "green");
  if (busy) return null;
  const steps = [
    { id: "agent", done: agent, title: "Add an agent", time: "about 2 minutes", about: "A program you are signed in to, an API key, or a model server of your own.", label: "Open Accounts", run: () => go(place("accounts")) },
    { id: "project", done: projects.length > 0, title: "Add a project", time: "about 1 minute", about: "A folder of yours the agents work in. It does not need to use git.", label: "Add a project", run: () => openProjectDialog() },
    { id: "task", done: ran, title: "Run a first task", time: "about 2 minutes", about: "Say what you want done. The agent works on a copy, and asks you before anything your rules do not allow.", label: "New task", run: () => newTask() },
  ];
  const left = steps.filter((s) => !s.done);
  const next = left[0]?.id;
  const hide = () => { try { localStorage.setItem(HIDDEN, "1"); } catch { /* kept for this visit only */ } setHidden(true); };
  return (
    <section id="getting-started" aria-labelledby="getting-started-title" className="kit wb-enter mb-4 max-w-[860px] rounded-2xl border bg-card p-4">
      <div className="flex flex-wrap items-baseline gap-2">
        <h2 id="getting-started-title" className="text-base font-semibold text-balance">Get started in about 5 minutes</h2>
        <span className="text-xs text-muted-foreground">{`${steps.length - left.length} of ${steps.length} done`}</span>
        <span className="grow" />
        <Button id="getting-started-hide" type="button" variant="ghost" size="sm" onClick={hide}>Hide</Button>
      </div>
      {/* page.css draws the view this stands in, so the list says itself that it has no indent. On a phone a step's button
          goes below its words. */}
      <ol className="m-0 mt-3 grid list-none gap-2 p-0">
        {steps.map((s, i) => (
          <li key={s.id} data-step={s.id} data-done={s.done ? "yes" : "no"} className="flex items-start gap-x-3 gap-y-2 rounded-xl border px-3 py-2.5 max-[640px]:flex-wrap">
            <span className={`mt-0.5 flex size-6 shrink-0 items-center justify-center rounded-full border text-xs ${s.done ? "border-primary bg-primary text-primary-foreground" : ""}`} aria-hidden>
              {s.done ? <Check className="size-3.5" /> : i + 1}
            </span>
            <span className="grid min-w-0 grow gap-0.5 max-[640px]:basis-[calc(100%-2.25rem)]">
              <span className={`text-sm font-medium ${s.done ? "text-muted-foreground line-through" : ""}`}>{s.title}{s.done ? <span className="sr-only"> (done)</span> : null}</span>
              <span className="text-xs text-muted-foreground">{s.about}</span>
              {s.done ? null : <span className="flex items-center gap-1 text-xs text-muted-foreground"><Clock className="size-3" aria-hidden />{s.time}</span>}
            </span>
            {s.done ? null : <Button type="button" size="sm" className="max-[640px]:ml-9 max-[640px]:h-10" variant={s.id === next ? "default" : "outline"} data-run={s.id} onClick={s.run}>{s.label}</Button>}
          </li>
        ))}
      </ol>
    </section>
  );
}
