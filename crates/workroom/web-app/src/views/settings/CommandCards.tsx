/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { Switch } from "@/components/ui/switch";
import { goesOnline } from "../../lib/words";
import { CardFoot, CardRow, CommandRow, useCardSave } from "./cards";

// A card for one shell command of a project's: what it is for, its box and its Save (Enter in the box saves too).
// `id` begins the ids of its parts, `field` is the project's field that holds the command, and `path` is where under
// the project it is saved. `savedWords` and `emptiedWords` are said after a save, with a command and without one.
function CommandCard({ p, id, section, field, path, title, about, label, help, placeholder, button, savedWords, emptiedWords }: {
  p: any; id: string; section: string; field: string; path: string; title: string; about: React.ReactNode; label: string; help: string;
  placeholder: string; button: string; savedWords: string; emptiedWords: string;
}) {
  const saved: string = p[field] ?? "";
  const [command, setCommand] = useState(saved);
  const { why, edited, save } = useCardSave(`/api/projects/${p.id}/${path}`);
  const same = command.trim() === saved;
  const onSave = () => void save({ command }, { said: command.trim() ? savedWords : emptiedWords });
  return (
    <section className="settings-sec" data-section={section} id={id}><h3 className="text-balance">{title}</h3>
      <p className="dim small">{about}</p>
      <CommandRow name={field} id={`${id}-command`} label={label} help={help} value={command} placeholder={placeholder} same={same}
        onChange={(v) => { setCommand(v); edited(); }} onSave={onSave} />
      <CardFoot id={`${id}-save`} words={button} same={same} why={why} onSave={onSave} />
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

// The commands of the person's that Workroom runs once a task of this project is finished (merged): in the project
// folder, on this machine, outside the sandbox, such as a build and a restart of what the project runs. One for each
// task, and one for all that were finished together. Empty: none.
const GROUP_WAITS = "20"; // minutes, as GROUP_WAITS in the server's finish_command.rs
export function ProjectAfterFinish({ p }: { p: any }) {
  const was = { command: p.after_finish ?? "", waits: p.after_finish_waits !== "no", group: p.after_group ?? "", minutes: p.after_group_wait || GROUP_WAITS, held: p.after_group_waits !== "no" };
  const [command, setCommand] = useState<string>(was.command);
  const [waits, setWaits] = useState<boolean>(was.waits);
  const [group, setGroup] = useState<string>(was.group);
  const [minutes, setMinutes] = useState<string>(was.minutes);
  const [held, setHeld] = useState<boolean>(was.held);
  const { why, edited, save } = useCardSave(`/api/projects/${p.id}/after-finish`);
  const same = command.trim() === was.command && waits === was.waits && group.trim() === was.group && minutes.trim() === was.minutes && held === was.held;
  const onSave = () => void save({ command, next_waits: waits, group, group_minutes: Number(minutes.trim() || GROUP_WAITS), group_waits: held }, {
    said: command.trim() && group.trim() ? "Saved: Workroom runs the one after each Finish of this project's tasks, and the other once for all that were finished together."
      : command.trim() ? "Saved: Workroom runs it after each Finish of this project's tasks."
      : group.trim() ? "Saved: Workroom runs it once for all of this project's tasks that were finished together." : "Saved: nothing runs after Finish.",
  });
  return (
    <section className="settings-sec" data-section="after-finish" id="ps-after"><h3 className="text-balance">After Finish</h3>
      <p className="dim small">Once you finish a task and its work is in {p.base_branch || "the base branch"}, Workroom runs these in the project folder, on this machine and outside the sandbox, as you would in a terminal: a copy to a shared drive, a build, a restart of what the project runs. They run on the work you just read and finished. The task's conversation says how each ended; it keeps going if it restarts Workroom itself.</p>
      <CommandRow name="after_finish" id="ps-after-command" label="After each task"
        help="One shell command, run by bash, or by sh where the machine has no bash. It is given WORKROOM_TASK, WORKROOM_BRANCH, WORKROOM_BASE, WORKROOM_MERGE_COMMIT and WORKROOM_PROJECT. Empty: nothing runs."
        value={command} placeholder="e.g. make deploy (none)" same={same} onChange={(v) => { setCommand(v); edited(); }} onSave={onSave} />
      <CardRow name="after_finish_waits" label="The next task waits for it" htmlFor="ps-after-waits" help="On: the next finished task goes in only when this command has ended well, so it never sends out another task's work. If it does not end well, the line waits for you. Off: the next one goes in at once, for a command that takes long and does not mind.">
        <Switch id="ps-after-waits" checked={waits} onCheckedChange={(on) => { setWaits(on); edited(); }} aria-label="The next finished task waits for the command" />
      </CardRow>
      <CommandRow name="after_group" id="ps-after-group" label="One step for several finished tasks"
        help="Runs once for all tasks that finished close together, for example to publish them. It runs when no other finished task is on its way in, and those finished meanwhile are in the next run. It is given WORKROOM_TASKS and WORKROOM_TITLES in place of the task and its branch. Empty: nothing runs."
        value={group} placeholder="e.g. make publish (none)" same={same} onChange={(v) => { setGroup(v); edited(); }} onSave={onSave} />
      <CardRow name="after_group_wait" label="Minutes to wait for more" htmlFor="ps-after-group-wait" help="The longest the first finished task waits for the others before that step runs, while more are on their way.">
        <input id="ps-after-group-wait" type="text" inputMode="numeric" value={minutes} autoComplete="off" onChange={(e) => { setMinutes(e.target.value); edited(); }} onKeyDown={(e) => { if (e.key === "Enter" && !same) onSave(); }} />
      </CardRow>
      <CardRow name="after_group_waits" label="Finished tasks wait while it runs" htmlFor="ps-after-group-waits" help="On: nothing goes into the project while it runs, so the files it takes stay as they are. If it does not end well, the line waits for you. Off: others go in meanwhile, and one that does not end well stops nobody: the next run is for its tasks too. Only for a command that takes the version named in WORKROOM_MERGE_COMMIT, not the files in the folder.">
        <Switch id="ps-after-group-waits" checked={held} onCheckedChange={(on) => { setHeld(on); edited(); }} aria-label="Finished tasks wait while the step for several of them runs" />
      </CardRow>
      <CardFoot id="ps-after-save" words="Save" same={same} why={why} onSave={onSave} />
    </section>
  );
}

// What becomes of finished work that met newer work on the same thing, once its agent has put the two together: shown to
// the person first, or it goes in by itself. A command after Finish runs only on work the person has seen.
export function ProjectAfterCombine({ p }: { p: any }) {
  const saved = p.after_combine === "goes_in" ? "goes_in" : "";
  const [goes, setGoes] = useState<string>(saved);
  const { why, edited, save } = useCardSave(`/api/projects/${p.id}/after-combine`);
  const online = goesOnline(p), runs = online || !!(p.after_finish || p.after_group);
  return (
    <section className="settings-sec" data-section="after-combine" id="ps-combine"><h3 className="text-balance">After a clash is combined</h3>
      <p className="dim small">When two finished tasks changed the same thing, the agent of the later one puts the two together, and the others in line go in meanwhile.</p>
      <CardRow name="after_combine" label="When that is done" htmlFor="ps-combine-goes"
        help={online ? "Finished work of this project goes online, and only work you have seen is sent there. So you see combined work first." : runs ? "This project runs a command after Finish, and that runs only on work you have seen. So you see combined work first." : "Show me first: you look at the result and finish it. Let it go in: it goes in by itself once the project's check has passed, or at once where the project has none. A choice between two versions always comes to you."}>
        <select id="ps-combine-goes" value={runs ? "" : goes} disabled={runs} onChange={(e) => { setGoes(e.target.value); edited(); }}>
          <option value="">Show me first</option>
          <option value="goes_in">Let it go in</option>
        </select>
      </CardRow>
      <CardFoot id="ps-combine-save" words="Save" same={runs || goes === saved} why={why} onSave={() => void save({ goes_in: goes === "goes_in" }, {
        said: goes === "goes_in" ? "Saved: combined work goes in by itself." : "Saved: you see combined work before it goes in.",
      })} />
    </section>
  );
}
