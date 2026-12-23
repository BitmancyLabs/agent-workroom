// A finished task's place in the line of finished work (the server's finish_line.rs): what goes into the project before
// it, or why it left the line without going in, and what the person can do about either. Not the line of tasks that
// wait for room to start (RoomLine.tsx).
import { Button } from "@/components/ui/button";
import { act, api } from "../lib/api";
import { combiner, type Combines, type FinishPlace } from "../lib/words";
import { PlaceInLine } from "./PlaceInLine";
import { letAgentCombine } from "./versions";

export function FinishLine({ id, place, combines, onFinish, onDone }: { id: number; place: FinishPlace; combines?: Combines | null; onFinish?: () => void; onDone?: () => void }) {
  const say = (what: "first" | "out" | "take-back", done: string) =>
    void act(() => api("POST", `/api/tasks/${id}/finish-line/${what}`, {}), done).then(() => onDone?.());
  if (place.state === "going") return <PlaceInLine words={place.words} why={place.why} />;
  if (place.state === "left") {
    return (
      <PlaceInLine words={place.words} why="Nothing of it went in">
        {place.kind === "clash"
          ? <Button size="sm" variant="outline" data-line="combine" onClick={() => void letAgentCombine(id, combines?.name).then(() => onDone?.())}>{`Let ${combiner(combines?.name)} combine them`}</Button>
          : onFinish ? <Button size="sm" variant="outline" data-line="finish" onClick={onFinish}>{place.kind === "choice" ? "Choose which to keep" : "Finish it again"}</Button> : null}
      </PlaceInLine>
    );
  }
  // Nobody may be at the page when its turn comes, so it says beforehand who would see to a clash.
  const why = combines ? `${place.why ? `${place.why.replace(/\.$/, "")}. ` : ""}If newer work changes the same, ${combines.name} can combine the two` : place.why;
  return (
    <PlaceInLine words={place.words} why={why}
      onFirst={place.ahead > 0 ? () => say("first", "It goes in first.") : undefined}
      onOut={() => say("out", "Taken out of the line: its work does not go in by itself.")}>
      {place.cut ? <Button size="sm" variant="outline" data-line="take-back" title="What is in the folder now is first copied beside each file"
        onClick={() => say("take-back", "Taken back. The line goes on.")}>Take the half-done change back</Button> : null}
    </PlaceInLine>
  );
}
