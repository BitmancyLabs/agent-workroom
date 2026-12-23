/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { Switch } from "@/components/ui/switch";
import { CardFoot, CardRow, useCardSave } from "./cards";

// Whether it is said that two open tasks of the project have changed the same file (`engine/same_files.rs`).
export function ProjectSameFiles({ p }: { p: any }) {
  const saved = p.same_files !== 0;
  const [on, setOn] = useState(saved);
  const { why, edited, save } = useCardSave(`/api/projects/${p.id}/same-files`);
  const onSave = () => void save({ on }, { said: on ? "Saved: you hear when two tasks change the same file." : "Saved: nothing is said when two tasks change the same file." });
  return (
    <section className="settings-sec" data-section="same-files" id="ps-same"><h3 className="text-balance">Tasks that change the same file</h3>
      <p className="dim small">When two unfinished tasks have both changed a file, both conversations say so once, and each agent hears it at the start of its next turn. Nothing is held up: the two changes come together when both tasks are finished.</p>
      <CardRow name="same_files" label="Say it in both conversations" htmlFor="ps-same-on" help="An agent hears only of tasks whose agents it may message.">
        <Switch id="ps-same-on" checked={on} onCheckedChange={(v) => { setOn(v); edited(); }} aria-label="Say when two tasks change the same file" />
      </CardRow>
      <CardFoot id="ps-same-save" words="Save" same={on === saved} why={why} onSave={onSave} />
    </section>
  );
}
