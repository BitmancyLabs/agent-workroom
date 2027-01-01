// seconds: 30
// fits: crates/workroom/web-app/src/page.css crates/workroom/web-app/src/hooks/use-scroll-stop.ts crates/workroom/web-app/src/components/app/copy.tsx crates/workroom/web-app/src/shell/Shell.tsx crates/workroom/web-app/src/views/Overview.tsx
// Every word can be read and every part reached: quiet words have 4.5 to 1 against what is behind them, light and dark;
// the side column is a landmark, on a phone too; Summary and Board say which is on; headings go down one level at a time;
// what scrolls on its own scrolls by key; and the small buttons of the side column are 24 px.
//   node pages-readable.mjs WORKROOM [PICTURE-FOLDER]
import { docx } from "./documents.mjs";
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-readable");
const { b, ok, get, post } = w;
const q = JSON.stringify;
// Puts the elements `css` aside in the page, for a function run there next: no value of ours goes into a function's text.
const shown = (css) => b.evaluate(`void (window.shown = document.querySelectorAll(${q(css)}))`);
// The lowest contrast (WCAG) of the words `css` that show, each against the backgrounds under it, painted one on the other.
const lowest = async (css) => { await shown(css); return b.evaluate(`(() => {
  const x = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
  const lum = () => { const f = (v) => { v /= 255; return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; const [r, g, b] = x.getImageData(0, 0, 1, 1).data; return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b); };
  const paint = (c) => { x.fillStyle = c; x.fillRect(0, 0, 1, 1); return lum(); };
  const all = [...window.shown].filter((e) => e.checkVisibility() && e.innerText.trim());
  return all.length ? Math.min(...all.map((e) => {
    const under = []; for (let p = e; p; p = p.parentElement) under.unshift(getComputedStyle(p).backgroundColor);
    paint('white'); let back = 0; for (const c of under) back = paint(c);
    const words = paint(getComputedStyle(e).color);
    return (Math.max(words, back) + 0.05) / (Math.min(words, back) + 0.05);
  })) : 0;
})()`); };
const reads = async (theme, kinds) => {
  for (const [what, css] of kinds) { const c = await lowest(css); ok(c >= 4.5, `${theme}: ${what} can be read (${c.toFixed(2)} to 1)`, css); }
};
const eachTheme = async (fn) => {
  for (const theme of ["light", "dark"]) {
    await b.evaluate(`localStorage.setItem('workroom.theme', '${theme}')`); await b.reload(); await b.settle();
    ok(await b.evaluate("document.documentElement.classList.contains('dark')") === (theme === "dark"), `the page is ${theme}`);
    await fn(theme);
  }
};
// The levels of the headings that show, in the page's order, without those an agent wrote.
const levels = () => b.evaluate("[...document.querySelectorAll('#main :is(h1, h2, h3, h4, h5, h6, [role=heading])')].filter((e) => e.checkVisibility() && !e.closest('.md')).map((e) => Number(e.ariaLevel ?? e.tagName[1]))");
const inOrder = async (where, first, most) => {
  const all = await levels();
  ok(all[0] === first && Math.max(...all) >= most && all.every((n, i) => !i || n <= all[i - 1] + 1), `${where}: its headings go down one level at a time`, all.join());
};
// Tab, from where the keyboard is, until it is on `css`.
const tabTo = async (css, most = 40) => {
  for (let i = 0; i < most; i++) { if (await b.evaluate(`!!document.activeElement?.matches(${q(css)})`)) return true; await b.key("Tab"); }
  return false;
};
const stops = async (css) => {
  await shown(css);
  return b.evaluate("(() => { const e = window.shown[0]; return { stop: e.tabIndex === 0, name: e.ariaLabel, more: e.scrollHeight > e.clientHeight + 1 || e.scrollWidth > e.clientWidth + 1, size: [e.clientWidth, e.scrollWidth, e.clientHeight, e.scrollHeight] }; })()");
};
const LANDMARK = "nav[aria-label='Side column']";

try {
  // --------------------------------------------------------------------------- an Overview with nothing on it, and setup
  await b.viewport(1280, 900, false);
  await w.open("overview");
  await b.tap("#overview-mode [data-mode=board]");
  const mode = () => b.evaluate("[...document.querySelectorAll('#overview-mode[role=group][aria-label] > button')].map((e) => `${e.dataset.mode} ${e.ariaPressed}`).join()");
  ok(await mode() === "summary false,board true", "Board says it is pressed, and Summary that it is not", await mode());
  await eachTheme(async (theme) => {
    await b.wait("#needs-cards .empty-note", 10000);
    await reads(theme, [["that nothing waits and no agent works", "#overview-summary .empty-note"]]);
    await b.tap("#overview-mode [data-mode=board]");
    await reads(theme, [["an empty column of the board", ".col-empty"]]);
    await b.click("#settings-open"); await b.wait("#settings .setting-key", 10000);
    await reads(theme, [["a setting's own key", "#settings .setting-key"]]);
    await b.click("#setup-open"); await b.wait("#setup:not([hidden]) #su-steps li", 10000);
    await reads(theme, [["the steps of the setup", "#su-steps li"]]);
  });

  // ------------------------------------------------------------------------------------- tasks, a goal, a workspace
  const project_id = w.project.id;
  const make = async (title, prompt) => { const { id } = await post("/api/tasks", { project_id, title, prompt, mode: "ask" }); await post(`/api/tasks/${id}/start`); return id; };
  const done = await make("Plan the fair", `putnow letter.docx ${docx([{ h: 1, text: "Our fence" }, "Dear neighbour,", { h: 2, text: "The paint" }]).toString("base64")}\nsay Ready.`);
  await waitFor(async () => (await get(`/api/tasks/${done}`)).task.state === "idle", "the first turn");
  const asks = await make("Count the words", "bash touch counted.txt");
  await waitFor(async () => (await get(`/api/tasks/${asks}`)).permissions.length, "the request");
  await post("/api/orgs/default/goals", { name: "Open the shop" });

  await b.goto(`${w.url}#task-${done}`);
  await eachTheme(async (theme) => {
    await b.wait("#main .turn-end", 20000);
    await reads(theme, [["a message's time", ".msg .who span"], ["how a turn ended", ".turn-end"], ["the reply box's hint", ".aui-lexical-placeholder"],
      ["the keys under the reply box", ".cm-hint span, .cm-hint kbd"]]);
  });
  await inOrder("a task", 2, 3);
  await b.tap("[data-tab=changes]"); await b.tap("#rv-files [data-file='letter.docx']"); await b.wait("#preview .preview-doc [role=heading]", 10000);
  await inOrder("a task's changes, with a Word document open", 2, 5);
  await b.goto(`${w.url}#task-${asks}`); await b.wait("#asks .ask-card .head", 20000);
  await inOrder("a task that asks", 2, 3);
  await b.goto(`${w.url}#record`);
  await eachTheme(async (theme) => { await b.wait("table.record td.r-seq", 20000); await reads(theme, [["the Record's numbers", "table.record td.r-seq"]]); });
  await b.goto(`${w.url}#overview`);
  await eachTheme(async (theme) => { await b.wait(".happened .ts", 20000); await reads(theme, [["the times of what just happened", ".happened .ts"]]); });
  await inOrder("Overview", 1, 3);
  await b.tap("#overview-mode [data-mode=board]"); await inOrder("Overview's board", 1, 3);
  for (const [view, there] of [["tasks", "#project-table table"], ["goals", ".goal-name"], ["orgs", ".org-name"]]) {
    await w.open(view); await b.wait(`#view-${view} ${there}`, 20000); await inOrder(view, 1, 2);
  }

  // ---------------------------------------------------------------------------- the side column and its small buttons
  await b.viewport(820, 1100, false);
  await b.goto(`${w.url}#task-${done}`); await b.wait("#side .tarchive", 20000); await b.settle();
  const small = await b.evaluate(`[...document.querySelectorAll("#side :is(.open-beside, .tarchive)")].map((e) => {
    const r = e.getBoundingClientRect(), row = e.closest("li").getBoundingClientRect();
    const next = [...e.closest("li").querySelectorAll(".open-beside, .tarchive")].filter((o) => o !== e).map((o) => o.getBoundingClientRect());
    return { of: e.ariaLabel, width: r.width, height: r.height, row: row.height, inside: r.top >= row.top && r.bottom <= row.bottom, apart: next.every((n) => n.left >= r.right || n.right <= r.left) };
  })`);
  ok(small.length > 5 && small.every((s) => s.width >= 24 && s.height >= 24 && s.inside && s.apart && s.row <= 36), "820 px: Open beside and Archive are 24 px, in rows as high as before", q(small));
  ok(await b.visible(`#side ${LANDMARK} #task-new`) && await b.visible(`#side ${LANDMARK} #settings-open`), "the side column is a landmark with a name, from its head to its foot");
  await b.viewport(390, 664); await b.settle();
  ok(!(await b.visible(LANDMARK)), "390 px: closed, the column is not there");
  await b.tap("[aria-label='Open the side column']"); await b.wait("[role=dialog] #task-new", 10000); await b.settle();
  ok(await b.visible(`[role=dialog] ${LANDMARK} #task-new`), "390 px: open, it is the same landmark");
  await b.key("Escape"); await b.gone("[role=dialog] #task-new", 5000);

  // ------------------------------------------------------------------------------------- what scrolls, by the keyboard
  // The command stands in a fold, which is scrolled to and opened where it is folded: nothing in a folded one can be measured.
  const unfold = async () => {
    await b.wait("#schedules-terminal > summary", 20000);
    if (await b.evaluate("document.querySelector('#schedules-terminal').open")) return;
    await b.evaluate("document.querySelector('#schedules-terminal > summary').scrollIntoView({ block: 'center' })");
    await b.tap("#schedules-terminal > summary");
  };
  await b.viewport(320, 640); await w.open("triggers"); await unfold();
  const code = "#schedules-state [data-slot=copy-text]", left = () => b.evaluate(`document.querySelector(${q(code)}).scrollLeft`);
  let box = await stops(code);
  ok(box.more && box.stop && box.name === "The command", "320 px: a command longer than its box is a stop of Tab, with a name", q(box));
  await b.evaluate("document.querySelector('#schedules-settings').focus()");
  ok(await tabTo(code, 3), "Tab reaches it");
  await b.key("ArrowRight", "ArrowRight", 39); await b.until(`document.querySelector(${q(code)}).scrollLeft > 0`, "the command to scroll", 5000).catch(() => {});
  ok(await left() > 0, "and the arrow key scrolls it");
  await b.viewport(1280, 800, false); await b.settle(); await unfold();
  await b.until(`document.querySelector(${q(code)}).tabIndex !== 0`, "the stop to go", 5000).catch(() => {});
  box = await stops(code);
  ok(box.size[0] > 0 && !box.more && !box.stop, "1280 px: one that shows whole is no stop", q(box));

  for (const name of ["Planner", "Writer"]) await post("/api/orgs/default/agents", { name, kind: "claude", about: "Helps", instructions: "Be brief" });
  const room = (await post("/api/rooms", { agents: ["planner", "writer"], name: "Spring fair" })).room.id;
  const LINES = "#room-lines", top = () => b.evaluate(`document.querySelector("${LINES}").scrollTop`);
  // (High enough that the words of an empty chat show whole.)
  await b.viewport(1280, 1000, false); await b.goto(`${w.url}#team/${room}`); await b.wait(LINES, 20000); await b.settle();
  box = await stops(LINES);
  ok(!box.more && !box.stop && box.name === "What was said", "a team chat with nothing said is no stop", q(box));
  await post(`/api/rooms/${room}/say`, { text: `@planner\nsay Ready.${"\nOne more thing for the fair.".repeat(60)}` });
  await b.until(`document.querySelector("${LINES}").tabIndex === 0 && document.querySelector("${LINES}").scrollTop > 0 && /Nobody is answering/.test(document.querySelector("#room-status").innerText)`, "the full chat", 30000).catch(() => {});
  box = await stops(LINES);
  ok(box.more && box.stop, "a full one is a stop of Tab", q(box));
  await b.evaluate("document.querySelector('#room-project').focus()");
  ok(await tabTo(LINES, 3), "Tab reaches what was said");
  await b.settle(); const was = await top();
  await b.key("ArrowUp"); await b.until(`document.querySelector("${LINES}").scrollTop < ${was}`, "the chat to scroll", 5000).catch(() => {});
  ok(was > 0 && await top() < was, "and the arrow key scrolls it", `${was} to ${await top()}`);
  ok(await b.evaluate(`[...document.querySelector("${LINES}").children].every((e) => e.tagName === "LI")`), "the list of what was said holds list items alone");
} catch (e) { await w.done(e); }
await w.done();
