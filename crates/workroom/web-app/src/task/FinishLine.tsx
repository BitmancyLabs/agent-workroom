// A finished task's place in the line of finished work (the server's finish_line.rs): what goes into the project before
// it, that its agent combines it with newer work, or why it left the line without going in, and what the person can do about either. Not the line of tasks that
// wait for room to start (RoomLine.tsx). Where the project's finished work goes online, also its pull request there.
import type { ReactNode } from "react";
import { Button } from "@/components/ui/button";
import { act, api } from "../lib/api";
import { combiner, type Combines, type FinishPlace } from "../lib/words";
import { PlaceInLine } from "./PlaceInLine";
import { letAgentCombine } from "./versions";

export function FinishLine({ id, place, combines, onFinish, onDone }: { id: number; place: FinishPlace; combines?: Combines | null; onFinish?: () => void; onDone?: () => void }) {
  const say = (what: "first" | "out" | "online-back" | "online-rules" | "take-back" | "go-on" | "run-again", done: string) =>
    void act(() => api("POST", `/api/tasks/${id}/finish-line/${what}`, what === "go-on" || what === "run-again" ? { run: place.waits_run ?? undefined } : {}), done).then(() => onDone?.());
  if (place.state === "going") return <PlaceInLine words={place.words} why={place.why} />;
  if (place.state === "combines") return <PlaceInLine words={place.words} why={place.why} onOut={() => say("out", "Taken out of the line: its work does not go in by itself.")} />;
  const command = place.waits_for && place.ahead === 0 ? <>
    {place.waits_for === "ended" ? <Button size="sm" variant="outline" data-line="run-again" title="Runs the command after Finish that the line waits for once more"
      onClick={() => say("run-again", "It runs again. The line goes on when it has ended well.")}>Run it again</Button> : null}
    <Button size="sm" variant="outline" data-line="go-on" title="The next one goes in without waiting for the command after Finish"
      onClick={() => say("go-on", "The line goes on.")}>{place.waits_for === "runs" ? "Go on without waiting" : "Go on anyway"}</Button>
  </> : null;
  if (place.state === "online") return <Online place={place} command={command} by={combines?.name} onFinish={onFinish} onBack={() => say("online-back", "Taken back. Its pull request is closed; the work stays in this task.")}
    onRules={() => say("online-rules", "GitHub merges it by itself again, once its rules are met.")}
    onForget={() => say("online-back", "It is not waited for any more. The work stays in this task.")}
    onUpdate={() => void letAgentCombine(id, combines?.name).then(() => onDone?.())} />;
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
      onOut={place.stays ? undefined : () => say("out", "Taken out of the line: its work does not go in by itself.")}>
      {place.cut ? <Button size="sm" variant="outline" data-line="take-back" title="What is in the folder now is first copied beside each file"
        onClick={() => say("take-back", "Taken back. The line goes on.")}>Take the half-done change back</Button> : null}
      {command}
    </PlaceInLine>
  );
}

/** Finished work that is in a pull request online: how that stands, the way to it, and what the person can do here. */
function Online({ place, command, by, onFinish, onBack, onForget, onRules, onUpdate }: { place: FinishPlace; command: ReactNode; by?: string; onFinish?: () => void; onBack: () => void; onForget: () => void; onRules: () => void; onUpdate: () => void }) {
  const elsewhere = place.kind === "elsewhere", over = place.kind === "closed" || elsewhere;
  return (
    <PlaceInLine words={place.words} why={place.why}>
      {place.url ? <a className="link" data-line="pull" href={place.url} target="_blank" rel="noopener noreferrer">{`Open pull request #${place.number}`}</a> : null}
      {!place.newer && ["clash", "behind", "added"].includes(place.kind) && onFinish
        ? <Button size="sm" variant="outline" data-line="update" onClick={onUpdate}>{place.kind === "clash" ? `Let ${combiner(by)} combine them` : "Bring it up to date"}</Button> : null}
      {!place.newer && place.kind === "off" ? <Button size="sm" variant="outline" data-line="online-rules" onClick={onRules}>Have GitHub merge it</Button> : null}
      {(place.newer || over) && onFinish ? <Button size="sm" variant="outline" data-line="finish" onClick={onFinish}>{over ? "Finish it again" : "Finish what came since"}</Button> : null}
      {command}
      {elsewhere ? <Button size="sm" variant="ghost" data-line="online-back" title="Nothing changes online. The work stays in this task." onClick={onForget}>Stop waiting for it</Button> : null}
      {over || place.kind === "merged" ? null : <Button size="sm" variant="ghost" data-line="online-back" title="Closes the pull request. The work stays in this task." onClick={onBack}>Take it back</Button>}
    </PlaceInLine>
  );
}
