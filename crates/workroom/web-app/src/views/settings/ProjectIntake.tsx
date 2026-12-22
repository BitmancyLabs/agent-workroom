/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { api } from "../../lib/api";
import { queryClient } from "../../lib/query";
import { useConfirm } from "@/components/workbench/confirm";
import { intakeReplaceAsk } from "../../lib/workflows";

// The word a workflow's schedule names this project by (`intake = "WORD"`): a schedule's items are made in the project
// of its organization that carries the word it names. One word a project; empty: none.
export function ProjectIntake({ id, name, word, onSaved }: { id: number; name: string; word: string; onSaved: (v: any) => void }) {
  const [text, setText] = useState(word);
  const [why, setWhy] = useState("");
  const [dialog, confirm] = useConfirm();
  const saveWord = async (value: string | null) => {
    setWhy("");
    if (value !== null && word && value !== word && !(await confirm(intakeReplaceAsk(name, word, value)))) return;
    try {
      onSaved(await api("POST", `/api/projects/${id}/settings`, value === null ? { key: "intake", unset: true } : { key: "intake", value }));
      void queryClient.invalidateQueries({ queryKey: ["schedules"] });
    } catch (e) { setWhy((e as Error).message); }
  };
  const same = text.trim() === word;
  return (
    <section className="settings-sec" data-section="intake" id="ps-intake"><h3 className="text-balance">Schedules</h3>
      <p className="dim small">{word ? <>A schedule that names the word <span className="mono">{word}</span> makes its items in this project.</> : "No schedule makes items in this project. A workflow's schedule names a project by a word: give this project the word one names."}</p>
      <div className="row">
        <input id="ps-intake-word" className="mono grow" aria-label="The word schedules name this project by" placeholder="nightly" value={text} spellCheck={false} autoComplete="off" onChange={(e) => { setText(e.target.value); setWhy(""); }} />
        <button id="ps-intake-save" type="button" disabled={same || !text.trim()} onClick={() => void saveWord(text.trim())}>Save</button>
        {word && <button id="ps-intake-clear" type="button" onClick={() => void saveWord(null)}>Take it away</button>}
      </div>
      {why && <p className="del small" role="alert">{why}</p>}
      {dialog}
    </section>
  );
}
