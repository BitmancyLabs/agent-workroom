import { useEffect, useState } from "react";
import { useQuery, type UseQueryResult } from "@tanstack/react-query";
import { Button } from "@/components/ui/button";
import { Picker, type PickOption } from "@/components/workbench/picker";
import { api } from "../../lib/api";
import { Field, FormDialog, NAME_FIRST, Refusal, TextInput } from "@/components/app/form";
import { useAppState } from "../../lib/appState";
import { projectsIn } from "../../lib/here";
import { canChoose, WHO, WhoCanUse, workspaceName } from "@/components/app/who-can-use";
import type { Org } from "../../lib/org";
import { againAgents, useAccounts, useOrgAgents } from "../../lib/queries";
import { preferredLogin, readiness, signedIn, type Account, type Accounts } from "../../lib/accounts";
import { lower1 } from "../../lib/words";
import { toast } from "../../lib/toast";
import { againWorkflows, useWorkflowExamples, useWorkflows, type Checked, type Example, type Listed, type WorkflowView } from "../../lib/workflows";
import { blankText, checkPrefill, copyText, DEFAULT_ID, edit, newId, workflowId, type Step } from "../../lib/workflowText";

const enc = encodeURIComponent;

// Templates: the built-in board and the examples, each a starting point that writes ordinary files. Then the
// organization's own workflows, to copy.
function startOptions(listed: Listed[], examples: Example[]): PickOption[] {
  const builtin = listed.find((w) => w.id === "simple");
  return [
    { value: "", label: "Blank", description: "one step, nothing else" },
    ...(builtin ? [{ value: builtin.id, label: builtin.name ?? builtin.id, description: `${builtin.steps} steps · ${builtin.about ?? ""}`, group: "Templates" }] : []),
    ...examples.map((x) => ({ value: `example:${x.id}`, label: x.name, description: `${x.steps} steps · ${x.about}`, group: "Templates" })),
    ...listed.filter((w) => w.id !== "simple").map((w) => ({ value: w.id, label: `Copy of ${w.name ?? w.id}`, description: `${w.steps} steps`, group: "Your workflows" })),
  ];
}

// A copy for others than its original: its steps may name agents that are the original's workspace's alone. Workroom reads
// both texts, and says which steps.
async function copyRefusal(
  org: string, orgRow: Org | undefined, sourceFor: string, to: string, sourceSteps: Step[], copyFor: (workspace: string) => string,
): Promise<string | null> {
  const read = (text: string) => api<Checked>("POST", `/api/orgs/${enc(org)}/workflows`, { text, check: true });
  const c = await read(copyFor(to));
  if (c.ok || !(await read(copyFor(sourceFor))).ok) return null;
  const steps = [...new Set((c.problems ?? []).map((p) => p.step).filter(Boolean))].map((id) => `“${sourceSteps.find((s) => s.id === id)?.name ?? id}”`);
  const its = workspaceName(orgRow, sourceFor), others = to ? workspaceName(orgRow, to) : "the whole organization";
  return `Not made: ${steps.length === 1 ? "the step" : "the steps"} ${steps.join(", ")} ${steps.length === 1 ? "names an agent" : "name agents"} that only ${its} can use, so the copy cannot be for ${others}. Make it for ${its}, or pick other agents in the original first.`;
}

function ExampleAccounts({ accountsQ, logins, chosen, loginOptions, onChange }: {
  accountsQ: UseQueryResult<Accounts>; logins: Account[]; chosen: Account | undefined; loginOptions: PickOption[]; onChange: (id: string) => void;
}) {
  return (
    <div className="grid gap-1.5">
      <span className="text-sm font-semibold">Its agents run as</span>
      {accountsQ.isPending ? <p id="wf-new-accounts-wait" role="status" className="text-xs text-muted-foreground">Asking your accounts… Make it waits for them.</p>
        : accountsQ.isError ? (
          <p id="wf-new-accounts-error" role="alert" className="text-xs text-destructive">
            {`Your accounts could not be read: ${(accountsQ.error as Error).message}. `}
            <button type="button" className="underline underline-offset-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" onClick={() => void accountsQ.refetch()}>Try again</button>
          </p>
        )
        : logins.length ? <Picker name="wf-new-account" label="Its agents run as" value={chosen?.id ?? ""} onChange={onChange} options={loginOptions} />
        : <p className="text-xs text-muted-foreground">No account is offered for tasks yet: its agents run as your default login until you change them.</p>}
      {chosen && !signedIn(chosen) && <p className="text-xs text-muted-foreground">{chosen.label} is not signed in yet. Sign it in on the Accounts page before its first task.</p>}
    </div>
  );
}

export function NewWorkflow({ org, orgRow, looked, from, open, onClose, onMade }: { org: string; orgRow: Org | undefined; looked: string; from: string | null; open: boolean; onClose: () => void; onMade: (id: string) => void }) {
  const q = useWorkflows(org);
  const [name, setName] = useState("");
  const [source, setSource] = useState("");
  const [why, setWhy] = useState("");
  const [busy, setBusy] = useState(false);
  // The command that tests the work, for an example that takes one: what this organization's projects already check
  // with, until the person writes another (null: not touched).
  const [check, setCheck] = useState<string | null>(null);
  // Whose it will be, once the person says so (null: not touched).
  const [whose, setWhose] = useState<string | null>(null);
  // A copy refused because its steps name agents of the workspace it is copied from: that workspace, which it can be for.
  const [instead, setInstead] = useState("");
  const st = useAppState();
  const examples = useWorkflowExamples().data?.examples ?? [];
  const agentsQ = useOrgAgents(org);
  // Read the agents afresh each time: what the example would add depends on them, and one may be made elsewhere.
  useEffect(() => { if (open) { setName(""); setSource(from ?? ""); setWhy(""); setRunsAs(""); setCheck(null); setWhose(null); setInstead(""); void agentsQ.refetch(); } }, [open, from]); // eslint-disable-line react-hooks/exhaustive-deps
  const ids = (q.data?.workflows ?? []).map((w) => w.id);
  const listed = (q.data?.workflows ?? []).filter((w) => w.ok);
  const options = startOptions(listed, examples);
  const example = source.startsWith("example:") ? examples.find((x) => `example:${x.id}` === source) : undefined;
  // A copy keeps the schedules of the one it is copied from as comments (copyText): the dialog says so.
  const copying = !!source && !example;
  // The workspace a new one is for: as the person says, else the one the copied workflow is for, else the one looked at.
  const sourceFor = copying ? listed.find((w) => w.id === source)?.workspace ?? "" : "";
  const workspace = whose ?? (sourceFor || looked);
  const sourceQ = useQuery<WorkflowView>({ queryKey: ["workflow", org, source], enabled: open && copying,
    queryFn: () => api("GET", `/api/orgs/${enc(org)}/workflows/${enc(source)}`) });
  const schedules = copying ? sourceQ.data?.workflow?.schedules?.length ?? 0 : 0;
  const projectCheck = checkPrefill(projectsIn(st, org).find((p) => (p.check_command ?? "").trim())?.check_command);
  const checkText = check ?? projectCheck;
  // What choosing the example adds besides the workflow: the agents and prompt files the organization has not got.
  const have = new Set((agentsQ.data?.agents ?? []).map((a) => a.id));
  const newAgents = example ? example.agents.filter((a) => !have.has(a.id)) : [];
  const keptAgents = example ? example.agents.filter((a) => have.has(a.id)) : [];
  // Which login the agents it adds run as: one a task can choose now. An example decides no provider for you; the
  // first ready one is picked, the agent every project runs first.
  const accountsQ = useAccounts({ enabled: !!example && newAgents.length > 0 });
  const loginsOf = (accounts: Account[]) => accounts.filter((a) => a.offered && a.found);
  // Unless the person picks one: their default login, else the first signed-in one, as for a new agent.
  const logins = loginsOf(accountsQ.data?.accounts ?? []);
  const [runsAs, setRunsAs] = useState("");
  const chosen = logins.find((a) => a.id === runsAs) ?? preferredLogin(logins);
  const loginOptions: PickOption[] = logins.map((a) => ({ value: a.id, label: a.label,
    description: `${a.kind_name}, ${lower1(readiness(a).words)}` }));
  // An example names the workflow it makes, unless a name of the person's own is written already: one click makes it.
  const exampleNames = new Set(examples.map((x) => x.name));
  const pick = (to: string) => {
    setSource(to); setInstead(""); setWhy("");
    const x = examples.find((e) => `example:${e.id}` === to);
    if (!name.trim() || exampleNames.has(name.trim())) { setName(x ? x.name : exampleNames.has(name.trim()) ? "" : name); setWhy(""); }
  };
  const make = async (to = workspace) => { setBusy(true); setInstead(""); try { await makeIt(to); } finally { setBusy(false); } };
  const makeIt = async (to: string) => {
    const n = name.trim().replace(/\s+/g, " ");
    if (!n) { setWhy(NAME_FIRST); return; }
    const id = workflowId(n, ids);
    let text = edit(blankText(id, n), { op: "top", key: "workspace", value: to });
    try {
      if (example) {
        // The agents it adds run as the login chosen here: until the accounts are read there is none to choose, and
        // they would be written as the default login. Made only once the accounts are known.
        let account = chosen;
        if (newAgents.length && !accountsQ.data) {
          const r = await accountsQ.refetch();
          if (!r.data) { setWhy(`Your accounts could not be read, so there is no login for the agents it adds to run as${r.error ? `: ${(r.error as Error).message}` : ""}. Try again.`); return; }
          const ls = loginsOf(r.data.accounts ?? []);
          account = ls.find((a) => a.id === runsAs) ?? preferredLogin(ls);
        }
        const r = await api("POST", `/api/orgs/${enc(org)}/workflow-examples/${enc(example.id)}`, { id, name: n, ...(account && newAgents.length ? { account: account.id } : {}),
          ...(example.takes_check && checkText.trim() ? { check: checkText.trim() } : {}) });
        const made = [...(r.agents ?? []).filter((a: { made: boolean }) => a.made).map((a: { id: string }) => `agent ${a.id}`),
          ...(r.prompts ?? []).filter((p: { made: boolean }) => p.made).map((p: { path: string }) => p.path)];
        toast(made.length ? `Made ${n}, with ${made.join(", ")}.` : `Made ${n}.`);
        againWorkflows();
        void againAgents();
        onMade(id);
        return;
      }
      if (source) {
        const original = (await api("GET", `/api/orgs/${enc(org)}/workflows/${enc(source)}`)).text;
        const copyFor = (ws: string) => copyText(original, id, n, ws);
        if (sourceFor && to !== sourceFor) {
          const refusal = await copyRefusal(org, orgRow, sourceFor, to, sourceQ.data?.workflow?.steps ?? [], copyFor);
          if (refusal) { setWhy(refusal); setInstead(sourceFor); return; }
        }
        text = copyFor(to);
      }
      await api("POST", `/api/orgs/${enc(org)}/workflows`, { text });
    } catch (e) { setWhy((e as Error).message); return; }
    toast(`Made ${n}.`);
    againWorkflows();
    onMade(id);
  };
  return (
    <FormDialog id="wf-new-form" submitId="wf-new-make" open={open} onOpenChange={(o) => !o && onClose()} busy={busy} busyText="Making…" onSubmit={() => void make()}
      title="New workflow" submit="Make it"
      description="A file of its own in this organization’s workflows folder. Nothing is added to it but what you start from.">
      <Field id="wf-new-name" label="Name">
        {(p) => <>
          <TextInput {...p} value={name} autoFocus onChange={(e) => { setName(e.target.value); setWhy(""); }} placeholder="Draft and check" />
          {name.trim() && <p className="font-mono text-xs text-muted-foreground">{workflowId(name.trim(), ids)}.yaml</p>}
          {name.trim() && newId(name.trim(), []) === DEFAULT_ID && (
            <p id="wf-new-default" className="text-xs text-muted-foreground">Not default.yaml: that file is what every new task of this organization gets, in each project that names no workflow. To make a workflow the default, name its file default.yaml in the workflows folder.</p>
          )}
        </>}
      </Field>
      <div className="grid gap-1.5">
        <span className="text-sm font-semibold">Start from</span>
        <Picker name="wf-new-from" label="Start from" value={source} onChange={pick} options={options} />
        {example && (
          <p id="wf-new-example" className="text-xs text-muted-foreground">
            {newAgents.length ? `Adds the agents ${newAgents.map((a) => a.name).join(" and ")}` : "Uses your agents"}
            {newAgents.length && keptAgents.length ? `, and uses your ${keptAgents.map((a) => a.name).join(" and ")}` : ""}
            {`. Adds its prompt files where this organization has none of that name (${example.prompts.join(", ")}). All are files you can change afterwards.`}
          </p>
        )}
      </div>
      {example?.takes_check && (
        <Field id="wf-new-check" label="Command that tests the work" optional
          hint={checkText.trim()
            ? "A step of its own runs it after each build. If it passes, the reviewer is shown its output; if it fails, the work goes back to the builder with what it printed."
            : "Optional, and you can add it later. Without one, nothing runs the tests, and the reviewer, which only reads, is shown no test results."}>
          {(p) => <TextInput {...p} name="check" mono value={checkText} placeholder="make test" onChange={(e) => { setCheck(e.target.value); setWhy(""); }} />}
        </Field>
      )}
      {schedules > 0 && (
        <p id="wf-new-schedules" className="text-xs text-muted-foreground">
          {`Its ${schedules === 1 ? "schedule is" : `${schedules} schedules are`} copied as comments, off: each would fire from both files. Take the # off in the copy to fire ${schedules === 1 ? "it" : "them"} from there instead.`}
        </p>
      )}
      {example && newAgents.length > 0 && (
        <ExampleAccounts accountsQ={accountsQ} logins={logins} chosen={chosen} loginOptions={loginOptions} onChange={setRunsAs} />
      )}
      {canChoose(orgRow, workspace) && (
        <div className="grid gap-1.5">
          <span className="text-sm font-semibold">{WHO}</span>
          {example ? <p id="wf-new-who-example" className="text-xs text-muted-foreground">The whole organization, as its agents are. You can give it to one workspace afterwards.</p>
            : <WhoCanUse name="wf-new-who" org={orgRow} value={workspace} begun={sourceFor ? "" : looked} onChange={(v) => { setWhose(v); setWhy(""); setInstead(""); }} />}
        </div>
      )}
      <Refusal id="wf-new-why" text={why} />
      {instead && (
        <Button id="wf-new-instead" type="button" variant="outline" className="wb-press h-10 justify-self-start rounded-full" disabled={busy}
          onClick={() => { setWhose(instead); setWhy(""); void make(instead); }}>Make it for {workspaceName(orgRow, instead)}</Button>
      )}
    </FormDialog>
  );
}
