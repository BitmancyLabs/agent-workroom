// seconds: 25
// fits: crates/workroom/src/engine/me.rs crates/workroom/src/people.rs crates/workroom/web-app/src/lib/me.ts crates/workroom/web-app/src/shell/AskName.tsx crates/workroom/web-app/src/views/settings/NameRow.tsx
// What the person is called: the page asks once, in a line under the top bar that is in nobody's way. Later is
// remembered, also after a reload; a name in any script comes back as it was typed, on this computer and signed in from
// elsewhere; Settings says, changes and takes it away. What the person did still says "You", and the record never holds
// the name. The line has the same shape at every size of window. Once it is gone the keyboard goes on in the page. In a
// brand-new Workroom it waits for the setup steps and "Before you start". In the second Workroom the browser is at a made-up name,
// lan.test, as another computer is.
//   node pages-ask-name.mjs WORKROOM [PICTURE-FOLDER]
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { bootWorkroom, startWorkroom, waitFor } from "./kitpage.mjs";
import { OVERLAPS } from "./overlap.mjs";

const w = await startWorkroom("pages-ask-name", { askName: true, browserArgs: ["--host-resolver-rules=MAP lan.test 127.0.0.1"] });
const { b, ok } = w;
const LINE = "#ask-name", FIELD = "#ask-name-field";
const NAME = "José 李小龍 👩‍💻 Zoë";
const q = JSON.stringify;
const value = (css) => b.evaluate(`document.querySelector(${q(css)})?.value`);
// Words put in by the browser itself where the focus is, in place of what is there, and sent with Enter.
const enter = async (css, text) => {
  await b.evaluate(`document.querySelector(${q(css)}).focus()`);
  await b.evaluate(`document.querySelector(${q(css)}).select()`);
  if (text) await b.send("Input.insertText", { text });
  else { await b.send("Input.dispatchKeyEvent", { type: "keyDown", key: "Backspace", code: "Backspace", windowsVirtualKeyCode: 8 }); }
  await b.key("Enter");
};
// The page has read its state, so a line that is to be there is there.
const loaded = () => b.until("document.querySelector('#live')?.classList.contains('on')", "the page to be live", 20000);
// A button pressed with the keyboard alone, and what has the focus now.
const press = async (css) => { await b.evaluate(`document.querySelector(${q(css)}).focus()`); await b.key("Enter"); };
const focus = () => b.evaluate("(() => { const e = document.activeElement; return e ? `${e.tagName}#${e.id}` : 'nothing'; })()");
// The keyboard is at the page's main part, and Tab goes to the first thing in it.
const goesOnInMain = async () => {
  const at = await focus();
  await b.key("Tab");
  const next = await b.evaluate("(() => { const m = document.querySelector('#main'), e = document.activeElement; return e !== m && m.contains(e); })()");
  return { good: at.endsWith("#main") && next, at, then: await focus() };
};
const SETTING = "#settings-name input";
const openSettings = async () => { await b.click("#settings-open"); await b.click("#settings-nav [data-section=general]", 10000); await b.wait(SETTING, 10000); };
const noLine = async () => { await loaded(); return !(await b.visible(LINE)); };

let second, third, error;
try {
  // ------------------------------------------------------------------ on this computer, without a sign-in
  const me = async () => (await w.get("/api/state")).me;
  await w.open("overview");
  await b.wait(LINE, 10000);
  ok(/What should we call you\?/.test(await b.text(LINE)) && await b.evaluate(`document.querySelectorAll('${LINE} input').length === 1 && [...document.querySelectorAll('${LINE} button')].map((e) => e.innerText).join() === 'Save,Later'`),
    "the page asks for the name: one field, one button and Later", await b.text(LINE));
  ok(!(await b.evaluate(`document.querySelector('${LINE}').contains(document.activeElement)`)), "it does not take the focus");

  // The same shape everywhere, and nothing runs into it.
  const task = (await w.post("/api/tasks", { project_id: w.project.id, title: "Mine", prompt: "say hello" })).id;
  const shapes = new Set(), wrong = [];
  for (const [width, height] of [[320, 640], [390, 844], [700, 900], [1024, 800], [1920, 1080]]) {
    await b.viewport(width, height, width < 641);
    for (const view of ["overview", `task-${task}`]) {
      await b.evaluate(`location.hash = ${q(view)}`);
      await b.settle(); await b.settle();
      const s = await b.evaluate(`(() => {
        const line = document.querySelector('${LINE}').getBoundingClientRect(), top = document.querySelector('#top').getBoundingClientRect();
        const [label, field, save, later] = ['label', 'input', '[type=submit]', '#ask-name-later'].map((c) => document.querySelector('${LINE} ' + c).getBoundingClientRect());
        const level = [field, save, later].every((r) => Math.abs(r.top - field.top) < 1 && r.height === field.height);
        return { shape: [label.bottom <= field.top, level, field.right < save.left && save.right < later.left, Math.round(line.height), Math.round(line.top - top.bottom)].join(), room: field.width >= 120 && later.right <= innerWidth };
      })()`);
      shapes.add(s.shape);
      const over = await b.evaluate(OVERLAPS);
      if (!s.room || over.length || !(await w.fits())) wrong.push(`${view} at ${width}: ${JSON.stringify(s)} ${over.join(" | ")}`);
    }
    await w.shot(`ask-name-${width}.png`);
  }
  ok(shapes.size === 1 && [...shapes][0].startsWith("true,true,true"), "it has one shape at every size of window", [...shapes].join(" / "));
  ok(!wrong.length, "and nothing overlaps it or runs off the side", wrong.join(" || "));
  await b.viewport(1280, 900, false);

  // No wall: the rest of the page works meanwhile.
  await b.click("#side [data-view=tasks]");
  await b.wait("#view-tasks:not([hidden])", 5000);
  await b.click("#task-new");
  await b.wait("#task-dialog:not([hidden])", 5000);
  await b.key("Escape");
  ok(await b.visible(LINE) && (await me()).ask, "one can go on working without answering, and the question stays");

  // What cannot be a name is said beside the field, and nothing is lost or kept.
  await b.click(`${LINE} [type=submit]`);
  ok(/Write a name first/.test(await b.text(`${LINE} [role=alert]`)), "Save with nothing in it says what is missing", await b.text(LINE));
  await enter(FIELD, "x".repeat(81));
  await b.until(`/at most 80/.test(document.querySelector('${LINE} [role=alert]')?.innerText ?? '')`, "the refusal", 10000);
  ok((await value(FIELD)).length === 81 && (await me()).name === "", "a name that is too long is refused in words, and stays in the field", await b.text(LINE));

  ok(await b.evaluate(`document.activeElement === document.querySelector(${q(FIELD)})`), "and the keyboard is in the field again");

  // With a page beside a task's conversation: one question, above both.
  await b.evaluate(`location.hash = ${q(`task-${task}?beside=overview`)}`);
  await b.wait("#beside", 15000); await b.settle();
  const both = await b.evaluate(`(() => {
    const at = (css) => document.querySelector(css).getBoundingClientRect(), line = at('${LINE}'), main = at('[data-place=main]'), beside = at('#beside');
    return { lines: document.querySelectorAll('${LINE}').length, above: line.bottom <= main.top + 1 && line.bottom <= beside.top + 1, over: line.left <= main.left && line.right >= beside.right };
  })()`);
  ok(both.lines === 1 && both.above && both.over, "with a page beside a task the question is there once, above both", JSON.stringify(both));
  await w.shot("ask-name-beside.png");

  // Later with the keyboard, where that page lies over the conversation: the keyboard goes on in what can be used.
  await b.viewport(700, 900, false);
  await b.until("document.querySelector('[data-place=main]').inert", "the page over the conversation", 10000);
  await press("#ask-name-later");
  await b.gone(LINE, 10000);
  ok(await b.evaluate("document.activeElement === document.querySelector('#beside')"), "after Later the keyboard goes on in the page that lies over the conversation", await focus());
  await b.viewport(1280, 900, false);
  await b.evaluate("location.hash = 'overview'");
  await b.reload();
  ok(await noLine() && !(await me()).ask, "Later puts it away, and it stays away after a reload");
  await b.evaluate("localStorage.clear(); localStorage.setItem('workroom.setup', 'done')");
  await b.reload();
  ok(await noLine(), "also in a browser that knows nothing of it: Workroom remembers it for the person");

  // Said later, in Settings.
  await openSettings();
  ok(await value(SETTING) === "", "Settings has the name, empty as it was not said");
  await enter(SETTING, `  ${NAME} `);
  await waitFor(async () => (await me()).name === NAME, "the name to be saved", 10000);
  await b.reload(); await loaded(); await openSettings();
  ok(await value(SETTING) === NAME, "a name with é, 李 and an emoji comes back as it was typed", await value(SETTING));
  await w.shot("ask-name-settings.png");
  await enter(SETTING, "y".repeat(81));
  await b.until("/at most 80/.test(document.querySelector('#settings-name [role=alert]')?.innerText ?? '')", "the refusal in Settings", 10000);
  ok((await me()).name === NAME, "Settings refuses one that is too long, and the name stays");
  await enter(SETTING, "");
  await waitFor(async () => (await me()).name === "", "the name to be taken away", 10000);
  await b.reload();
  ok(await noLine(), "an empty name takes it away, and the page does not ask again");

  // ------------------------------------------------------------------ signed in from elsewhere
  second = await bootWorkroom("ask-name-elsewhere", { askName: true });
  const port = new URL(second.url).port, secret = ["a page", "password", "for", "this"].join(" ");
  execFileSync(path.resolve(second.bin), ["password", "set"], { input: `${secret}\n`, env: second.env });
  await b.evaluate(`location.href = "http://lan.test:${port}/"`);
  await b.until("document.readyState === 'complete' && !!document.querySelector('#signin')", "the sign-in page", 20000);
  await b.evaluate("localStorage.setItem('workroom.setup', 'done')");
  await b.type("#password", secret);
  await b.click("#signin button");
  await b.wait(LINE, 30000);
  await loaded();
  await enter(FIELD, NAME);
  await b.gone(LINE, 10000);
  const on = await goesOnInMain();
  ok(on.good, "after Save the keyboard goes on in the page's main part", JSON.stringify(on));
  const there = (await second.get("/api/state")).me;
  ok(there.name === NAME && !there.ask, "signed in from elsewhere the page asks too, and Enter saves the name for the same person", JSON.stringify(there));
  await b.reload();
  ok(await noLine(), "and it does not ask again after a reload");
  const says = await b.evaluate("document.body.innerText");
  ok(!says.includes(NAME), "the name stands in front of nothing on the page");
  await b.click("#corner-more");
  await b.wait("#corner-name", 5000);
  ok((await b.text("#corner-name")) === NAME, "the menu that has Sign out is headed by it", await b.text("#corner-name"));
  await w.shot("ask-name-menu.png");
  await b.key("Escape");
  await b.evaluate("location.hash = 'record'");
  await b.until("/changed what Workroom calls you/i.test(document.querySelector('#view-record')?.innerText ?? '')", "the step on the Record page", 15000);
  const line = await b.evaluate("document.querySelector('#view-record').innerText");
  ok(/You\s+changed what Workroom calls you/i.test(line) && !line.includes("José"), "the record says that You changed it, not what it is", line.slice(0, 600));
  const ledger = fs.readFileSync(`${second.base}/data/record/ledger.ndjson`, "utf8");
  ok(ledger.includes("person.name") && !/José|Jos\\u00e9|李/.test(ledger), "nor is it in the record's file");
  // Changed in another place while this page is open.
  await second.post("/api/me", { name: "Sam" });
  await b.click("#settings-open"); await b.click("#settings-nav [data-section=general]", 10000);
  await b.until(`document.querySelector(${q(SETTING)})?.value === "Sam"`, "the name of now", 10000);
  ok(true, "an open page follows a name changed elsewhere");

  // ------------------------------------------------------------------ a brand-new Workroom
  third = await bootWorkroom("ask-name-new", { askName: true, accept: false });
  await b.goto(third.url);
  await b.until("document.querySelector('#setup')?.checkVisibility()", "the setup steps", 20000);
  ok(await noLine() && (await third.get("/api/state")).me.ask, "in a new Workroom the question waits while the setup steps are there");
  await b.click("#setup-skip");
  await b.until("document.querySelector('#consent')?.checkVisibility()", "Before you start", 10000);
  ok(await noLine(), "and while Before you start is there");
  await b.click("#consent-accept");
  await b.wait(LINE, 10000);
  ok(await b.evaluate(`document.querySelectorAll('${LINE}').length === 1`), "once both are done the page asks");
  await press("#ask-name-later");
  await b.gone(LINE, 10000);
  const after = await goesOnInMain();
  ok(after.good, "after Later the keyboard goes on in the page's main part", JSON.stringify(after));

  // Somebody else's step. There is no second person to sign in yet, so the test writes one down in the first one's place.
  await third.post("/api/me", { name: "Sam" });
  await third.restart((home) => execFileSync("python3", ["-c", "import sqlite3,sys; c=sqlite3.connect(sys.argv[1]); c.executescript(\"UPDATE people SET computer = 0; INSERT INTO people (id, computer, created_ts) VALUES ('0190a5c0-0000-7000-8000-000000000002', 1, 1);\")", `${home}/workroom.db`]));
  await b.evaluate("location.hash = 'record'");
  await b.reload();
  await b.wait(LINE, 20000);
  await third.post("/api/me", { name: "Lou" });
  await b.gone(LINE, 10000);
  await b.reload();
  await b.until("/calls them/i.test(document.querySelector('#view-record')?.innerText ?? '') && /calls you/i.test(document.querySelector('#view-record').innerText)", "both steps on the Record page", 15000);
  const steps = await b.evaluate("document.querySelector('#view-record').innerText");
  ok(/Sam\s+changed what Workroom calls them/i.test(steps) && /You\s+changed what Workroom calls you/i.test(steps) && !steps.includes("Lou"), "somebody else's step says who it was, one's own says You", steps.slice(0, 900));
} catch (e) { error = e; }
await Promise.all([second?.stop(), third?.stop()]);
await w.done(error);
