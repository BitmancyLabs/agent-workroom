// Adding a project is two steps: the folder is checked first and the checks are shown (what a task's copy will hold,
// and what will go wrong in it), then the person adds it. A check that fails keeps the Add button off.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { act, api } from "../lib/api";
import { rel } from "../lib/time";
import { Icon } from "../lib/icons";
import { loadState, useAppState } from "../lib/appState";
import { projectsIn, useHere } from "../lib/here";
import { Choose } from "../lib/Choose";
import { workspaceOptions } from "../lib/workspaces";
import { useOrg } from "../lib/org";
import { go, place } from "../lib/route";
import { byId, hide, show } from "../lib/overlay";
import { seconds } from "../lib/words";
import type { Check } from "../lib/queries";
import { toast } from "../lib/toast";

const STATUS_WORDS: Record<Check["status"], [string, string]> = { pass: ["ok", "ok"], warn: ["look at this", "warn"], fail: ["cannot be added", "bad"] };
export function ChecksTable({ v }: { v: any }) {
  return (
    <table className="pc-checks"><tbody>{v.checks.map((c: Check) => {
      const [word, cls] = STATUS_WORDS[c.status] ?? [c.status, ""];
      return (
        <tr data-check={c.name} key={c.name}>
          <th scope="row">{c.name}</th>
          <td>{c.words}{c.fix ? <pre className="pc-fix">{c.fix.join("\n")}</pre> : null}</td>
          <td className="pc-level"><span className={`pill ${cls}`}>{word}</span></td>
        </tr>
      );
    })}</tbody></table>
  );
}

// ------------------------------------------------------------------ finding the folder of a project

// Four ways to a project's folder besides typing its path: the git repositories Workroom finds on this machine,
// clicking through folders, cloning a repository from its address, and a new empty folder. Each ends with a folder
// path handed to `onPick`, which runs the same first-project checks a typed path gets; nothing is a project before
// its Add button. Used by the Add a project dialog and by the setup step.
// When work last happened in a folder: how long ago, or its date once that is two months back.
const lastWorked = (ts?: number) => (!ts ? "" : Date.now() / 1000 - ts > 86400 * 60 ? new Date(ts * 1000).toLocaleDateString() : rel(ts));
type PickTab = "found" | "browse" | "clone" | "new";
// What anyone has comes first, what only a programmer has after it. The third label is shortened on a phone.
const PICK_TABS: [PickTab, React.ReactNode][] = [["new", "New folder"], ["browse", "A folder I have"], ["found", <>Code projects<span className="wide-only"> found here</span></>], ["clone", "Clone"]];
/** Where the choice starts: on the code projects found when one of the projects there is a code project, else on a new
 *  folder, since a list of every repository on the machine says nothing to a person whose work is letters or plans. */
export const pickFrom = (projects: any[]): PickTab => (projects.some((p) => !p.history) ? "found" : "new");

// `picked`: the folder being checked now, marked so the person sees which row they chose.
function Item({ main, sub, pills, onClick, disabled, title, picked }: { main: string; sub?: string | null; pills: React.ReactNode; onClick: () => void; disabled?: boolean; title?: string | null; picked?: boolean }) {
  return (
    <button className="ap-item" type="button" disabled={disabled} onClick={onClick} title={title ?? undefined} aria-pressed={picked === undefined ? undefined : picked}>
      <span className="ap-main"><b>{main}</b>{sub ? <span className="mono dim ap-sub">{sub}</span> : null}</span>
      <span className="ap-pills">{pills}</span>
    </button>
  );
}
const Field = ({ label, children, note }: { label: string; children: React.ReactNode; note?: string }) => (
  <label className="field">{label}{children}{note ? <span className="dim small">{note}</span> : null}</label>
);

// `open` counts the openings: each one starts on the tab `from`, and what is found is looked for afresh the first time its
// tab shows, so a project added meanwhile is marked. Nothing is looked for before that. A press of the person's own (a tab,
// or typing in a box) keeps the tab shown, though `from` changes a moment later.
export function Picker({ id, className, onPick, open, picked, from }: { id: string; className: string; onPick: (path: string) => void; open: number; picked?: string; from: PickTab }) {
  // Until the person picks one (or types in it), it is `from`, which can change once the projects are read.
  const [chosen, setTab] = useState<PickTab | null>(null);
  const tab = chosen ?? from;
  const looked = useRef(0);
  const [home, setHome] = useState<string | null>(null);
  // Found on this machine.
  const [scan, setScan] = useState<any>(null);
  const [scanning, setScanning] = useState(false);
  const [status, setStatus] = useState("");
  const [filter, setFilter] = useState("");
  const look = useRef<HTMLInputElement>(null);
  // Browsing.
  const [dir, setDir] = useState<any>(null);
  const [hidden, setHidden] = useState(false);
  const where = useRef<HTMLInputElement>(null);
  // Cloning and a new folder.
  const url = useRef<HTMLInputElement>(null);
  const into = useRef<HTMLInputElement>(null);
  const cloneName = useRef<HTMLInputElement>(null);
  const [nameHint, setNameHint] = useState("from the address");
  const [cloning, setCloning] = useState(false);
  const newName = useRef<HTMLInputElement>(null);
  const parent = useRef<HTMLInputElement>(null);

  const run = async (root: string) => {
    setStatus("Looking for code projects…"); setScanning(true);
    let s: any;
    try { s = await api("POST", "/api/projects/scan", { root: root || undefined }); }
    catch (e) { setStatus(""); setScanning(false); toast((e as Error).message, true); return; }
    setScanning(false); setScan(s);
    const n = s.found.length;
    setStatus(`${n} code ${n === 1 ? "project" : "projects"} in ${s.root}, up to ${s.depth} folders down (${seconds(s.ms)}).` +
      (s.cut ? " It stopped early: look in a smaller folder to see more." : "") + " Hidden folders and tool folders such as node_modules are skipped.");
  };
  const browse = async (path?: string | null, showHidden = hidden) => {
    let v: any;
    try { v = await api("POST", "/api/folders", { path: path ?? dir?.path ?? undefined, hidden: showHidden }); }
    catch (e) { toast((e as Error).message, true); return; }
    setDir(v);
    if (v.home) setHome(v.home);
  };
  // What a tab shows when it comes up, without pressing it: browsing, or the search of the code projects found.
  const lookFor = (k: PickTab) => {
    if (k === "browse") void browse();
    // Looked for again where it looked last (the box is not drawn while another tab shows).
    if (k === "found" && looked.current !== open) { looked.current = open; void run(look.current?.value.trim() ?? scan?.root ?? ""); }
  };
  const choose = (k: PickTab) => { setTab(k); lookFor(k); };
  useEffect(() => {
    if (!open) return;
    // The home folder is known from the first listing; the other tabs start there.
    if (home === null) api("POST", "/api/folders", {}).then((v) => setHome(v.home ?? v.path)).catch(() => {});
    setTab(null); setFilter(""); lookFor(from);
  }, [open]); // eslint-disable-line react-hooks/exhaustive-deps
  // The projects are read after the opening, so `from` moves while nothing was picked: the tab shown follows it. While the
  // picker is not on the page it does nothing: `open` still counts this opening when the dialog has closed.
  useEffect(() => { if (open && !chosen && document.getElementById(id)?.offsetParent) { setFilter(""); lookFor(from); } }, [open, from, chosen]); // eslint-disable-line react-hooks/exhaustive-deps

  const clone = async () => {
    const address = url.current?.value.trim() ?? "";
    if (!address) { toast("Give the repository's address.", true); return; }
    setCloning(true);
    const r = await act(() => api("POST", "/api/projects/clone", { url: address, into: into.current?.value.trim() || undefined, name: cloneName.current?.value.trim() || undefined }), null);
    setCloning(false);
    if (r) { toast(`Cloned into ${r.path}.`); onPick(r.path); }
  };
  const fresh = async () => {
    const name = newName.current?.value.trim() ?? "";
    if (!name) { toast("Give the new folder a name.", true); return; }
    const r = await act(() => api("POST", "/api/projects/new-folder", { parent: parent.current?.value.trim() || undefined, name }), null);
    if (r) { toast(`Made ${r.path}.`); onPick(r.path); }
  };

  let pane: React.ReactNode = null;
  if (tab === "found") {
    const q = filter.trim().toLowerCase();
    const all: any[] = scan?.found ?? [];
    const rows = all.filter((f) => !q || `${f.name} ${f.path} ${f.origin ?? ""}`.toLowerCase().includes(q));
    pane = (
      <>
        <div className="row">
          <input type="search" className="grow" data-role="filter" value={filter} placeholder="Filter by name or path" aria-label="Filter" autoComplete="off" onChange={(e) => setFilter(e.target.value)} />
          <span className="dim small">in</span>
          <input ref={look} key={scan?.root ?? ""} type="text" className="mono grow" data-role="look" defaultValue={scan?.root ?? ""} placeholder="your home folder" aria-label="Look in" spellCheck={false} autoComplete="off"
            onKeyDown={(e) => { if (e.key === "Enter") void run(e.currentTarget.value.trim()); }} />
          <button type="button" data-role="scan" disabled={scanning} onClick={() => void run(look.current?.value.trim() ?? "")}>Scan</button>
        </div>
        <div className="dim small ap-status">{status}</div>
        <div className="ap-list" id={`${id}-found`}>
          {rows.length ? rows.map((f) => <Item key={f.path} main={f.name} sub={f.path} disabled={!!f.project} title={f.origin ? `origin: ${f.origin}` : null} picked={picked === undefined ? undefined : picked === f.path} onClick={() => onPick(f.path)}
            pills={<>{f.branch ? <span className="pill"><Icon name="branch" />{f.branch}</span> : <span className="pill warn">no branch</span>}
              {f.project ? <span className="pill ok">added</span> : null}<span className="dim small">{lastWorked(f.last)}</span></>} />)
            : all.length ? <div className="empty-note">Nothing matches the filter.</div>
            // Most people's work is in plain folders (Documents, say): any folder can be a project.
            : <div className="empty-note" data-role="none-found">No code projects here. Any folder can be a project, such as your Documents.
                {" "}<button type="button" className="link" data-role="show-folders" onClick={() => choose("browse")}>Show my folders</button> or start a new one.</div>}
        </div>
      </>
    );
  } else if (tab === "browse" && dir) {
    const v = dir;
    const name = v.path.split("/").filter(Boolean).pop() ?? "/";
    pane = (
      <>
        <div className="row">
          <button type="button" disabled={!v.parent} title="The folder above" onClick={() => void browse(v.parent)}>Up</button>
          <button type="button" disabled={!v.home || v.home === v.path} onClick={() => void browse(v.home)}>Home</button>
          <input ref={where} key={v.path} type="text" className="mono grow" data-role="where" defaultValue={v.path} aria-label="Folder" spellCheck={false} autoComplete="off"
            onKeyDown={(e) => { if (e.key === "Enter") void browse(e.currentTarget.value.trim()); }} />
        </div>
        <div className="ap-list" id={`${id}-folders`}>
          {v.entries.length ? v.entries.map((e: any) => <Item key={e.path} main={e.name} onClick={() => void browse(e.path)}
            pills={<>{e.git ? <span className="pill info">git</span> : null}{e.project ? <span className="pill ok">added</span> : null}</>} />)
            : <div className="empty-note">No folders in here.</div>}
        </div>
        <div className="row ap-foot">
          <label className="dim small"><input type="checkbox" checked={hidden} onChange={(e) => { setHidden(e.target.checked); void browse(v.path, e.target.checked); }} />{`Show hidden folders${v.hidden ? ` (${v.hidden})` : ""}`}</label>
          {v.cut ? <span className="dim small">Only the first 2000 folders are shown.</span> : null}
          <button className="primary quiet" type="button" data-role="use" disabled={!!v.project} onClick={() => onPick(v.path)}>
            {v.project ? `${name} is a project` : `Use ${name}`}</button>
        </div>
      </>
    );
  } else if (tab === "clone") {
    pane = (
      <div className="stack">
        <Field label="Repository address"><input ref={url} type="text" className="mono" data-role="url" aria-label="Repository address" placeholder="https://example.com/you/repo.git  or  git@example.com:you/repo.git" spellCheck={false} autoComplete="off"
          onChange={(e) => setNameHint((e.target.value.trim().replace(/\/+$/, "").split(/[/:]/).pop() ?? "").replace(/\.git$/, "") || "from the address")} /></Field>
        <div className="row ap-two">
          <Field label="Clone into"><input ref={into} key={home ?? ""} type="text" className="mono" data-role="into" aria-label="Clone into" defaultValue={home ?? ""} placeholder="your home folder" spellCheck={false} autoComplete="off" /></Field>
          <Field label="Folder name"><input ref={cloneName} type="text" className="mono" data-role="name" aria-label="Folder name" placeholder={nameHint} spellCheck={false} autoComplete="off" /></Field>
        </div>
        <div className="row"><button className="primary" type="button" data-role="clone" disabled={cloning} onClick={() => void clone()}>{cloning ? "Cloning…" : "Clone"}</button>
          <span className="dim small grow">Uses this machine's own git sign-in: SSH keys or a credential helper. Workroom runs nothing from the repository (no hooks, no submodules), and checks the clone before it becomes a project.</span></div>
      </div>
    );
  } else if (tab === "new") {
    pane = (
      <div className="stack">
        <div className="row ap-two">
          <Field label="Name"><input ref={newName} type="text" data-role="name" aria-label="Name" placeholder="e.g. field-notes" spellCheck={false} autoComplete="off" onKeyDown={(e) => { if (e.key === "Enter") void fresh(); }} /></Field>
          <Field label="In"><input ref={parent} key={home ?? ""} type="text" className="mono" data-role="parent" aria-label="In" defaultValue={home ?? ""} placeholder="your home folder" spellCheck={false} autoComplete="off" /></Field>
        </div>
        <div className="row"><button className="primary" type="button" data-role="create" onClick={() => void fresh()}>Create folder</button>
          <span className="dim small grow">For work that has no folder yet: writing, research, plans, a design, a new program. It starts empty. Agents work on copies, and nothing in it changes until you keep their work.</span></div>
      </div>
    );
  }
  return (
    <div id={id} className={className}>
      <div className="tabs picker-tabs" role="tablist">
        {PICK_TABS.map(([k, label]) => <button key={k} type="button" role="tab" data-pick={k} className={tab === k ? "on" : undefined} aria-selected={tab === k} onClick={() => choose(k)}>{label}</button>)}
      </div>
      {/* Whatever the person presses or types here keeps the tab shown. In capture: a button that opens another tab has the last word. */}
      <div className="picker-pane" onPointerDownCapture={() => setTab(tab)} onClickCapture={() => setTab(tab)} onInputCapture={() => setTab(tab)}>{pane}</div>
    </div>
  );
}

// ------------------------------------------------------------------ the Add a project dialog and its check

let checked: any = null;
let opened = 0;
const fns = new Set<() => void>();
const ping = () => { for (const fn of fns) fn(); };
const useStore = () => useSyncExternalStore((fn) => { fns.add(fn); return () => fns.delete(fn); }, () => `${opened}:${checked?.path ?? ""}:${checked?.n ?? 0}`);
let checks = 0;

// What the program says of a folder as a project (POST /api/projects/check), for Add a project and setup alike.
// Null when there is nothing to say: no path given or the check refused, both said in a toast, or a later check asked
// meanwhile, whose answer is the one that counts (a slow answer for the folder clicked first is dropped).
export async function checkFolder(path: string): Promise<any | null> {
  if (!path) { toast("Give a folder's path, or pick one above.", true); return null; }
  const n = ++checks;
  try {
    const v = await api("POST", "/api/projects/check", { path });
    return n === checks ? { ...v, n } : null;
  } catch (e) {
    if (n === checks) toast((e as Error).message, true);
    return null;
  }
}
// Add a folder that was checked. A plain folder is kept by Workroom (its history in Workroom's own data folder, nothing
// written into the folder), so nobody needs to know what git is. The project added, or null.
// It is put in the organization given: the open one, whose lists the person adds it from.
// `workspace`: the part of it, "" for none; left out where the person was not asked.
export const addChecked = (v: any, org: string, workspace?: string) => act(() => api("POST", "/api/projects", { path: v.path, keep_history: !!v.keep, org, workspace }), "Project added.");

export function openProjectDialog() {
  opened++;
  ping();
  show("project-dialog");
}
async function checkProject(path: string) {
  const v = await checkFolder(path);
  if (!v) return;
  checked = v;
  ping();
  show("project-check");
  setTimeout(() => { const add = byId("pc-add") as HTMLButtonElement | null; (add?.disabled ? byId("pc-back") : add)?.focus(); });
}

export function AddProjectDialog() {
  useStore();
  const st = useAppState();
  const { id: org } = useOrg();
  const path = useRef<HTMLInputElement>(null);
  const pick = (p: string) => { if (path.current) path.current.value = p; void checkProject(p); };
  return (
    <div className="panel add-project" role="dialog" aria-modal="true" aria-labelledby="project-dialog-title">
      <h2 className="text-balance" id="project-dialog-title">Add a project</h2>
      <p className="dim small">A project is a folder on this machine that agents work in: a program, a book, research, a design, any work that is files. Workroom checks the folder first and tells you what adding it will do.</p>
      <Picker id="project-picker" className="picker" onPick={pick} open={opened} from={pickFrom(projectsIn(st, org))} />
      <label className="field ap-typed" htmlFor="project-path">Or type a folder's path</label>
      <div className="row">
        <input ref={path} id="project-path" className="grow mono" type="text" placeholder="/absolute/path/to/a/folder" autoComplete="off" spellCheck={false}
          onKeyDown={(e) => { if (e.key === "Enter") void checkProject(e.currentTarget.value.trim()); }} />
        <button id="project-add" type="button" onClick={() => void checkProject(path.current?.value.trim() ?? "")}>Check this folder</button>
      </div>
      <div className="row spaced"><button id="project-cancel" className="quiet" type="button" onClick={() => hide("project-dialog")}>Cancel</button></div>
    </div>
  );
}

export function ProjectCheckDialog() {
  useStore();
  const v = checked;
  const { id: org } = useOrg();
  const here = useHere();
  // Picked for this adding: the next one starts with none again.
  const [picked, setPicked] = useState({ opened, id: "" });
  if (!v) return null;
  const all = here?.workspaces ?? [];
  const workspace = picked.opened === opened && all.some((w) => w.id === picked.id) ? picked.id : "";
  const add = async () => {
    const p = await addChecked(v, org, all.length ? workspace : undefined);
    if (p) {
      const typed = byId("project-path") as HTMLInputElement | null;
      if (typed) typed.value = "";
      hide("project-check"); hide("project-dialog");
      checked = null; ping();
      // What was made is shown: its own page, with the box to say what needs doing.
      await loadState().catch(() => {});
      go(place("project", [String((p as any).id)]));
    }
  };
  return (
    <div className="panel first-project" role="dialog" aria-modal="true" aria-labelledby="pc-title">
      <h2 className="text-balance" id="pc-title">{v.already ? `${v.name} is already a project` : `Add ${v.name} as a project?`}</h2>
      <p className="dim">Workroom checked the folder before it becomes a project, and changed nothing in it.</p>
      <div id="pc-path" className="mono pc-path">{v.path}</div>
      <div id="pc-body"><ChecksTable v={v} /></div>
      {all.length && v.ok && !v.already ? (
        <div className="kit mt-3 grid gap-1.5">
          <div className="text-sm font-semibold">Workspace</div>
          <Choose id="pc-workspace" name="add-workspace" variant="field" label="Workspace" options={workspaceOptions(all)} value={workspace} onChange={(id) => setPicked({ opened, id })} />
          <div className="text-xs text-muted-foreground">The part of your work it is listed under. You can change it later in the project's settings.</div>
        </div>
      ) : null}
      <div className="row spaced">
        <button id="pc-back" type="button" onClick={() => hide("project-check")}>Back</button>
        <button id="pc-add" className="primary" type="button" disabled={!v.ok || v.already} onClick={() => void add()}>Add project</button>
        <button id="pc-again" type="button" onClick={() => { const typed = byId("project-path") as HTMLInputElement | null; if (typed) typed.value = v.path; void checkProject(v.path); }}>Check again</button>
      </div>
    </div>
  );
}
