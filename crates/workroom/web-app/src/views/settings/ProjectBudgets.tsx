/* eslint-disable @typescript-eslint/no-explicit-any */
import { BudgetsOf, useBudgetsLive } from "@/components/app/budgets-of";
import { budgetForm } from "../../lib/budgets";
import { orgName, type Here } from "../../lib/here";
import { byId, hide, useOpen } from "../../lib/overlay";
import { go } from "../../lib/route";

// The limits that hold this project's work: its own, and those of what it is in.
export function ProjectBudgets({ p, here }: { p: any; here: Here }) {
  // The dialog stays in the page when it is closed.
  useBudgetsLive(useOpen(byId("project-settings")));
  const holds = [`org:${here.id}`, ...(p.workspace ? [`workspace:${here.id}/${p.workspace}`] : [])];
  return (
    <section className="settings-sec" data-section="budgets" id="ps-budgets"><h3 className="text-balance">Budgets</h3>
      <p className="dim small">The limits on what this project's agents use. At a limit no new turn starts; one that runs goes on to its end. A budget for an account, for a workflow or for each work item can stop its work too, and stands under Usage and budgets.</p>
      <div className="kit"><BudgetsOf className="text-sm" what="this project" counts={(b) => b.project === p.id || holds.includes(b.scope)}
        orgName={(id) => { const o = here.orgs.find((x) => x.id === id); return o ? orgName(o) : id; }}
        onSet={() => { hide("project-settings"); go(budgetForm({ project: p.id })); }} /></div>
    </section>
  );
}
