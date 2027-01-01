// seconds: 25
// fits: crates/workroom/web-app/src/lib/windowKeys.ts crates/workroom/web-app/src/lib/overlay.ts crates/workroom/web-app/src/shell/pageKeys.ts
// The page's windows with the keyboard alone, from a first start: in each, Tab and Shift Tab go all the way round and
// never behind it, the focus goes in when it opens (not to a button that accepts something) and back to what opened it
// when it closes. One over another, a menu over one, and a note at the foot of the page while one is open.
//   node pages-window-keys.mjs WORKROOM [PICTURE-FOLDER]
import { bootWorkroom } from "./kitpage.mjs";
import { openBrowser } from "./browser.mjs";

const w = await bootWorkroom("pages-window-keys", { accept: false });
const { ok } = w;
const q = JSON.stringify;
const b = await openBrowser(`${w.base}/chrome`);
const tab = async (back) => {
  const e = { key: "Tab", code: "Tab", windowsVirtualKeyCode: 9, modifiers: back ? 8 : 0 };
  await b.send("Input.dispatchKeyEvent", { type: "rawKeyDown", ...e }); await b.send("Input.dispatchKeyEvent", { type: "keyUp", ...e });
};
const has = (css) => b.evaluate(`!!document.activeElement?.matches(${q(css)})`);
const at = () => b.evaluate("(() => { const e = document.activeElement; return `${e?.tagName}#${e?.id} ${e?.innerText?.slice(0, 40) ?? ''}`; })()");
const goesTo = async (css, what) => { const there = await b.until(`!!document.activeElement?.matches(${q(css)})`, css, 5000).then(() => true, () => false); ok(there, what, await at()); };
const press = async (css) => { await b.wait(css, 10000); await b.evaluate(`document.querySelector(${q(css)}).focus()`); await b.key("Enter"); };
const shows = (id) => b.until(`!document.getElementById(${q(id)}).hidden`, `${id} to open`, 10000);
const closed = async (id) => b.evaluate(`document.getElementById(${q(id)}).hidden`);
// Tab until the keyboard is where it began, each way: how many stops there were, and those outside the window. The
// browser's own stop, between the last and the first, is nowhere on the page.
const round = async (id, what, also = "#toast") => {
  const stops = [], out = [];
  for (const back of [false, true]) {
    await b.evaluate("window.__first = null");
    for (let i = 0; i < 150; i++) {
      await tab(back);
      const s = await b.evaluate(`(() => { const e = document.activeElement; if (!e || e === document.body) return "none";
        if (window.__first === e) return "round"; window.__first ??= e;
        return e.closest(${q(`#${id}, ${also}`)}) && e.checkVisibility() ? "in" : \`\${e.tagName}#\${e.id} \${e.getAttribute("aria-label") ?? e.innerText.slice(0, 30)}\`; })()`);
      if (s === "round") break;
      if (s === "in") stops.push(s); else if (s !== "none") out.push(s);
      if (i === 149) out.push("never came round");
    }
  }
  ok(stops.length >= 4 && !out.length, `${what}: Tab and Shift Tab go all the way round and never behind it`, `${stops.length} stops; outside: ${out.slice(0, 6).join(" | ")}`);
};

let error;
try {
  await b.viewport(1280, 860, false);
  // ------------------------------------------------------------------------- the first start: setup, "Before you start"
  await b.goto(w.url);
  await shows("setup"); await b.wait("#su-next", 10000); await b.settle();
  await goesTo("#setup h1", "the first start puts the keyboard at the setup's title");
  await round("setup", "the setup");
  await b.key("Escape");
  ok(!(await closed("setup")), "Escape does not close the setup");
  await press("#setup-skip"); await shows("consent");
  await goesTo("#consent-title", "“Before you start” puts it at its title, not at the button that accepts it");
  await round("consent", "“Before you start”");
  await b.key("Escape");
  ok(!(await closed("consent")), "Escape does not close it either");
  await press("#consent-later");
  await goesTo("#main", "opened by no button, it leaves the keyboard at the page's main part");
  await press("#consent-open"); await shows("consent"); await goesTo("#consent-title", "opened again, at its title again");
  await press("#consent-later"); await goesTo("#consent-open", "closed, back at the button that opened it");
  await press("#consent-open"); await shows("consent"); await press("#consent-accept");
  await b.until("document.querySelector('#consent').hidden", "it to be accepted", 10000);

  // ------------------------------------------------------------- Add a project, the project's check over it, and a note
  await press("#project-new"); await shows("project-dialog");
  await goesTo("#project-dialog input[data-role=name]", "Add a project puts it in the first field");
  await round("project-dialog", "Add a project");
  await press("#project-add");
  await b.until("!document.querySelector('#toast').hidden", "the note at the foot of the page", 5000);
  ok(/folder/.test(await b.evaluate("[...document.querySelectorAll('#toast-say [role]')].filter((e) => !e.closest('[inert], [aria-hidden=true]')).map((e) => e.textContent).join('')")), "a note that comes while it is open is read out");
  await b.evaluate("document.querySelector('#project-cancel').focus()");
  let reached = false;
  for (let i = 0; i < 40 && !reached; i++) { await tab(); reached = await has("#toast-close"); }
  ok(reached, "its button is reached with Tab", await at());
  await b.key("Enter");
  ok(await b.evaluate("document.querySelector('#toast').hidden") && !(await closed("project-dialog")), "and closes the note, not the window");
  await b.type("#project-path", w.repo); await b.key("Enter"); await shows("project-check");
  await goesTo("#pc-add", "the project's check puts it on its button, as it did");
  await round("project-check", "the project's check, over Add a project");
  ok(await b.evaluate("document.elementFromPoint(3, 300)?.closest('.overlay')?.id === 'project-check' && document.querySelector('#project-dialog').inert"), "the window under it is out of reach");
  await press("#pc-back"); await goesTo("#project-path", "closed, back in the window under it, where it was opened");
  await round("project-dialog", "Add a project, on top again");
  await b.key("Escape"); await goesTo("#project-new", "Escape closes it, back at the + that opened it");

  // ---------------------------------------------------------------------- New task at every width, and a menu over it
  const { id } = await w.post("/api/projects", { path: w.repo, start_tracking: false });
  await b.goto(`${w.url}#project/${id}`); await b.reload(); await b.wait("#pp-settings", 20000); await b.settle();
  await press("#task-new"); await shows("task-dialog");
  await goesTo("#task-prompt", "New task keeps its text box");
  for (const width of [1440, 950, 820, 320, 390]) { await b.viewport(width, 860, false); await round("task-dialog", `New task at ${width} px`); }
  // A phone's page is drawn anew, without the button that opened it.
  await b.key("Escape"); await goesTo("#main", "closed when its button is gone, it leaves the keyboard at the page's main part");
  await press("#tab-new"); await shows("task-dialog"); await goesTo("#task-prompt", "a phone's New task, the same");
  await b.key("Escape"); await goesTo("#tab-new", "and back at its button");
  await b.viewport(1280, 860, false);
  await press("#task-new"); await shows("task-dialog"); await goesTo("#task-prompt", "New task on a wide page again");
  await press("#task-dialog [id=task-project] button, #task-dialog button[id=task-project]");
  await b.wait("[data-slot=popover-content][data-open]", 5000);
  ok(await b.evaluate("!!document.activeElement.closest('[data-slot=popover-content]')"), "a menu over it has the keyboard", await at());
  await b.key("Escape"); await b.gone("[data-slot=popover-content]", 5000);
  await goesTo("#task-project button, button#task-project", "Escape closes the menu alone, back at its button");
  ok(!(await closed("task-dialog")), "and the window stays");
  await b.key("Escape"); await goesTo("#task-new", "Escape closes it, back at New task");

  // ------------------------------------------------------------------------------------------- Settings, a project's own
  await press("#settings-open"); await shows("settings");
  await goesTo("#settings-close", "Settings keeps its Done"); await round("settings", "Settings");
  await press("#settings-close"); await goesTo("#settings-open", "Done closes it, back at Settings");
  await press("#settings-open"); await shows("settings"); await press("#setup-open"); await shows("setup");
  await goesTo("#setup h1", "the setup, out of Settings, at its title");
  await press("#setup-skip"); await goesTo("#settings-open", "closed, back at what opened Settings");
  await press("#pp-settings"); await shows("project-settings");
  await goesTo("#ps-close", "a project's settings keep their Done"); await round("project-settings", "a project's settings");
  await b.key("Escape"); await goesTo("#pp-settings", "Escape closes them, back at their button");
  ok(!(await b.evaluate("[...document.querySelectorAll('#app [inert]')].some((e) => e.querySelector('#main, #projects, #top'))")), "with no window open, nothing of the page is out of reach");
  ok(!b.errors.length, "nothing broke on the page", b.errors.join(" | "));
} catch (e) { error = e; }
if (error) ok(false, "the walk ran to its end", error.stack);
await b.close(); await w.stop();
w.end();
