/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useState } from "react";
import { MarkdownArea } from "@/components/app/markdown-area";
import { CardFoot, useCardSave } from "./cards";

// The person's standing words for every agent that works on this project, as a Claude project's instructions are. The
// project's own AGENTS.md or CLAUDE.md is still read; these are for what is not in the project's files.
export function ProjectInstructions({ p }: { p: any }) {
  const saved: string = p.instructions ?? "";
  const [text, setText] = useState(saved);
  const { why, edited, save } = useCardSave(`/api/projects/${p.id}/instructions`);
  // Saved here or elsewhere (another page, the API): the box shows what is saved now.
  useEffect(() => { setText(saved); }, [saved]);
  const same = text.trim() === saved;
  const onSave = () => void save({ text }, { said: text.trim() ? "Saved: every agent on this project follows them from its next turn." : "Saved: no instructions." });
  return (
    <section className="settings-sec" data-section="instructions" id="ps-instructions"><h3 className="text-balance">Instructions</h3>
      <p className="dim small">What every agent that works on this project should know or always do: its purpose, how you like things done, where to look. Agents are told them at the start of each turn, before the project's own AGENTS.md or CLAUDE.md, which are still read.</p>
      <MarkdownArea id="ps-instructions-text" className="min-h-32" rows={6} value={text} placeholder="e.g. This is the shop's website. Keep pages fast on phones. Ask before changing prices." spellCheck
        aria-label="Instructions for every agent on this project" onChange={(e) => { setText(e.target.value); edited(); }} />
      <CardFoot id="ps-instructions-save" words="Save the instructions" same={same} why={why} onSave={onSave}>
        <span className="dim small grow">{`${text.length} of 8000 characters`}</span>
      </CardFoot>
    </section>
  );
}
