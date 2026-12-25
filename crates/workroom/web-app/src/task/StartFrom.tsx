// The button on a message that starts a new task from before it, and the line in each of the two tasks that says where the
// other one is.
import { Split } from "lucide-react";
import { useContext, useState } from "react";
import { isArchived, setArchived } from "../lib/archive";
import { useHere } from "../lib/here";
import type { Block } from "./conversation";
import { FromTask, startFrom } from "./startFrom";

const WORDS = "Start a new task from here";

export function StartFrom({ message }: { message: number }) {
  const task = useContext(FromTask);
  const [busy, setBusy] = useState(false);
  if (task === null) return null;
  const open = async () => {
    setBusy(true);
    await startFrom(task, message);
    setBusy(false);
  };
  // The reply box keeps the focus until the form opens: on a phone it grows lower without it, and the button would move
  // away under the press.
  return <button type="button" className="start-from" onMouseDown={(e) => e.preventDefault()} aria-label={WORDS} disabled={busy} onClick={() => void open()}
    title={`${WORDS}: with the files and the conversation as they were before this message. This task stays as it is.`}>
    <Split className="size-4" aria-hidden="true" /></button>;
}

export function Begun({ b }: { b: Block & { t: "begun" } }) {
  const other = useHere()?.st?.tasks?.find((t: { id: number }) => t.id === b.task);
  return <div className="event begun" data-kind="note" data-entry={b.key.slice(1)}>
    <span>{b.text} </span>
    <a href={`#task-${b.task}`}>{b.older ? "Open that task" : "Open it"}</a>
    {b.older && other && !isArchived(other) ? <>
      <span>{" · "}</span>
      <button type="button" className="link begun-archive" title="It leaves the list. Its work and its conversation stay, and a message to it brings it back."
        onClick={() => void setArchived(b.task, true)}>Archive it, if you go on here</button>
    </> : null}
  </div>;
}
