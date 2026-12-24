// seconds: 20
// fits: crates/workroom/web-app/src/lib/keys.ts crates/workroom/web-app/src/views/settings/Keyboard.tsx
// Keyboard in Settings, opened from Ctrl K: every key is listed; one is changed by pressing the new keys, switched off and
// on, and set back, and the buttons and Ctrl K say the keys of now; what cannot be used is refused with why. A key that is
// a character does nothing in a field, and neither does one that AltGr types. It fits a phone.
//   node pages-keys-settings.mjs WORKROOM [PICTURE-FOLDER]
import { FITS, startWorkroom } from "./kitpage.mjs";

const w = await startWorkroom("pages-keys-settings");
const { b, ok, post } = w;
// A value as a literal of the code the browser runs: characters that could end a script or a line in it are escaped too.
const literal = (value) => JSON.stringify(value).replace(/[<>\/\u2028\u2029]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const CTRL = 2;
const press = async (key, modifiers = 0) => {
  const letter = /^[a-z]$/.test(key), code = letter ? `Key${key.toUpperCase()}` : key;
  const e = { key, code, modifiers, windowsVirtualKeyCode: letter ? key.toUpperCase().charCodeAt(0) : { F2: 113, F8: 119, F5: 116, Escape: 27, Enter: 13, Tab: 9 }[key] ?? 0 };
  await b.send("Input.dispatchKeyEvent", { type: letter && !modifiers ? "keyDown" : "rawKeyDown", ...e, ...(letter && !modifiers ? { text: key } : {}) });
  await b.send("Input.dispatchKeyEvent", { type: "keyUp", ...e });
  await b.settle();
};
const row = (id) => `#settings-body [data-keys="${id}"]`;
const say = (id) => b.text(row(id));
const on = (css) => b.evaluate(`!!document.querySelector(${literal(css)})?.checkVisibility()`);
const change = async (id, key, modifiers) => { await b.click(`${row(id)} [data-change]`); await press(key, modifiers); };
const keyboard = async () => {
  await b.evaluate("document.querySelector('#jump').focus()"); await b.type("#jump", "keyboard");
  await b.click("#jump-list [data-command=Keyboard]");
  await b.until(`!document.querySelector("#settings").hidden && !!document.querySelector(${literal(row("next"))})?.checkVisibility()`, "Keyboard in Settings", 10000);
};
const shut = async () => { await b.click("#settings-close"); await b.until("document.querySelector('#settings').hidden", "Settings to close", 5000); };
const side = () => b.evaluate("document.querySelector('[data-slot=sidebar][data-state]').dataset.state");
const formOpen = () => b.evaluate("!document.querySelector('#task-dialog').hidden");

try {
  const t = await post("/api/tasks", { project_id: w.project.id, title: "Sort the photos", prompt: "say done" });
  await b.viewport(1280, 900, false);
  await b.goto(`${w.url}#task-${t.id}`); await b.wait("#t-panel", 20000); await b.settle();

  await keyboard();
  const all = await b.text("#settings-body section[data-section=keyboard]");
  ok(["F2", "Shift F2", "Ctrl Shift F2", "Ctrl K", "Ctrl B", "Ctrl Alt B", "Up", "Enter", "Ctrl Enter", "Escape", "/", "@"].every((k) => all.split("\n").some((l) => l.trim() === k)),
    "Ctrl K's Keyboard opens the list of every key", all);
  await w.shot("keyboard-wide.png");

  // ------------------------------------------------------------------------------------------------------------- changed
  await b.click(`${row("side")} [data-change]`);
  await press("Escape");
  ok(await on("#settings") && /Ctrl B/.test(await say("side")), "Escape while it waits for the new keys leaves them, and Settings open");
  await change("side", "F8");
  ok(/Saved: F8/.test(await say("side")) && /default: Ctrl B/.test(await say("side")), "the new keys are saved as they are pressed, and the default is named", await say("side"));
  await change("details", "F8");
  ok(/F8 is already used for “Side column”/.test(await say("details")), "keys that another has are refused, with whose they are", await say("details"));
  await press("F5");
  ok(/Browsers keep F5/.test(await say("details")), "and so are the browser's own", await say("details"));
  await press("c", CTRL);
  ok(/Ctrl C is needed for writing/.test(await say("details")), "and those for writing", await say("details"));
  await press("Escape");
  await b.click(`${row("next")} [role=switch]`);
  await change("new", "n");
  ok(/only while you are not writing/.test(await say("new")), "a single character is taken, and its row says when it works", await say("new"));
  await w.shot("keyboard-changed.png");
  await shut();
  ok(await b.evaluate("document.querySelector('#side-toggle').title") === "Hide the side column (F8)", "the button names the new keys");
  await b.evaluate("document.activeElement?.blur()");
  await press("b", CTRL);
  ok(await side() === "expanded", "the old keys do nothing more");
  await press("F8");
  ok(await side() === "collapsed", "the new ones do it");
  await b.reload(); await b.wait("#t-panel", 20000); await b.settle();
  await press("F8");
  ok(await side() === "expanded", "after a reload too");

  // --------------------------------------------------------------------------------------- switched off, and in a field
  await press("F2");
  ok(await b.evaluate("document.querySelector('#toast').hidden") && await b.evaluate("location.hash") === `#task-${t.id}`, "a key that is switched off does nothing");
  await b.evaluate("document.querySelector('#jump').focus()"); await b.type("#jump", "");
  await press("n");
  ok(!(await formOpen()) && await b.evaluate("document.querySelector('#jump').value") === "n", "a key that is a character is typed in a field, and does nothing else");
  ok(!/F2/.test(await b.text("#jump-list")), "Ctrl K's list shows no keys for what is switched off", await b.text("#jump-list"));
  await b.type("#jump", ""); await b.evaluate("document.activeElement.blur()");
  await press("n");
  ok(await formOpen(), "outside of one it does what it is for");
  await press("Escape");
  await b.until("document.querySelector('#task-dialog').hidden", "New task to close", 5000);
  // As Windows sends { on a Hungarian or a Czech keyboard: Ctrl and Alt held, and AltGraph.
  const shown = () => b.evaluate("getComputedStyle(document.querySelector('.details')).display !== 'none'");
  const typed = (altGraph) => b.evaluate(`document.querySelector("#jump").dispatchEvent(new KeyboardEvent("keydown", { key: ${altGraph ? '"{"' : '"b"'}, code: "KeyB", ctrlKey: true, altKey: true, modifierAltGraph: ${altGraph}, bubbles: true, cancelable: true }))`);
  const was = await shown();
  ok(await typed(true) === true && await shown() === was, "a character that AltGr types with B's key is typed, and the details stay");
  ok(await typed(false) === false, "Ctrl Alt B itself is the details' keys"); await b.settle();
  ok(await shown() !== was, "and hides or shows them");

  // --------------------------------------------------------------------------------------------------------------- back
  await keyboard();
  await b.click(`${row("side")} [data-reset]`);
  ok(/Ctrl B/.test(await say("side")) && !/default/.test((await say("side")).replace("Back to the default", "")), "Reset to default sets one back", await say("side"));
  await b.click("#keys-reset");
  ok(await b.evaluate("localStorage.getItem('workroom.keys')") === null && await b.evaluate(`document.querySelector(${literal(`${row("next")} [role=switch]`)}).getAttribute("aria-checked")`) === "true", "Reset all sets back the rest");
  await b.type("#settings-find", "reply"); await b.settle();
  ok(await on(row("reply")) && !(await on(row("side"))), "Settings' search finds a key by its words");
  await b.type("#settings-find", ""); await b.click("#settings-nav [data-section=keyboard]");
  for (const [width, height] of [[900, 860], [390, 844]]) {
    await b.viewport(width, height, width < 641); await b.settle();
    const out = await b.evaluate(`[...document.querySelectorAll("#settings-body section[data-section=keyboard] *")].filter((e) => { const r = e.getBoundingClientRect(); return r.width && (r.right > innerWidth + 1 || r.left < -1); }).length`);
    ok(out === 0 && await b.evaluate(FITS), `at ${width} wide nothing of it runs off the side`, String(out));
    await w.shot(`keyboard-${width}.png`);
  }
  await w.done();
} catch (e) { await w.done(e); }
