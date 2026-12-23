// A task that waits in line for room on its account or on the machine: its place, the person's three acts on it, and,
// where it waits for memory, the way to that setting.
import { Button } from "@/components/ui/button";
import { act, api } from "../lib/api";
import { openSettings } from "../lib/openSettings";
import { notForRoom, type TaskLine } from "../lib/words";
import { PlaceInLine } from "./PlaceInLine";

export function RoomLine({ id, line, onDone }: { id: number; line: TaskLine; onDone?: () => void }) {
  const say = (what: "first" | "now" | "out", done: string) =>
    void act(() => api("POST", `/api/tasks/${id}/line/${what}`, {}), done).then(() => onDone?.());
  const held = notForRoom(line);
  return (
    <PlaceInLine words={line.words} why={line.why}
      onFirst={held || line.ahead > 0 ? () => say("first", "It goes first.") : undefined}
      onOut={() => say("out", "Taken out of the line: it does not start by itself.")}>
      {held ? null : <Button size="sm" variant="outline" data-line="now" onClick={() => say("now", "Starting it now.")}>Start it now anyway</Button>}
      {line.for === "memory" ? <Button size="sm" variant="ghost" data-line="setting" onClick={() => void openSettings("agent", "machine.free_memory")}>Open the setting</Button> : null}
    </PlaceInLine>
  );
}
