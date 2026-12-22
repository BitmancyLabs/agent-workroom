/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { api } from "../../lib/api";
import { loadState } from "../../lib/appState";
import { toast } from "../../lib/toast";

// A card for one shell command of a project's: what it is for, its box and its Save (Enter in the box saves too).
// `id` begins the ids of its parts, `field` is the project's field that holds the command, and `path` is where under
// the project it is saved. `savedWords` and `emptiedWords` are said after a save, with a command and without one.
function CommandCard({ p, id, section, field, path, title, about, label, help, placeholder, button, savedWords, emptiedWords }: {
  p: any; id: string; section: string; field: string; path: string; title: string; about: React.ReactNode; label: string; help: string;
  placeholder: string; button: string; savedWords: string; emptiedWords: string;
}) {
  const saved: string = p[field] ?? "";
  const [command, setCommand] = useState(saved);
  const [why, setWhy] = useState("");
  const same = command.trim() === saved;
  const save = async () => {
    setWhy("");
    try {
      await api("POST", `/api/projects/${p.id}/${path}`, { command });
      toast(command.trim() ? savedWords : emptiedWords);
      await loadState().catch(() => {});
    } catch (e) { setWhy((e as Error).message); }
  };
  return (
    <section className="settings-sec" data-section={section} id={id}><h3 className="text-balance">{title}</h3>
      <p className="dim small">{about}</p>
      <div className="setting" data-key={field}>
        <div className="setting-text"><label className="setting-label" htmlFor={`${id}-command`}>{label}</label><div className="setting-help">{help}</div></div>
        <div className="setting-control"><input id={`${id}-command`} type="text" className="mono" value={command} placeholder={placeholder} autoComplete="off" spellCheck={false}
          onChange={(e) => { setCommand(e.target.value); setWhy(""); }} onKeyDown={(e) => { if (e.key === "Enter" && !same) void save(); }} /></div>
      </div>
      <div className="row"><span className="grow" /><button id={`${id}-save`} type="button" disabled={same} onClick={() => void save()}>{button}</button></div>
      {why && <p className="del small" role="alert">{why}</p>}
    </section>
  );
}

// A command of the person's that Workroom runs on a task's work copy before its agent starts in a new sandbox (an
// install of the project's packages), in a sandbox of its own with no network, as the check. Empty: none.
export function ProjectSetup({ p }: { p: any }) {
  return <CommandCard p={p} id="ps-setup" section="setup" field="task_setup" path="setup" title="Setup before the agent starts"
    about="Workroom runs this on a task's work copy before the agent starts in a new sandbox (its first turn, and after the sandbox is made again), in a sandbox of its own with no network and no sign-in, as the check. What it installs is there when the agent starts, so the agent need not ask for packages it cannot download. When it fails, the conversation says so and the agent starts without it."
    label="Setup command" help="One shell command, such as an install from the package cache the sandbox is shown. Run by bash, or by sh where the machine has no bash. Empty: none."
    placeholder="e.g. npm ci (none)" button="Save the setup"
    savedWords="Saved: it runs before the agent starts in a new sandbox, from the next turn." emptiedWords="Saved: no setup." />;
}

// A command of the person's that Workroom runs once a task of this project is finished (merged): in the project folder,
// on this machine, outside the sandbox, such as a build and a restart of what the project runs. Empty: none.
export function ProjectAfterFinish({ p }: { p: any }) {
  return <CommandCard p={p} id="ps-after" section="after-finish" field="after_finish" path="after-finish" title="After Finish"
    about={<>Once you finish a task and its work is in {p.base_branch || "the base branch"}, Workroom runs this in the project folder, on this machine and outside the sandbox, as you would in a terminal: a build, a restart of what the project runs, a deploy. It runs the work you just read and finished. The task's conversation says how it ended; it keeps going if it restarts Workroom itself.</>}
    label="Command after Finish" help="One shell command, run by bash, or by sh where the machine has no bash. It is given WORKROOM_TASK, WORKROOM_BRANCH, WORKROOM_BASE, WORKROOM_MERGE_COMMIT and WORKROOM_PROJECT. Empty: nothing runs."
    placeholder="e.g. make deploy (none)" button="Save"
    savedWords="Saved: Workroom runs it after each Finish of this project's tasks." emptiedWords="Saved: nothing runs after Finish." />;
}
