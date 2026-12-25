// The places a message replied to, above its words: each as a short quotation with what the person said about it. A press
// goes to the place, as Ctrl K goes to words that were said.
import { useContext } from "react";
import { GoToMark, placeWords, type Mark } from "../lib/marks";

export function SaidMarks({ marks }: { marks?: Mark[] }) {
  const go = useContext(GoToMark);
  if (!marks?.length) return null;
  return (
    <ul className="kit said-marks mx-0 mt-0 mb-2 grid list-none gap-2 p-0" aria-label="What this replies to">
      {marks.map((m, i) => {
        const words = <span className={`line-clamp-3 whitespace-pre-wrap wrap-anywhere text-muted-foreground ${m.at.kind === "lines" ? "font-mono text-xs" : "text-[13px]"}`}>{m.words}</span>;
        const held = "grid w-full min-w-0 gap-0.5 rounded-none border-0 border-l-2 border-solid border-primary/50 bg-transparent py-0 pr-0 pl-2.5 text-left";
        return (
          <li key={i} className="grid min-w-0 gap-1">
            {go ? <button type="button" className={`${held} hover:border-primary focus-visible:outline-2 focus-visible:outline-ring`} title={`${placeWords(m)}: go there`} onClick={() => go(m)}>{words}</button> : <div className={held} title={placeWords(m)}>{words}</div>}
            {m.remark ? <span className="whitespace-pre-wrap wrap-anywhere pl-3">{m.remark}</span> : null}
          </li>
        );
      })}
    </ul>
  );
}
