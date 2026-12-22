// A task that waits in line for room on its account or on the machine: its place, and the person's three acts on it.
import { Button } from "@/components/ui/button";
import { act, api } from "../lib/api";
import type { TaskLine } from "../lib/words";
import { PlaceInLine } from "./PlaceInLine";

export function RoomLine({ id, line, onDone }: { id: number; line: TaskLine; onDone?: () => void }) {
  const say = (what: "first" | "now" | "out", done: string) =>
    void act(() => api("POST", `/api/tasks/${id}/line/${what}`, {}), done).then(() => onDone?.());
  const held = line.for === "held";
  return (
    <PlaceInLine words={line.words} why={line.why}
      onFirst={held || line.ahead > 0 ? () => say("first", "It goes first.") : undefined}
      onOut={() => say("out", "Taken out of the line: it does not start by itself.")}>
      {held ? null : <Button size="sm" variant="outline" data-line="now" onClick={() => say("now", "Starting it now.")}>Start it now anyway</Button>}
    </PlaceInLine>
  );
}
