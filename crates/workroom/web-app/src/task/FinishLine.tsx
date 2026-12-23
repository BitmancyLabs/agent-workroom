// A finished task's place in the line of finished work (the server's finish_line.rs): what goes into the project before
// it, that its agent combines it with newer work, or why it left the line without going in, and what the person can do about either. Not the line of tasks that
// wait for room to start (RoomLine.tsx).
import { Button } from "@/components/ui/button";
import { act, api } from "../lib/api";
import { combiner, type Combines, type FinishPlace } from "../lib/words";
import { PlaceInLine } from "./PlaceInLine";
import { letAgentCombine } from "./versions";

export function FinishLine({ id, place, combines, onFinish, onDone }: { id: number; place: FinishPlace; combines?: Combines | null; onFinish?: () => void; onDone?: () => void }) {
  const say = (what: "first" | "out" | "take-back" | "go-on" | "run-again", done: string) =>
    void act(() => api("POST", `/api/tasks/${id}/finish-line/${what}`, what === "go-on" || what === "run-again" ? { run: place.waits_run ?? undefined } : {}), done).then(() => onDone?.());
  if (place.state === "going") return <PlaceInLine words={place.words} why={place.why} />;
  if (place.state === "combines") return <PlaceInLine words={place.words} why={place.why} onOut={() => say("out", "Taken out of the line: its work does not go in by itself.")} />;
  if (place.kind === "combined") {
    return (
      <PlaceInLine words={place.words} why={place.why}>
        {onFinish ? <Button size="sm" variant="outline" data-line="finish" onClick={onFinish}>Finish it</Button> : null}
      </PlaceInLine>
    );
  }
  if (place.state === "left") {
    return (
      <PlaceInLine words={place.words} why="Nothing of it went in">
        {place.kind === "clash"
          ? <Button size="sm" variant="outline" data-line="combine" onClick={() => void letAgentCombine(id, combines?.name).then(() => onDone?.())}>{`Let ${combiner(combines?.name)} combine them`}</Button>
          : onFinish ? <Button size="sm" variant="outline" data-line="finish" onClick={onFinish}>{place.kind === "choice" || place.kind === "choose" ? "Choose which to keep" : "Finish it again"}</Button> : null}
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
      {place.waits_for === "ended" && place.ahead === 0 ? <Button size="sm" variant="outline" data-line="run-again" title="Runs the command after Finish that the line waits for once more"
        onClick={() => say("run-again", "It runs again. The line goes on when it has ended well.")}>Run it again</Button> : null}
      {place.waits_for && place.ahead === 0 ? <Button size="sm" variant="outline" data-line="go-on" title="The next one goes in without waiting for the command after Finish"
        onClick={() => say("go-on", "The line goes on.")}>{place.waits_for === "runs" ? "Go on without waiting" : "Go on anyway"}</Button> : null}
    </PlaceInLine>
  );
}
