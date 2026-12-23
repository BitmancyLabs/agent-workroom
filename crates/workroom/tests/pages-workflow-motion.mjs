// seconds: 50
// What moves in a workflow's graph: the arrows of a box while a person drags it, by mouse and with a finger, stay at
// their places on the box and glide to a new way; and work goes along the arrows: an item as it moves from step to step,
// the arrow by which one that is being worked on came, and the arrows of a box pointed at. Nothing moves by itself for a
// person who asked for less motion.
//   node pages-workflow-motion.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, sleep, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-workflow-motion");
const { b, ok, get, post } = w;
const pid = w.project.id;
const node = (id) => `.react-flow__node[data-id="${id}"]`;
const step = (id, name, category, outcomes = {}, more = []) => [`  - id: ${id}`, `    name: ${name}`, `    category: ${category}`, ...more,
  ...(Object.keys(outcomes).length ? ["    outcomes:", ...Object.entries(outcomes).map(([k, v]) => `      ${k}: ${v}`)] : [])];
// The writing step works for a while by itself (a command), so an item in it is one that is being worked on.
const text = (id) => ["schema: 1", `id: ${id}`, "name: Relay", "start: todo", "steps:",
  ...step("todo", "To do", "backlog", { start: "write", drop: "dropped" }),
  ...step("write", "Writing", "active", { ok: "look", failed: "todo" }, ["    on:", "      enter:", '        - run_command: { run: ["sleep", "5"] }', "        - use_outcome"]),
  ...step("look", "Looking", "waiting", { fine: "finished", again: "write" }),
  ...step("finished", "Finished", "done"), ...step("dropped", "Dropped", "stopped")].join("\n") + "\n";
const places = { todo: { x: 0, y: 0 }, write: { x: 330, y: 240 }, look: { x: 0, y: 520 }, finished: { x: 0, y: 760 }, dropped: { x: -340, y: 300 } };

// Records, for each frame of the screen, where a box, its arrows' ends and all words are, until the box is let go.
const watch = (box) => b.evaluate(`(() => {
  window.frames = []; window.watched = false;
  window.addEventListener("mouseup", () => { window.watched = true; }, { capture: true, once: true });
  const at = (p, l) => { const q = p.getPointAtLength(l).matrixTransform(p.getScreenCTM()); return [q.x, q.y]; };
  const f = () => {
    // Not the frame after the box was let go: by then all its arrows are on their glide to their best way.
    if (window.watched) return;
    const r = document.querySelector('.react-flow__node[data-id="${box}"]').getBoundingClientRect(), ends = {}, words = {}, ways = {};
    for (const e of document.querySelectorAll("#wf-graph .react-flow__edge")) {
      const p = e.querySelector(".react-flow__edge-path"), id = e.dataset.id, said = e.getAttribute("aria-label");
      ways[id] = p.getAttribute("d");
      if (id.startsWith("${box}-")) ends[id + " out"] = at(p, 0);
      if (said.endsWith("to " + document.querySelector('[data-step="${box}"] span.truncate').textContent)) ends[id + " in"] = at(p, p.getTotalLength());
    }
    for (const g of document.querySelectorAll("#wf-graph .wf-word")) { const q = g.getBoundingClientRect(); words[g.dataset.arrow] = [q.x, q.y]; }
    window.frames.push({ x: r.x, y: r.y, ends, words, ways });
    requestAnimationFrame(f);
  };
  requestAnimationFrame(f);
})()`);
const watched = async () => { await b.evaluate("window.watched = true"); return b.evaluate("window.frames"); };
// From one frame to the next: the most an arrow's end moved beside its box, the most a word moved further than the box
// did, and in how many frames the box moved. Few on a slow machine; laid anew at each move, ends leap 40 and words 100.
const beside = (frames) => {
  let end = 0, word = 0, moved = 0;
  for (let i = 1; i < frames.length; i++) {
    const [p, q] = [frames[i - 1], frames[i]], [dx, dy] = [q.x - p.x, q.y - p.y];
    if (dx || dy) moved++;
    for (const k of Object.keys(q.ends)) if (p.ends[k]) end = Math.max(end, Math.hypot(q.ends[k][0] - p.ends[k][0] - dx, q.ends[k][1] - p.ends[k][1] - dy));
    for (const k of Object.keys(q.words)) if (p.words[k]) word = Math.max(word, Math.hypot(q.words[k][0] - p.words[k][0], q.words[k][1] - p.words[k][1]) - Math.hypot(dx, dy));
  }
  return { end: +end.toFixed(2), word: +word.toFixed(2), moved, ends: Object.keys(frames[0]?.ends ?? {}).length };
};
// Whether a path has a piece that is neither level nor upright, but for its rounded corners.
const leans = (d) => {
  const q = d.replace(/Q[^ ]+ /g, "L").slice(1).split("L").map((x) => x.split(",").map(Number));
  return q.some(([x, y], i) => i && Math.abs(x - q[i - 1][0]) > 0.01 && Math.abs(y - q[i - 1][1]) > 0.01 && Math.hypot(x - q[i - 1][0], y - q[i - 1][1]) > 13);
};
const aslant = async () => (await b.evaluate(`[...document.querySelectorAll("#wf-graph .react-flow__edge-path")].map((p) => p.getAttribute("d"))`)).filter(leans).length;
// The dots that go along the arrows now, and which arrow each is on.
const dots = () => b.evaluate(`(() => {
  const of = Object.fromEntries([...document.querySelectorAll("#wf-graph .react-flow__edge")].map((e) => [e.querySelector(".react-flow__edge-path").getAttribute("d").replace(/[ ,]/g, ""), e.dataset.id]));
  return [...document.querySelectorAll("#wf-graph .wf-dot")].filter((d) => d.getClientRects().length).map((d) => ({ item: d.classList.contains("wf-dot-item"), on: of[d.style.offsetPath.replace(/^path\\("|"\\)$|[ ,]/g, "")] ?? null }));
})()`);

try {
  await post("/api/orgs/default/workflows", { text: text("relay") });
  await post("/api/orgs/default/workflows/relay/layout", { positions: places });
  const open = async () => {
    await b.goto(`${w.url}#workflows/default/relay`);
    await b.until("document.querySelectorAll('#wf-graph .wf-word').length >= 6", "the graph", 20000);
    await sleep(400);
  };

  // A box dragged in a zoomed picture, by small and uneven moves, as a hand makes them.
  await open();
  await b.evaluate("document.querySelector('.react-flow__controls-zoomout').click()");
  await sleep(300);
  await watch("write");
  await b.drag(node("write"), { dx: 61, dy: 23 }, 40);
  const mouse = beside(await watched());
  ok(mouse.moved >= 8 && mouse.ends >= 4 && mouse.end < 1.5 && mouse.word < 20, "while a box is dragged with the mouse, its arrows stay at their places on it and no word leaps", JSON.stringify(mouse));
  await sleep(500);
  ok((await aslant()) === 0, "let go, every arrow comes to rest at right angles", String(await aslant()));

  // Carried far over the others, an arrow has to take another way: it glides there.
  await watch("write");
  await b.drag(node("write"), { dx: -420, dy: 130 }, 60);
  const carried = await watched(), far = beside(carried);
  // On its way between two shapes an arrow runs aslant.
  const between = carried.filter((f) => Object.values(f.ways).some(leans)).length;
  ok(far.moved >= 8 && between >= 2, "carried far, an arrow glides to a new way and does not leap there", JSON.stringify({ ...far, between }));
  await sleep(500);
  ok((await aslant()) === 0, "and comes to rest at right angles", String(await aslant()));
  await post("/api/orgs/default/workflows/relay/layout", { positions: places });

  // Flicked about and then held still, not let go: soon none of its arrows runs through a box. (The others wait until it is let go.)
  await open();
  const crossed = () => b.evaluate(`(() => {
    const boxes = [...document.querySelectorAll("#wf-graph .react-flow__node")].map((n) => n.getBoundingClientRect());
    return [...document.querySelectorAll('#wf-graph .react-flow__edge[data-id^="look-"], #wf-graph .react-flow__edge[data-id="write-outcome-ok-3"]')].filter((e) => {
      const p = e.querySelector(".react-flow__edge-path"), m = p.getScreenCTM(), long = p.getTotalLength();
      for (let l = 0; l <= long; l += 4) { const q = p.getPointAtLength(l).matrixTransform(m); if (boxes.some((r) => q.x > r.x + 4 && q.x < r.right - 4 && q.y > r.y + 4 && q.y < r.bottom - 4)) return true; }
      return false;
    }).map((e) => e.dataset.id);
  })()`);
  const grip = await b.evaluate(`(() => { const r = document.querySelector('${node("look")}').getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; })()`);
  const size = await b.evaluate("document.querySelector('#wf-graph .react-flow__viewport').getBoundingClientRect().width / document.querySelector('#wf-graph .react-flow__viewport').offsetWidth");
  const mouseAt = (type, dx, dy) => b.send("Input.dispatchMouseEvent", { type, x: grip.x + dx * size, y: grip.y + dy * size, button: "left", buttons: type === "mouseReleased" ? 0 : 1, clickCount: 1 });
  const passing = [], resting = [];
  await mouseAt("mousePressed", 0, 0);
  for (const [dx, dy] of [[300, -60], [345, -10], [330, -20], [-20, -330], [20, -350], [-330, 40], [-320, -20], [340, 30], [0, 60]]) {
    await mouseAt("mouseMoved", dx, dy);
    await sleep(40);
    passing.push(...await crossed());
    await sleep(400);
    for (let i = 0; i < 25 && (await crossed()).length; i++) await sleep(100);
    resting.push(...(await crossed()).map((id) => `${dx},${dy} ${id}`));
  }
  await mouseAt("mouseReleased", 0, 60);
  ok(resting.length === 0, "while a dragged box is held still none of its arrows stays drawn through a box", JSON.stringify({ passing, resting }));
  await sleep(400);
  await post("/api/orgs/default/workflows/relay/layout", { positions: places });

  // With a finger, on a phone, all boxes in view and small: the finger moves the box and draws no arrow from its dots.
  await b.viewport(412, 915);
  await b.send("Emulation.setTouchEmulationEnabled", { enabled: true });
  await b.goto(`${w.url}#workflows`);
  await b.reload();
  await open();
  await b.evaluate("document.querySelector('.react-flow__controls-fitview').click()");
  await sleep(400);
  const at = await b.evaluate(`(() => { const r = document.querySelector('${node("write")}').getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; })()`);
  await watch("write");
  await b.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [at] });
  for (let i = 1; i <= 40; i++) { await b.send("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: [{ x: at.x - i * 0.7, y: at.y + Math.sin(i / 8) * 12 }] }); await sleep(16); }
  const held = await watched();
  await b.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  const finger = beside(held);
  ok(finger.moved >= 8 && finger.end < 1.5 && finger.word < 20, "with a finger on a phone the arrows move with the box as smoothly", JSON.stringify(finger));
  await sleep(700);
  const kept = (await get("/api/orgs/default/workflows/relay")).layout.positions.write;
  ok(kept.x < places.write.x - 20 && await b.evaluate("document.querySelectorAll('#wf-graph .react-flow__edge').length === 6 && !document.querySelector('[data-panel=step]')"),
    "and the box stays where the finger left it, with no arrow drawn and no step opened", JSON.stringify(kept));
  await b.send("Emulation.setTouchEmulationEnabled", { enabled: false });
  await b.viewport();
  await post("/api/orgs/default/workflows/relay/layout", { positions: places });

  // An item goes its way while the graph is looked at.
  const make = async (title, org) => (await post("/api/tasks", { project_id: pid, title, prompt: "say hi", workflow: "relay", ...(org ? { org } : {}) })).id;
  const item = await make("Write the letter");
  const other = await make("Another letter");
  await b.goto(`${w.url}#workflows`);
  await b.reload();
  await open();
  await b.point(5, 5);
  const here = (id) => b.evaluate(`document.querySelector('[data-step="${id}"] .wf-here')?.title ?? ""`);
  await b.until(`document.querySelector('[data-step="todo"] .wf-here')`, "the number of items at a step").catch(() => {});
  ok((await here("todo")) === "2 items here" && (await here("write")) === "", "a step says how many items are in it", `${await here("todo")} / ${await here("write")}`);
  ok((await dots()).length === 0, "a workflow in which nothing is worked on keeps still", JSON.stringify(await dots()));
  // Every dot that shows an item, as it comes.
  await b.evaluate(`(() => { window.went = []; new MutationObserver((l) => { for (const m of l) for (const n of m.addedNodes) if (n.classList?.contains("wf-dot-item")) window.went.push(n.style.offsetPath); }).observe(document.body, { childList: true, subtree: true }); })()`);
  const wayOf = (id) => b.evaluate(`document.querySelector('#wf-graph .react-flow__edge[data-id^="${id}"] .react-flow__edge-path').getAttribute("d").replace(/[ ,]/g, "")`);
  const went = async () => (await b.evaluate("window.went")).map((p) => p.replace(/^path\("|"\)$|[ ,]/g, ""));
  await post(`/api/tasks/${item}/outcome`, { word: "start" });
  await b.until("window.went.length > 0", "the item on its way", 5000).catch(() => {});
  ok((await went())[0] === (await wayOf("todo-outcome-start")), "an item that goes on to the next step is shown going along the arrow of its word", String(await went()));
  await b.until("[...document.querySelectorAll('#wf-graph .wf-dot')].some((d) => !d.classList.contains('wf-dot-item'))", "the dot on the way it came", 4000).catch(() => {});
  const now = await dots();
  ok(now.length === 1 && !now[0].item && now[0].on?.startsWith("todo-outcome-start") && (await here("write")) === "1 item here, being worked on"
    && await b.evaluate("document.querySelectorAll('#wf-graph .wf-taken').length === 1"), "while it is worked on, the arrow it came by stands out with a dot going along it", JSON.stringify([now, await here("write")]));
  const spot = () => b.evaluate("(() => { const r = document.querySelector('#wf-graph .wf-dot').getBoundingClientRect(); return [r.x, r.y]; })()");
  const one = await spot(); await sleep(250); const two = await spot();
  ok(Math.hypot(one[0] - two[0], one[1] - two[1]) > 3, "the dot moves", JSON.stringify([one, two]));
  await w.shot?.("workflow-under-way.png");
  await waitFor(async () => (await get(`/api/tasks/${item}`)).task.step === "look", "the step's command to end", 30000);
  await b.until("window.went.length > 1", "the item on its way again", 5000).catch(() => {});
  ok((await went())[1] === (await wayOf("write-outcome-ok")), "the workflow's own move is shown too", String(await went()));
  await b.until("!document.querySelector('#wf-graph .wf-dot') && !document.querySelector('#wf-graph .wf-taken')", "all to be still again", 8000).catch(() => {});
  ok((await dots()).length === 0 && (await b.evaluate("document.querySelectorAll('#wf-graph .wf-taken').length")) === 0 && (await here("look")) === "1 item here", "once it waits for the person, all is still", JSON.stringify([await dots(), await here("look")]));

  // Pointing at a box shows which way its arrows lead.
  await b.pointAt(node("look"));
  await b.until("document.querySelectorAll('#wf-graph .wf-dot').length === 3", "a dot on each of the box's arrows", 4000).catch(() => {});
  const led = await dots();
  ok(led.length === 3 && led.every((d) => !d.item && /^(look-|write-outcome-ok)/.test(d.on ?? "")), "pointing at a box sends a dot along each arrow of it, the way it leads", JSON.stringify(led));

  // Another organization's items on a workflow of the same name are none of this one's.
  const org = (await post("/api/orgs", { name: "Elsewhere" })).org?.id ?? "elsewhere";
  await post(`/api/orgs/${org}/workflows`, { text: text("relay") });
  const theirs = await get(`/api/orgs/${org}/workflows/relay/items`), ours = await get("/api/orgs/default/workflows/relay/items");
  ok(theirs.items.length === 0 && ours.items.length === 2 && ours.items.find((i) => i.id === item).moves.map((m) => m.word).join() === "start,ok",
    "an organization is told of its own items only, with the last moves of each", JSON.stringify([theirs, ours]));

  // A project put in another organization takes its items out of this one's answer, and the other one, whose workflow they don't go by, is not told of them.
  await post(`/api/projects/${pid}/settings`, { key: "org", value: org });
  const left = [(await get("/api/orgs/default/workflows/relay/items")).items, (await get(`/api/orgs/${org}/workflows/relay/items`)).items];
  await post(`/api/projects/${pid}/settings`, { key: "org", value: "default" });
  ok(left.every((l) => l.length === 0) && (await get("/api/orgs/default/workflows/relay/items")).items.length === 2,
    "a project moved to another organization takes its items out of this one's answer", JSON.stringify(left));

  // For a person who asked their device for less motion nothing goes along the arrows, and an arrow is at its new way at once.
  await b.media([{ name: "prefers-reduced-motion", value: "reduce" }]);
  await b.point(5, 5);
  await b.pointAt(node("look"));
  await b.until("!!document.querySelector('#wf-graph .wf-lit')", "the box's arrows to stand out").catch(() => {});
  ok((await dots()).length === 0 && await b.evaluate("document.querySelectorAll('#wf-graph .wf-lit').length > 0"), "with less motion asked for, the arrows of a box pointed at stand out and nothing moves", JSON.stringify(await dots()));
  await b.evaluate("window.went = []");
  await post(`/api/tasks/${item}/outcome`, { word: "again" });
  await b.until(`(document.querySelector('[data-step="write"] .wf-here')?.title ?? "").includes("worked on")`, "the item in its step", 5000).catch(() => {});
  ok((await b.evaluate("window.went.length")) === 0 && (await dots()).length === 0 && (await b.evaluate("document.querySelectorAll('#wf-graph .wf-taken').length")) === 1,
    "and where an item is worked on is said by its step and its arrow, standing still", JSON.stringify([await b.evaluate("window.went.length"), await dots()]));
  await sleep(300);
  await watch("todo");
  await b.drag(node("todo"), { dx: 120, dy: 420 }, 40);
  const plain = await watched(), aside = plain.filter((f) => Object.values(f.ways).some(leans)).length;
  ok(beside(plain).moved >= 8 && aside === 0, "and an arrow of a dragged box is at its new way at once, with no glide", JSON.stringify({ ...beside(plain), aside }));
  await post("/api/orgs/default/workflows/relay/layout", { positions: places });
  await b.media();

  // Away from the graph for a while: what went on meanwhile is not played when the person is back, and what comes then is.
  await waitFor(async () => (await get(`/api/tasks/${item}`)).task.step === "look", "the step's command to end once more", 30000);
  await b.goto(`${w.url}#board`);
  await b.until("!document.querySelector('#wf-graph')", "another page");
  await post(`/api/tasks/${other}/outcome`, { word: "drop" });
  await b.evaluate("window.went = []");
  await open();
  await b.until(`!document.querySelector('[data-step="todo"] .wf-here')`, "the item gone from its step", 5000).catch(() => {});
  await sleep(500);
  ok((await went()).length === 0 && (await here("todo")) === "" && (await here("look")) === "1 item here", "back at the graph, the items are where they are now and their earlier ways are not played",
    JSON.stringify([await went(), await here("todo"), await here("look")]));
  await post(`/api/tasks/${item}/outcome`, { word: "fine" });
  await b.until("window.went.length > 0", "the item on its way to the end", 5000).catch(() => {});
  ok((await went()).join() === (await wayOf("look-outcome-fine")) && (await here("finished")) === "", "an item's way into a last step is shown, and a last step counts none", JSON.stringify([await went(), await here("finished")]));
  // Asked for less motion while it is on its way: it goes, and does not come back when the person changes their mind.
  await b.media([{ name: "prefers-reduced-motion", value: "reduce" }]);
  await b.until("matchMedia('(prefers-reduced-motion: reduce)').matches && !document.querySelector('#wf-graph .wf-dot-item')", "the dot to go", 5000).catch(() => {});
  await b.media();
  await sleep(100);
  ok((await dots()).every((d) => !d.item), "a dot on its way ends when less motion is asked for", JSON.stringify(await dots()));
} catch (e) { await w.done(e); }
await w.done();
