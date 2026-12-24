// Keyboard in Settings: every key of lib/keys.ts, each changed or switched off here and kept in this browser, and below
// them the ones that stay as they are.
import { useEffect, useRef, useState } from "react";
import { logAction } from "@/components/workbench/log";
import { Switch } from "@/components/ui/switch";
import {
  askingKeys, changeKey, chosen, FIXED, isChanged, isOff, KEY_IDS, KEYS, keyWords, pressed, resetKey, resetKeys, switchKey, types, typesOnSome,
  useKeys, type FixedId, type KeyId,
} from "../../lib/keys";
import { rowsFound } from "../../lib/settingsFind";

export const KEYBOARD: [string, string] = ["keyboard", "Keyboard"];
type Row = { id: KeyId; fixed?: false } | { id: FixedId; fixed: true };
const ROWS: Row[] = [...KEY_IDS.map((id): Row => ({ id })), ...(Object.keys(FIXED) as FixedId[]).map((id): Row => ({ id, fixed: true }))];
const keyOf = (r: Row) => (r.fixed ? FIXED[r.id] : KEYS[r.id]);
/** The rows the words typed in Settings' search find. */
export const keysFound = (words: string[]) => rowsFound(words, ROWS, (r) => [keyOf(r).words, keyOf(r).help, keyWords(r.fixed ? keyOf(r).keys : chosen(r.id))], [KEYBOARD[1], "keys shortcuts"]);

const Keys = ({ keys, off }: { keys: string; off?: boolean }) => (
  <span className={off ? "opacity-50" : undefined}>{keyWords(keys).split(" ").map((k, i) => <span key={i}>{i ? " " : ""}<kbd className="inline-block rounded border bg-muted px-1.5 py-0.5 font-mono text-xs text-foreground">{k}</kbd></span>)}</span>
);

function KeyRow({ id }: { id: KeyId }) {
  useKeys();
  const [asks, setAsks] = useState(false);
  const [why, setWhy] = useState("");
  const [said, setSaid] = useState("");
  const button = useRef<HTMLButtonElement>(null);
  // Said to the page while it waits, so that Escape does not close Settings and no key does what it usually does.
  useEffect(() => { askingKeys(asks); return () => askingKeys(false); }, [asks]);
  const { words, help } = KEYS[id], keys = chosen(id), off = isOff(id);
  const did = (no: string, yes: string) => { setWhy(no); setSaid(no ? "" : yes); };
  const hear = (e: React.KeyboardEvent) => {
    if (!asks) return;
    if (e.key === "Tab") return setAsks(false);
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape") return setAsks(false);
    // The Enter that asked for the new keys, still held down, is no answer.
    if (e.repeat) return;
    const now = pressed(e.nativeEvent);
    // Ctrl or Shift alone is the beginning of an answer. A character that AltGr types is none.
    if (!now) { if (e.key.length === 1 || e.key === "Dead") setWhy("These keys type a character on your keyboard. Choose other keys."); return; }
    const no = changeKey(id, now);
    if (!no) { logAction("keys.change", { key: id }); setAsks(false); }
    did(no, `Saved: ${keyWords(now)}`);
  };
  const note = off ? "" : types(keys) ? "Works only while you are not writing in a field." : typesOnSome(keys) ? "On some keyboards AltGr types a character with these keys. There they type it, and do nothing else: choose others if yours is one." : "";
  return (
    <div className="setting" data-keys={id}>
      <div className="setting-text">
        <div className="setting-label">{words}<span role="status" className="saved">{said}</span></div>
        <div className="setting-help">{help}</div>
        {isChanged(id) ? <div className="setting-key">{`Workroom's default: ${keyWords(KEYS[id].keys)} · `}<button type="button" className="link" data-reset="" onClick={() => { logAction("keys.reset", { key: id }); did(resetKey(id), "Back to the default"); button.current?.focus(); }}>Reset to default</button></div> : null}
        {note ? <div className="setting-note">{note}</div> : null}
        {why ? <div className="setting-error" role="alert">{why}</div> : null}
      </div>
      <div className="setting-control items-center gap-3">
        <button ref={button} type="button" data-change="" aria-label={asks ? "Press the new keys, or Escape to leave them as they are" : `${words}: ${keyWords(keys)}. Change the keys`}
          // Safari gives a button that is clicked no focus, and the keys are heard where the focus is.
          onClick={(e) => { e.currentTarget.focus(); setWhy(""); setSaid(""); setAsks(true); }} onKeyDown={hear} onBlur={() => setAsks(false)}>
          {asks ? "Press the new keys…" : <Keys keys={keys} off={off} />}
        </button>
        <Switch checked={!off} aria-label={`${words} by keys`}
          onCheckedChange={(on) => { logAction("keys.switch", { key: id, on }); did(switchKey(id, on), on ? "On" : "Off"); }} />
      </div>
    </div>
  );
}

export function KeyboardRows({ rows }: { rows: Row[] }) {
  useKeys();
  const own = rows.flatMap((r) => (r.fixed ? [] : [r.id])), fixed = rows.flatMap((r) => (r.fixed ? [r.id] : []));
  return (
    <>
      {own.length ? <p className="dim small">Press a row’s keys to change them. They are kept in this browser, and none does anything that cannot be undone.{" "}
        {KEY_IDS.some(isChanged) ? <button type="button" id="keys-reset" className="link" onClick={() => { logAction("keys.reset-all"); resetKeys(); }}>Reset all to default</button> : null}</p> : null}
      {own.map((id) => <KeyRow key={id} id={id} />)}
      {fixed.length ? <h3 className="settings-sub text-balance">These stay as they are</h3> : null}
      {fixed.map((id) => (
        <div key={id} className="setting" data-keys={id}>
          <div className="setting-text"><div className="setting-label">{FIXED[id].words}</div><div className="setting-help">{FIXED[id].help}</div></div>
          <div className="setting-control"><Keys keys={FIXED[id].keys} /></div>
        </div>
      ))}
    </>
  );
}
