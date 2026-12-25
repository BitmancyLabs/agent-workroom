/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { Switch } from "@/components/ui/switch";
import { useHere } from "../../lib/here";
import { isArchived } from "../../lib/archive";
import { CardFoot, CardRow, useCardSave } from "./cards";

// How many the server takes (`engine/together.rs`).
const MOST = 5;

// The other projects one task of this one may change in the same piece of work (`engine/together.rs`): an answer of the
// person's, in one direction. Only projects of the same organization.
export function ProjectTogether({ p }: { p: any }) {
  const here = useHere();
  const saved: number[] = p.together;
  const [picked, setPicked] = useState(saved);
  const { why, edited, save } = useCardSave(`/api/projects/${p.id}/together`);
  const others = (here?.projects ?? []).filter((o: any) => o.id !== p.id && (!isArchived(o) || saved.includes(o.id)));
  const same = picked.length === saved.length && picked.every((id) => saved.includes(id));
  const pick = (id: number, on: boolean) => { setPicked(on ? [...picked, id] : picked.filter((x) => x !== id)); edited(); };
  const onSave = () => void save({ projects: picked }, { said: picked.length ? "Saved: a new task here can change those projects too, when you choose them for it." : "Saved: tasks here change this project alone." });
  return (
    <section className="settings-sec" data-section="together" id="ps-together"><h3 className="text-balance">Projects changed together</h3>
      <p className="dim small">Some work belongs in two places: an app and the login it uses, a price list and the offers made from it. Choose which other projects a task here may change in the same piece of work. You then choose them for each task when you make it. The task works on its own copy of each, and one Finish puts the work into all of them, or into none where something doesn't fit.</p>
      {others.map((o: any) => (
        <CardRow key={o.id} name={`together-${o.id}`} label={o.name} htmlFor={`ps-together-${o.id}`} help={o.path}>
          <Switch id={`ps-together-${o.id}`} checked={picked.includes(o.id)} disabled={!picked.includes(o.id) && picked.length >= MOST} onCheckedChange={(on) => pick(o.id, on)} aria-label={`Tasks here may change ${o.name} too`} />
        </CardRow>
      ))}
      {others.length ? <CardFoot id="ps-together-save" words="Save" same={same} why={why} onSave={onSave} /> : <p id="ps-together-none" className="small">There is no other project here yet. Add one, and you can choose it.</p>}
    </section>
  );
}
