import { useState } from "react";
import { NO_WORKSPACE, useLookedAt } from "../lib/here";
import { useOrgPlace } from "../lib/org";
import { place } from "../lib/route";
import { useWorkflowsLive, workflowPlace } from "../lib/workflows";
import { Editor } from "./workflows/Editor";
import { List } from "./workflows/List";
import { NewWorkflow } from "./workflows/NewWorkflow";

// Which workflow is open, at which step and in which tab, is said by the address (#workflows/ORG/ID?step=S&view=text),
// so a link opens it there and a reload keeps it. Each pick here is written over the address before it.
export default function WorkflowsPage() {
  const { org, orgs, rest, query, placeHere } = useOrgPlace("workflows");
  const o = orgs.find((x) => x.id === org);
  // The workspace looked at stays in the address while one is open. A new workflow starts as that workspace's.
  const look = useLookedAt(), workspace = look.word;
  const looked = workspace === NO_WORKSPACE ? "" : workspace;
  const open = rest[0] ?? null;
  const [making, setMaking] = useState<{ from: string } | null>(null);
  useWorkflowsLive(["workflows", "workflow", "workflow-items", "project-workflows", "prompts", "prompt"]);
  // Also called when an answer comes back (a workflow made, one removed): not once the person is elsewhere.
  const openOne = (id: string | null) => placeHere(org, id ? workflowPlace(org, id, { workspace }) : place("workflows", [], { workspace }));
  return (
    <>
      {open
        ? <Editor key={`${org}/${open}`} org={org} orgRow={o} id={open} onBack={() => openOne(null)} onCopy={(from) => setMaking({ from })} />
        : <List org={org} orgName={o?.name ?? org} orgs={orgs} look={look} asked={query.use ? { id: query.use, project: query.project ?? "" } : null} onAsked={() => openOne(null)} onOpen={openOne} onNew={(from) => setMaking({ from })} />}
      <NewWorkflow org={org} orgRow={o} looked={looked} from={making?.from ?? null} open={making !== null} onClose={() => setMaking(null)} onMade={(id) => { setMaking(null); openOne(id); }} />
    </>
  );
}
