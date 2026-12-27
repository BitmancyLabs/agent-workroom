// What the cards of a project's settings share: each has rows, and one Save of its own at its foot. (A row that saves by
// itself, as those of the settings file do, is SettingRow in controls.tsx.)
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { api } from "../../lib/api";
import { loadState } from "../../lib/appState";
import { toast } from "../../lib/toast";

// What a card says once it is saved: its words, or the words and that they are a warning.
type Said = string | { warning: string };

// A card's Save: the last refusal goes, the change is sent, the page says that it is saved and reads its state again.
// Refused, `why` holds the reason, for CardFoot to show, until the person changes something (`useField`) or saves again.
// What a card does besides, it names where it saves:
//   said        what the page says; a function where that depends on the server's answer
//   beforeSaid  done as soon as the server took the change
//   afterState  done once the page's state is read again
//   noFields    what is sent has none of the card's values, so what is changed in it is as unsaved as before
export function useCardSave(path: string) {
  const [why, setWhy] = useState("");
  // The saves are counted, for `useField`: `turn` is the one that takes what is changed now, `taken` the last that worked,
  // and `underWay` how many are not answered yet, or answered and not read by the page.
  const [turn, setTurn] = useState(0);
  const [taken, setTaken] = useState(-1);
  const [underWay, setUnderWay] = useState(0);
  const save = async (body: unknown, { said, beforeSaid, afterState, noFields }: { said: Said | ((answer: any) => Said); beforeSaid?: () => void; afterState?: () => void; noFields?: boolean }) => {
    setWhy("");
    if (!noFields) setTurn(turn + 1);
    setUnderWay((n) => n + 1);
    try {
      const answer = await api("POST", path, body);
      if (!noFields) setTaken((last) => Math.max(last, turn));
      beforeSaid?.();
      const words = typeof said === "function" ? said(answer) : said;
      if (typeof words === "string") toast(words); else toast(words.warning, true);
      await loadState().catch(() => {});
      afterState?.();
    } catch (e) { setWhy((e as Error).message); }
    setUnderWay((n) => n - 1);
  };
  return { why, edited: () => setWhy(""), save, turn, taken, underWay };
}

// A value of a card, as `useState`: what is saved now (`saved`), until the person changes it. When something else is saved
// for it, here or elsewhere, the card shows that, but never in place of a change that is not saved yet: one made while a
// Save is under way is newer than what the page then reads. Put back by hand to what is saved, it is no change any more;
// while a Save is under way it is one, as that may be saving something else.
export function useField<T>(card: ReturnType<typeof useCardSave>, saved: T): [T, (value: T) => void] {
  const now = JSON.stringify(saved);
  const [value, setValue] = useState(saved);
  const [was, setWas] = useState(now);
  const [changed, setChanged] = useState(-1); // the save that takes the person's last change of it; -1: none
  const kept = changed > card.taken;
  // The page may read what a Save wrote before the Save is answered: whether that is the person's change shows then.
  if (was !== now && !(kept && card.underWay)) {
    setWas(now);
    if (!kept) setValue(saved);
  }
  return [value, (v) => { setValue(v); setChanged(!card.underWay && JSON.stringify(v) === now ? -1 : card.turn); card.edited(); }];
}

// A card's foot: its Save, and under it why the last one was refused. `same`: nothing is changed, so nothing to save.
// `children` stand before the button, and one of them takes the room that is left (`grow`); with none, that room is empty.
export function CardFoot({ id, words, same, why, onSave, children }: { id: string; words: string; same: boolean; why: string; onSave: () => void; children?: React.ReactNode }) {
  return (
    <>
      <div className="row">{children ?? <span className="grow" />}<button id={id} type="button" disabled={same} onClick={onSave}>{words}</button></div>
      {why && <p className="del small" role="alert">{why}</p>}
    </>
  );
}

// A row of a card: its label and help on the left, its control on the right. `htmlFor`: the id of the control the label
// is for; a control that names itself (Choose) has none.
export function CardRow({ name, label, help, htmlFor, children }: { name: string; label: string; help: string; htmlFor?: string; children: React.ReactNode }) {
  return (
    <div className="setting" data-key={name}>
      <div className="setting-text">{htmlFor ? <label className="setting-label" htmlFor={htmlFor}>{label}</label> : <div className="setting-label">{label}</div>}<div className="setting-help">{help}</div></div>
      <div className="setting-control">{children}</div>
    </div>
  );
}

// A row with a box for one shell command, or another line typed as code. Enter in it saves the card.
export function CommandRow({ name, id, label, help, value, placeholder, same, onChange, onSave }: {
  name: string; id: string; label: string; help: string; value: string; placeholder: string; same: boolean; onChange: (v: string) => void; onSave: () => void;
}) {
  return (
    <CardRow name={name} label={label} help={help} htmlFor={id}>
      <input id={id} type="text" className="mono" value={value} placeholder={placeholder} autoComplete="off" spellCheck={false}
        onChange={(e) => onChange(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter" && !same) onSave(); }} />
    </CardRow>
  );
}
