// Every place of the page at many window widths, as a narrow window, a phone, a tablet, a laptop with the browser zoomed
// in or out, and a wide screen show it: no words, controls or pictures drawn on top of each other, and nothing off the
// side (overlap.mjs). The pages hold rows of every kind first (accounts of each way with long names, agents, a
// workflow, tasks, a budget, a tool), so a column that a long name or a second badge would push over is there to see.
//   node layout-check.mjs WORKROOM [PICTURE-FOLDER]     every width; a picture of each place at each width goes to the folder
//   LAYOUT_ONLY="accounts,task 700,1024" node layout-check.mjs WORKROOM    only those places (task: the task's page) and widths
// The page checks run it as six files, side by side: pages-layout-PART.mjs, each setting LAYOUT_PART to one of PARTS,
// so none is the longest file of a CI share. Each has two or three widths: a width takes about 7 seconds.
// Two more, pages-layout-beside.mjs and pages-layout-beside-wide.mjs, have every place beside a task's conversation
// (shell/Beside.tsx), the second in windows wider than 1280 px.
import fs from "node:fs";
import path from "node:path";
import { startWorkroom, FITS, sleep } from "./kitpage.mjs";
import { OVERLAPS } from "./overlap.mjs";

// The parts, each with the widest window it checks: a width is checked by the first part it fits in, so by one of them.
const PARTS = [["phone", 600], ["narrow", 768], ["tablet", 900], ["small", 1100], ["laptop", 1280], ["wide", Infinity]];
const PART = process.env.LAYOUT_PART ?? "", BESIDE = ["beside", "beside-wide"].includes(PART);
if (PART && !BESIDE && !PARTS.some(([name]) => name === PART)) throw new Error(`layout-check.mjs has no part ${PART}`);
const partOf = (width) => PARTS.find(([, widest]) => width <= widest)[0];
const w = await startWorkroom(PART ? `pages-layout-${PART}` : "pages-layout");
const { b, ok, get, post } = w;
const q = JSON.stringify;

// [CSS width, height, what a person has there]. A browser zoomed to Z% shows a window W px wide as W / (Z / 100) CSS
// px: 1280 px at 125% is 1024, 1440 at 80% is 1800. The widths between 641 (the left column shows) and 1100 are where
// the column takes most of what the page has, so they come close together.
const SIZES = [
  [320, 640, "a small phone"], [390, 844, "a phone"], [600, 900, "a phone on its side"], [641, 900, "the narrowest window with the left column"],
  [700, 900, "a narrow window"], [768, 1000, "a tablet"], [820, 1000, "a narrow window"], [900, 1000, "half a laptop screen"],
  [1024, 900, "1280 px zoomed to 125%"], [1100, 900, "a small laptop"], [1180, 900, "a laptop"], [1280, 900, "a laptop"],
  [1440, 900, "a wide laptop"], [1571, 900, "1257 px zoomed to 80%"], [1920, 1080, "a wide screen"],
  [900, 1000, "half a laptop screen, the left column closed (Ctrl+B)", "closed"], [1180, 900, "a laptop, the left column closed (Ctrl+B)", "closed"],
];
// The windows with a page beside the conversation, and how wide the person made that page (0: its usual width): over the
// conversation on a phone and a narrow window, beside it from there on.
const BESIDE_SIZES = [
  [390, 844, "a phone", "", 0], [900, 1000, "half a laptop screen", "", 0], [1280, 900, "a laptop, the page as narrow as it goes", "", 360],
  [1440, 900, "a wide laptop", "", 0], [1920, 1080, "a wide screen", "", 0], [1920, 1080, "a wide screen, the page as wide as it goes", "", 2000],
];
// Two frames drawn after a scroll, so what is read is what the window shows there (100 ms at most: a page out of view
// gets no frames).
const frames = () => b.evaluate("new Promise((done) => { let n = 0; const f = () => (++n >= 2 ? done() : requestAnimationFrame(f)); requestAnimationFrame(f); setTimeout(done, 100); })");
// What is asked of a page beside besides: it does not scroll sideways (a wide table does, in a box of its own), no figure
// is cut, its title is close under the frame's head, and an open team chat has its reply box in view and, where the list
// is not beside it, a way back to it. In a task's head Finish and the details' button stand together at the right end.
// (Run in the page.)
const besideAsks = String((room) => {
  const out = [], main = document.querySelector("#beside-main"), at = main.getBoundingClientRect();
  const seen = (css, from = main) => [...from.querySelectorAll(css)].filter((e) => e.checkVisibility());
  if (main.scrollWidth > main.clientWidth + 1) {
    // The innermost of what reaches the farthest: what is too wide.
    const reach = (e) => e.getBoundingClientRect().right, all = seen("*"), far = Math.max(...all.map(reach)), e = all.findLast((x) => reach(x) > far - 1);
    out.push(`the page beside scrolls sideways: ${main.scrollWidth} px in ${main.clientWidth}: ${e?.tagName}.${e?.getAttribute("class") ?? ""} "${(e?.textContent ?? "").slice(0, 60)}"`);
  }
  for (const e of seen(".wb-num")) if (e.scrollWidth > e.clientWidth) out.push(`the figure ${e.textContent} is cut: ${e.scrollWidth} px in ${e.clientWidth}`);
  const title = seen("h1")[0]?.getBoundingClientRect();
  if (title && !(title.top - at.top >= 8 && title.top - at.top <= 24)) out.push(`the title is ${Math.round(title.top - at.top)} px under the frame's head`);
  if (room) {
    const box = seen("#room-say")[0]?.getBoundingClientRect();
    if (!box || box.top < at.top || box.bottom > at.bottom || box.right > at.right || box.width < 280) out.push("the team chat's reply box is not in view");
    if (seen("#rooms-list").length + seen("#room-back").length !== 1) out.push("the open team chat has not one way to the other ones");
  }
  for (const head of seen(".task-head", document)) {
    const [finish, panel] = ["#t-finish", "#t-panel"].map((css) => seen(css, head)[0]?.getBoundingClientRect()), end = head.getBoundingClientRect().right;
    if (panel && Math.abs(panel.right - end) > 2) out.push(`the details' button is ${Math.round(end - panel.right)} px from the right end of the head`);
    if (finish && panel && Math.abs((finish.top + finish.bottom - panel.top - panel.bottom) / 2) > 2) out.push("Finish and the details' button are on two lines");
  }
  return out;
});
// The left column opens and closes with Ctrl+B (or Cmd+B), as the shadcn sidebar does.
const toggleSide = () => b.evaluate("window.dispatchEvent(new KeyboardEvent('keydown', { key: 'b', code: 'KeyB', ctrlKey: true, bubbles: true }))");
// Every view the page has, as its router lists them, so a new place is checked from the day it is added.
const VIEWS = JSON.parse(/const VIEWS = (\[[^\]]*\])/.exec(fs.readFileSync(path.join(import.meta.dirname, "../web-app/src/lib/route.ts"), "utf8"))[1].replace(/\s+/g, " "));

try {
  // ---------------------------------------------------------------------------------------- rows of every kind
  await post("/api/accounts", { id: "second-plan", kind: "claude", label: "Second Claude plan for the weekend projects", login_dir: "~/logins/second-plan-weekend" });
  await post("/api/accounts", { id: "qwen-here", kind: "claude", label: "Qwen 4 on this machine", base_url: "http://127.0.0.1:8019", model: "qwen4-35b-a3b-ud-q4-k-xl", context_tokens: 131072, offer: true });
  await post("/api/accounts", { id: "api-key", kind: "claude", label: "Claude API key", api: "anthropic" });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  for (const [name, about] of [["Planner", "Splits a goal into steps a person can check"], ["Careful reviewer with a long name", "Reads every change twice"], ["Writer", ""]]) {
    await post("/api/orgs/default/agents", { name, kind: "claude", about, ...(name === "Planner" ? { account: "qwen-here" } : {}) });
  }
  await post("/api/orgs/default/workflows", { text: [
    "schema: 1", "id: letters", "name: Letters to the neighbours", "start: todo", "", "steps:",
    "  - id: todo", "    name: To do", "    category: backlog",
    "    on: {enter: [start_agent], turn_end: [use_outcome]}", "    outcomes:", "      done: drafting",
    "  - id: drafting", "    name: Drafting", "    category: active", "    max_items: 1",
    "  - id: sent", "    name: Sent", "    category: done", "",
  ].join("\n") });
  await post("/api/orgs/default/goals", { name: "Front-end design for the spring release", about: "One design system across every page" });
  await post("/api/budgets", { id: "each-item", scope: "item", measure: "turns", limit: "5", period: "day" });
  await post("/api/mcp", { id: "docs", command: "/bin/cat", args: ["--a-long-argument-that-goes-on", "and-on"] });
  // Offering an account and adding a tool change what "Before you start" says: it is read again.
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  const done = await post("/api/tasks", { project_id: w.project.id, title: "Write the spring letter to the neighbours about the garden and the fence", prompt: "md I drafted **three** paragraphs." });
  await post(`/api/tasks/${done.id}/start`);
  const busy = await post("/api/tasks", { project_id: w.project.id, title: "Keep the agent busy for a while", prompt: "sleep 600" });
  await post(`/api/tasks/${busy.id}/start`);
  for (let i = 0; i < 200; i++) { const v = await get(`/api/tasks/${done.id}`); if (v.turns?.length && v.turns[0].state !== "running") break; await sleep(100); }
  // A full step of a workflow, and an item that waits for room in it behind another.
  const letter = async (title, more) => (await post("/api/tasks", { project_id: w.project.id, title, prompt: "outcome done", workflow: "letters", ...more })).id;
  await letter("The letter that is being written", { step: "drafting" });
  const held = [];
  for (const title of ["The letter about the fence", "The long letter to everybody in the street about the summer party"]) {
    held.push(await letter(title));
    for (let i = 0; i < 200 && !(await get(`/api/tasks/${held.at(-1)}`)).task.line; i++) await sleep(100);
  }
  if (!(await get(`/api/tasks/${held[1]}`)).task.line) throw new Error("no item waits for room");

  // A team chat with a message and its answers, to open beside the task.
  const agents = (await get("/api/orgs/default/agents")).agents.map((a) => a.id);
  const room = BESIDE ? (await post("/api/rooms", { org: "default", agents, name: "The letter to the neighbours about the garden" })).room.id : 0;
  if (room) {
    await post(`/api/rooms/${room}/say`, { text: "What should the letter say first?" });
    for (let i = 0; i < 300; i++) { const v = await get(`/api/rooms/${room}`); if (v.answering === null && !v.next.length && v.lines.length > 1) break; await sleep(100); }
    await b.reload(); // The page read the list of team chats before this one was made.
  }

  // ------------------------------------------------------------------------------------------- every place
  const [onlyViews, onlyWidths] = (process.env.LAYOUT_ONLY ?? "").split(" ").map((x) => (x ? x.split(",") : null));
  // Beside a task: every place but the organizations' page, which never stands there, an open team chat, a workflow's
  // picture and a task.
  const places = (BESIDE ? [...VIEWS.filter((v) => v !== "orgs" && v !== "project"), `project/${w.project.id}`, `team/${room}`, "workflows/default/letters", `task-${busy.id}`]
    : [...VIEWS, `task-${done.id}`, "board?workflow=letters", `task-${held[1]}`])
    .filter((v) => !onlyViews || onlyViews.includes(v.replace(/[-/]\d+$|\?.*$/, "")));
  const sizes = (BESIDE ? BESIDE_SIZES : SIZES).filter(([width]) => !onlyWidths || onlyWidths.includes(String(width)))
    .filter(([width]) => PART === "" || (BESIDE ? (width > 1280) === (PART === "beside-wide") : partOf(width) === PART));
  const found = new Map();
  for (const [width, height, what, side, own] of sizes) {
    await b.viewport(width, height, width < 641);
    if (BESIDE) {
      await b.evaluate(`localStorage.setItem("workroom.beside", ${q(String(own || ""))})`);
      await b.goto(`${w.url}#task-${done.id}`); await b.wait(`#t-key[data-id="${done.id}"]`, 20000);
    }
    if (side === "closed") { await toggleSide(); await b.until("document.querySelector('[data-slot=sidebar][data-state]')?.dataset.state === 'collapsed'", "the left column to close"); }
    for (const view of places) {
      const where = BESIDE ? `task-${done.id}?beside=${view}` : view;
      await b.evaluate(`location.hash = ${q(where)}`);
      // The page beside may put its own place in the address (an organization's name).
      await b.until(BESIDE ? `location.hash.startsWith(${q(`#${where}`)}) && !!document.querySelector("#beside-main > *")` : `location.hash === '#${view}'`, view);
      // Settled twice: what the first settling set off (a list's rows asked for once the view is there) settles too.
      await b.settle(); await b.settle();
      // The whole of the scrolling part, a window's height at a time.
      const problems = new Set();
      // A workflow's picture lies under its own buttons and arrows, which is meant: of it is asked that it has its height
      // and holds every step, or, where that would make the words too small to read (Fit in pages/workflows/Graph.tsx),
      // the first one. The rest of its page is looked at as any other.
      if (view.startsWith("workflows/")) {
        const held = `(() => { const g = document.querySelector("#beside-main #wf-graph"), r = g?.getBoundingClientRect(); const boxes = [...(g?.querySelectorAll(".react-flow__node") ?? [])].map((n) => n.getBoundingClientRect());
          return !!r && r.height >= 300 && boxes.length >= 3 && (r.width < 480 ? boxes.slice(0, 1) : boxes).every((x) => x.left >= r.left - 1 && x.right <= r.right + 1 && x.top >= r.top - 1 && x.bottom <= r.bottom + 1); })()`;
        await b.until(held, "every step in the workflow's picture", 5000).catch(() => problems.add("the workflow's picture does not hold its steps"));
        await b.evaluate(`document.querySelector("#beside-main #wf-graph").inert = true`);
      }
      const scroller = `(document.querySelector('${BESIDE ? "#beside-main" : "#main"}') ?? document.scrollingElement)`;
      const steps = await b.evaluate(`Math.min(12, Math.ceil(${scroller}.scrollHeight / Math.max(1, ${scroller}.clientHeight)))`);
      for (let s = 0; s < steps; s++) {
        await b.evaluate(`${scroller}.scrollTop = ${s} * ${scroller}.clientHeight`);
        await frames();
        for (const p of await b.evaluate(OVERLAPS)) problems.add(p);
      }
      await b.evaluate(`${scroller}.scrollTop = 0`); await b.settle();
      if (BESIDE) for (const p of await b.evaluate(`(${besideAsks})(${view.startsWith("team/")})`)) problems.add(p);
      if (!(await b.evaluate(FITS))) problems.add("the page is wider than the window");
      if (problems.size) found.set(`${view} at ${width} px (${what})`, [...problems]);
      await w.shot(`${width}${side ? `-${side}` : ""}${own ? `-${own}` : ""}-${view.replace(/\//g, "-")}.png`);
    }
    if (side === "closed") await toggleSide();
  }
  for (const [where, problems] of found) ok(false, `nothing overlaps on ${where}`, problems.slice(0, 8).join(" | ") + (problems.length > 8 ? ` | and ${problems.length - 8} more` : ""));
  ok(found.size === 0, `nothing overlaps or runs off the side on ${places.length} places at ${sizes.length} sizes, ${Math.min(...sizes.map((x) => x[0]))} to ${Math.max(...sizes.map((x) => x[0]))} px wide`);
} catch (e) { await w.done(e); }
await w.done();
