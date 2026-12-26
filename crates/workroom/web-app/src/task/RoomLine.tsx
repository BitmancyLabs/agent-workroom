// A task that waits in line for room on its account or on the machine, or for the reset of a limit whose rest the person keeps
// for themselves, or until the person starts its agent again: its place, the person's three acts on it, and,
// where it waits for memory, the way to that setting. One that waits for other tasks to be finished is shown the same way:
// all there is to do about it is to start it now (its links, in the Details, say what it waits for).
import { Button } from "@/components/ui/button";
import { act, api } from "../lib/api";
import { openSettings } from "../lib/openSettings";
import { useNav } from "../lib/route";
import { notForRoom, type TaskLine } from "../lib/words";
import { PlaceInLine } from "./PlaceInLine";

export function RoomLine({ id, line, onDone }: { id: number; line: TaskLine; onDone?: () => void }) {
  const { go } = useNav();
  const say = (what: "first" | "now" | "out", done: string) =>
    void act(() => api("POST", `/api/tasks/${id}/line/${what}`, {}), done).then(() => onDone?.());
  const startNow = (
    <Button size="sm" variant="outline" data-line="now"
      onClick={() => void act(() => api("POST", `/api/tasks/${id}/start`, {}), "Starting it now, without waiting.").then(() => onDone?.())}>Start it now</Button>
  );
  if (line.for === "after") return <PlaceInLine words={line.words} why={line.why}>{startNow}</PlaceInLine>;
  // Its workflow has no room for it (`max_items`, `stop_new_when_waiting`): it goes on by itself, and is moved elsewhere,
  // started or let go first by hand.
  if (line.for === "step" || line.for === "start") {
    return (
      <PlaceInLine words={line.words} why={line.why} onFirst={line.ahead > 0 ? () => say("first", "It goes first.") : undefined}>
        {line.begins ? startNow : null}
      </PlaceInLine>
    );
  }
  const held = notForRoom(line);
  return (
    <PlaceInLine words={line.words} why={line.why}
      onFirst={line.for !== "server" && line.for !== "paused" && (held || line.ahead > 0) ? () => say("first", "It goes first.") : undefined}
      onOut={() => say("out", "Taken out of the line: it does not start by itself.")}>
      {held ? null : <Button size="sm" variant="outline" data-line="now" onClick={() => say("now", "Starting it now.")}>Start it now anyway</Button>}
      {line.for === "paused" ? <Button size="sm" variant="outline" data-line="agents" onClick={() => go("agents")}>Open Agents</Button> : null}
      {line.for === "memory" ? <Button size="sm" variant="ghost" data-line="setting" onClick={() => void openSettings("agent", "machine.free_memory")}>Open the setting</Button> : null}
    </PlaceInLine>
  );
}
