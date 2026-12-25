/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { CardFoot, CardRow, useCardSave } from "./cards";

// After how many days a note of the project's memory that nobody changed or confirmed is marked (`engine/note_origins.rs`).
export function ProjectMemoryDays({ p }: { p: any }) {
  const saved = String(p.memory_days ?? 90);
  const [days, setDays] = useState(saved);
  const { why, edited, save } = useCardSave(`/api/projects/${p.id}/memory/old`);
  const same = days.trim() === saved;
  const onSave = () => void save({ days: days.trim() === "" ? null : Number(days) },
    { said: Number(days) === 0 ? "Saved: no note is marked." : `Saved: a note is marked after ${Number(days)} days.` });
  return (
    <section className="settings-sec" data-section="old-notes" id="ps-old-notes"><h3 className="text-balance">Notes that may be out of date</h3>
      <p className="dim small">A note in the project's memory that you never wrote or confirmed, and that no agent has changed for this long, is marked “may be out of date” for agents and on the project's page. Nothing is deleted. Open a note and press “Still true” to take the mark off.</p>
      <CardRow name="memory_days" label="Days without a change" htmlFor="ps-old-days" help="0 marks no note.">
        <input id="ps-old-days" type="number" min={0} max={3650} className="mono" value={days} onChange={(e) => { setDays(e.target.value); edited(); }}
          onKeyDown={(e) => { if (e.key === "Enter" && !same) onSave(); }} />
      </CardRow>
      <CardFoot id="ps-old-save" words="Save" same={same} why={why} onSave={onSave} />
    </section>
  );
}
