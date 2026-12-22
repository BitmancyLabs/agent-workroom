/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useState } from "react";
import { api } from "../../lib/api";
import { loadState } from "../../lib/appState";
import { toast } from "../../lib/toast";
import { Textarea } from "@/components/ui/textarea";

// The person's standing words for every agent that works on this project, as a Claude project's instructions are. The
// project's own AGENTS.md or CLAUDE.md is still read; these are for what is not in the project's files.
export function ProjectInstructions({ p }: { p: any }) {
  const saved: string = p.instructions ?? "";
  const [text, setText] = useState(saved);
  const [why, setWhy] = useState("");
  // Saved here or elsewhere (another page, the API): the box shows what is saved now.
  useEffect(() => { setText(saved); }, [saved]);
  const same = text.trim() === saved;
  const save = async () => {
    setWhy("");
    try {
      await api("POST", `/api/projects/${p.id}/instructions`, { text });
      toast(text.trim() ? "Saved: every agent on this project follows them from its next turn." : "Saved: no instructions.");
      await loadState().catch(() => {});
    } catch (e) { setWhy((e as Error).message); }
  };
  return (
    <section className="settings-sec" data-section="instructions" id="ps-instructions"><h3 className="text-balance">Instructions</h3>
      <p className="dim small">What every agent that works on this project should know or always do: its purpose, how you like things done, where to look. Agents are told them at the start of each turn, before the project's own AGENTS.md or CLAUDE.md, which are still read.</p>
      <Textarea id="ps-instructions-text" className="min-h-32" rows={6} value={text} placeholder="e.g. This is the shop's website. Keep pages fast on phones. Ask before changing prices." spellCheck
        aria-label="Instructions for every agent on this project" onChange={(e) => { setText(e.target.value); setWhy(""); }} />
      <div className="row"><span className="dim small grow">{`${text.length} of 8000 characters`}</span><button id="ps-instructions-save" type="button" disabled={same} onClick={() => void save()}>Save the instructions</button></div>
      {why && <p className="del small" role="alert">{why}</p>}
    </section>
  );
}
