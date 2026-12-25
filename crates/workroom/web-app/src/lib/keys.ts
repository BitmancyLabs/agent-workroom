// Every key Workroom has, said once. The code asks this list which key does what (`useKey`, `isKey`), the buttons' titles
// and Ctrl K say the keys from it, and Keyboard in Settings lists it and changes it (views/settings/Keyboard.tsx).
// tests/checks/test_page_keys.py refuses a key that is heard anywhere else without being told there why.
//
// A key is written as a person reads it: "Ctrl Alt B", "Shift F2". On a Mac, Ctrl is Cmd and Alt is Option.
// docs/keyboard.md says why each default is what it is. None may do what cannot be undone.
import { useEffect, useLayoutEffect, useRef, useSyncExternalStore } from "react";

export type KeyId = "next" | "reply" | "new" | "jump" | "side" | "details" | "mark" | "last";
type Key = { words: string; help: string; keys: string };
/** The keys a person can change or switch off, in the order Settings shows them. */
export const KEYS: Record<KeyId, Key> = {
  next: { words: "The next one that needs you", help: "Opens what has waited longest on you, in any project of the open organization. Press it again for the one after it.", keys: "F2" },
  reply: { words: "Write a reply", help: "Puts the cursor in the reply box of the open conversation.", keys: "Shift F2" },
  new: { words: "New task", help: "Opens the form for a new task.", keys: "Ctrl Shift F2" },
  jump: { words: "Find or do anything", help: "Goes to the box at the top: tasks, pages, commands and what was said.", keys: "Ctrl K" },
  side: { words: "Side column", help: "Hides or shows the column on the left.", keys: "Ctrl B" },
  details: { words: "Task details", help: "Hides or shows the details of the open task.", keys: "Ctrl Alt B" },
  mark: { words: "Reply to the marked words", help: "With words marked in an answer, or lines of a change: opens the box for what you say about them, as “Reply to this” does.", keys: "Ctrl F2" },
  last: { words: "Your last message again", help: "In an empty reply box: brings back what you sent last, to change or send again. While a message waits to be sent, opens that one to change instead.", keys: "ArrowUp" },
};
export const KEY_IDS = Object.keys(KEYS) as KeyId[];

export type FixedId = "send" | "line" | "beside" | "escape" | "slash" | "at" | "arrows";
/** The keys that stay as they are: what these do in a box, a list or a menu is what they do everywhere. */
export const FIXED: Record<FixedId, Key> = {
  send: { words: "Send, or choose", help: "In a reply box: sends. On a touch screen, and in the boxes on a project's page and a board's card, Ctrl Enter sends. In a list: opens the marked row.", keys: "Enter" },
  line: { words: "New line", help: "In a reply box: goes to the next line without sending.", keys: "Shift Enter" },
  beside: { words: "Open beside the conversation", help: "On a row of Ctrl K's list or of the side column, while a task is open.", keys: "Ctrl Enter" },
  escape: { words: "Close, or stop the agent", help: "Closes what is open on top. In the reply box of a task whose agent works: stops the agent. Its work so far is kept.", keys: "Escape" },
  slash: { words: "Commands", help: "At the start of a reply: lists Workroom's commands and the agent's.", keys: "/" },
  at: { words: "Point at a file or a task", help: "In a reply: lists the files of the work copy and your other tasks.", keys: "@" },
  arrows: { words: "Move in a list", help: "In a list or a menu: marks the next or the previous row. On the line beside a conversation: Left and Right make the page there wider or narrower.", keys: "ArrowUp ArrowDown" },
};

const MAC = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.userAgent);

// ------------------------------------------------------------------ which key was pressed

const NOTHING = new Set(["Control", "Shift", "Alt", "Meta", "AltGraph", "CapsLock", "NumLock", "Fn", "Process", "Unidentified"]);
/** Whether AltGr types a character here. On Windows some keyboards type with it what looks like Ctrl Alt and a letter:
 *  Ctrl Alt B is { on a Hungarian, Czech or Croatian one. */
const typesByAltGr = (e: KeyboardEvent) => !MAC && !!e.getModifierState?.("AltGraph") && (e.key.length === 1 || e.key === "Dead");

/** What was pressed, as the list writes it; null when it is no key to act on (Shift alone, a character of AltGr). */
export function pressed(e: KeyboardEvent): string | null {
  if (e.isComposing || NOTHING.has(e.key) || typesByAltGr(e) || (e.metaKey && !MAC)) return null;
  // On a Mac, Ctrl with a letter edits what is written (Ctrl K cuts the line, Ctrl B goes back a character).
  if (MAC && e.ctrlKey && !e.metaKey && inField(e.target)) return null;
  const letter = /^Key([A-Z])$/.exec(e.code)?.[1], digit = /^(?:Digit|Numpad)(\d)$/.exec(e.code)?.[1];
  let key: string, shift = e.shiftKey;
  // By the letter it types; where that is none of A to Z (Option B on a Mac is "∫", a Russian keyboard), by its place.
  if (/^[a-z]$/i.test(e.key)) key = e.key.toUpperCase();
  else if (letter && !/^[\x20-\x7e]$/.test(e.key)) key = letter;
  // A number pad with Num Lock off has the arrows and such on the same places: there the key is what it says.
  else if (digit && e.key.length === 1) key = digit;
  else if (e.key === " ") key = "Space";
  else if (e.key === "Dead") return null;
  // Any other character is itself: whether it takes Shift depends on the keyboard.
  else { key = e.key; if (key.length === 1) shift = false; }
  return [(e.ctrlKey || e.metaKey) && "Ctrl", e.altKey && "Alt", shift && "Shift", key].filter(Boolean).join(" ");
}

const FIELD = "textarea, select, input:not([type=checkbox], [type=radio], [type=button], [type=submit]), [role=menu], [role=listbox], [role=tree], [role=grid]";
/** Whether what has the keyboard takes characters: a field, or a list that goes to a row by its first letter. */
const inField = (at: EventTarget | null) => at instanceof Element && ((at instanceof HTMLElement && at.isContentEditable) || !!at.closest(FIELD));
/** Whether these keys type a character. */
export const types = (keys: string) => /^(Shift )?(.|Space)$/.test(keys) || (MAC && /^Alt (Shift )?.$/.test(keys));
/** Whether AltGr types a character with these keys on some keyboards. */
export const typesOnSome = (keys: string) => !MAC && /^Ctrl Alt (Shift )?.$/.test(keys);

// ------------------------------------------------------------------ what this browser keeps

const KEPT = "workroom.keys";
// `keys`: other than the default; `off`: switched off, which keeps the keys for when it is switched on again.
type Kept = Partial<Record<KeyId, { keys?: string; off?: boolean }>>;
function read(): Kept {
  try {
    const all = JSON.parse(localStorage.getItem(KEPT) ?? "{}"), out: Kept = {};
    for (const id of KEY_IDS) {
      const k = all?.[id];
      if (k && typeof k === "object") out[id] = { ...(typeof k.keys === "string" && k.keys ? { keys: k.keys } : {}), ...(k.off === true ? { off: true } : {}) };
    }
    return out;
  } catch { return {}; }
}
let kept: Kept = typeof localStorage === "undefined" ? {} : read();
const fns = new Set<() => void>();
const say = () => { for (const fn of fns) fn(); };
const listen = (fn: () => void) => { fns.add(fn); return () => { fns.delete(fn); }; };
function keep(id: KeyId, k: { keys?: string; off?: boolean }) {
  const next = { ...kept };
  if ((k.keys && k.keys !== KEYS[id].keys) || k.off) next[id] = k; else delete next[id];
  kept = next;
  try { if (Object.keys(kept).length) localStorage.setItem(KEPT, JSON.stringify(kept)); else localStorage.removeItem(KEPT); } catch { /* private mode: kept for this visit only */ }
  say();
}

/** The keys chosen for it, whether it is on or off. */
export const chosen = (id: KeyId) => kept[id]?.keys ?? KEYS[id].keys;
export const isOff = (id: KeyId) => !!kept[id]?.off;
const keysOf = (id: KeyId) => (isOff(id) ? "" : chosen(id));
/** Whether a person changed it, or switched it off. */
export const isChanged = (id: KeyId) => id in kept;
/** Draws again when a key is changed, here or in another tab. */
export const useKeys = () => useSyncExternalStore(listen, () => kept);

/** Keys in the words of this computer. */
export const keyWords = (keys: string) => keys.split(" ").map((k) => ({ ArrowUp: "Up", ArrowDown: "Down", ArrowLeft: "Left", ArrowRight: "Right", ...(MAC ? { Ctrl: "Cmd", Alt: "Option" } : {}) } as Record<string, string>)[k] ?? k).join(" ");
/** The keys that do it now, in words; empty when it is switched off. */
export function useKeyWords(id: KeyId): string { useKeys(); return keyWords(keysOf(id)); }
/** What a button does, with its keys behind it: "New task (Ctrl Shift F2)". */
export const withKeys = (words: string, keys: string) => (keys ? `${words} (${keys})` : words);

// ------------------------------------------------------------------ changing them

const WRITES = /^(Ctrl |Alt |Shift )*(Enter|Escape|Tab|Space|Backspace|Delete|Insert|Home|End|PageUp|PageDown|ContextMenu|Arrow\w+)$|^Ctrl (Shift )?[ACVXYZ]$/;
const BROWSERS = /^Ctrl (Shift )?[NTWQR]$|^Ctrl \d$|^(Ctrl )?(Shift )?F(1|3|5|6|7|10|11|12)$|^(Ctrl|Alt) F4$/;
const MACS = /^Ctrl (Alt )?[HM]$|^Ctrl ,$/;
/** Why these keys cannot do it, or "" when they can. */
export function whyNot(id: KeyId, keys: string): string {
  const same = KEY_IDS.find((k) => k !== id && keysOf(k) === keys);
  if (same) return `${keyWords(keys)} is already used for “${KEYS[same].words}”. Change that one first, or switch it off.`;
  if (id === "last" && types(keys)) return `${keyWords(keys)} types a character in the reply box. Choose other keys.`;
  if (WRITES.test(keys) && keys !== KEYS[id].keys) return `${keyWords(keys)} is needed for writing and for moving about the page. Choose other keys.`;
  if (BROWSERS.test(keys) || (MAC && MACS.test(keys))) return `Browsers keep ${keyWords(keys)} for themselves. Choose other keys.`;
  return "";
}
/** Each gives why it could not be done, or "". */
export function changeKey(id: KeyId, keys: string): string {
  const why = whyNot(id, keys);
  if (!why) keep(id, { keys });
  return why;
}
export function switchKey(id: KeyId, on: boolean): string {
  const why = on ? whyNot(id, chosen(id)) : "";
  if (!why) keep(id, { keys: kept[id]?.keys, ...(on ? {} : { off: true }) });
  return why;
}
export const resetKey = (id: KeyId) => changeKey(id, KEYS[id].keys);
export function resetKeys() { for (const id of KEY_IDS) keep(id, {}); }

// While Settings waits for the new keys, what is pressed is an answer to it and does nothing else.
let asking = false;
export function askingKeys(on: boolean) { asking = on; }
export const keysAsked = () => asking;

// ------------------------------------------------------------------ doing it

const does = new Map<KeyId, Set<() => void>>();
/** Does `fn` when the keys of `id` are pressed, while the part of the page that says so is drawn. */
export function useKey(id: KeyId, fn: () => void) {
  const now = useRef(fn);
  // With what is drawn, not after it: a press right then does what the page shows.
  useLayoutEffect(() => { now.current = fn; });
  useEffect(() => {
    const run = () => now.current(), all = does.get(id) ?? new Set();
    does.set(id, all.add(run));
    return () => { all.delete(run); };
  }, [id]);
}
/** Whether this press is the one of `id`, for a part that hears its own keys. */
export const isKey = (id: KeyId, e: KeyboardEvent) => { const keys = pressed(e); return !!keys && keysOf(id) === keys; };

// What moves the page or the keyboard waits while a window is open over the page, or the sign-in covers it.
const ANYWHERE: KeyId[] = ["side", "details"];
const OVER = ".overlay:not([hidden]), .setup-screen:not([hidden]), [data-slot=dialog-content], [data-slot=alert-dialog-content], #signed-out";

function hear(e: KeyboardEvent) {
  if (asking) return;
  const keys = pressed(e);
  if (!keys) return;
  const id = KEY_IDS.find((k) => keysOf(k) === keys && does.get(k)?.size);
  if (!id || (types(keys) && inField(e.target))) return;
  e.preventDefault();
  e.stopPropagation();
  // Held down, it is done once.
  if (e.repeat || (!ANYWHERE.includes(id) && document.querySelector(OVER))) return;
  for (const fn of [...does.get(id)!]) fn();
}
if (typeof window !== "undefined") {
  // Before a field hears it: the keys do one thing, not also what the field would do with them.
  window.addEventListener("keydown", hear, true);
  window.addEventListener("storage", (e) => { if (e.key === KEPT || e.key === null) { kept = read(); say(); } });
}
