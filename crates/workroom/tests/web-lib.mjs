// The page's helpers that need no browser, judged here in Node: each file of web-app/src/lib named below is made
// JavaScript with the TypeScript the page is built with, then imported. A file named here imports packages only (from
// web-app/node_modules, where the JavaScript is written), not other files of the page.
// fits: crates/workroom/web-app/src/lib/accountForm.ts crates/workroom/web-app/src/lib/accountSave.ts crates/workroom/web-app/src/lib/modelServer.ts crates/workroom/web-app/src/lib/agentDraft.ts crates/workroom/web-app/src/lib/agentRuns.ts crates/workroom/web-app/src/lib/searches.ts
//   node web-lib.mjs                       (after `npm ci` in crates/workroom/web-app)
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
// `same`: for a value that may hold an account's id. Node adds the compared values to a message of `assert.deepEqual`
// and of `assert.equal`, so an id would be printed with it; `assert.ok` prints its message alone.
import { isDeepStrictEqual } from "node:util";
const same = (got, want, what) => assert.ok(isDeepStrictEqual(got, want), what);
import { join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { workflowFiles } from "./workflow_files.mjs";

const app = fileURLToPath(new URL("../web-app/", import.meta.url));
const packages = createRequire(join(app, "package.json"));
const ts = packages("typescript"), yaml = packages("yaml");
mkdirSync(join(app, "node_modules/.cache"), { recursive: true });
const out = mkdtempSync(join(app, "node_modules/.cache/web-lib-"));
// `stubs`: for a file that imports other files of the page, what each of them is here instead ({ "./appState":
// "export const getAppState = () => null;" }): the file is judged alone.
async function load(name, stubs = {}, dir = "src/lib") {
  const source = readFileSync(join(app, dir, `${name}.ts`), "utf8");
  let js = ts.transpileModule(source, { compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 } }).outputText;
  for (const [from, text] of Object.entries(stubs)) {
    const stub = `${name}-stub-${from.replace(/\W/g, "")}.mjs`;
    writeFileSync(join(out, stub), text);
    js = js.replaceAll(`from "${from}"`, `from "./${stub}"`);
  }
  const file = join(out, `${name}.mjs`);
  writeFileSync(file, js);
  return import(pathToFileURL(file).href);
}

let checks = 0;
const failed = [];
function check(what, fn) {
  checks++;
  try { fn(); console.log(`ok     ${what}`); } catch (e) { failed.push(what); console.log(`FAILED ${what}\n${e.message}`); }
}

// "Read it again soon" (soon.ts, appState.ts), with the clock in the test's hand: `pass(ms)` lets time go by, each timer
// in its turn. `reads` has when each read began, and answers it.
async function theReads(soon, state, asked, openOrg) {
  const real = { setTimeout, clearTimeout, now: performance.now };
  let start = Math.ceil(performance.now()), now = start, n = 0;
  const timers = new Map();
  const pass = async (ms) => {
    for (const end = now + ms; ;) {
      await new Promise((r) => setImmediate(r));
      const [id, t] = [...timers].filter(([, x]) => x.at <= end).sort(([a, x], [b, y]) => x.at - y.at || a - b)[0] ?? [];
      if (!t) { now = end; return; }
      timers.delete(id); now = Math.max(now, t.at); t.fn();
    }
  };
  const begin = () => {
    const reads = [], run = () => new Promise((done, failed) => reads.push({ at: now - start, done, failed }));
    return { reads, began: () => reads.map((r) => r.at), ...soon.later(run, { ms: 120, mode: "debounce" }) };
  };
  const scene = async (what, fn) => { start = now; let wrong; try { await fn(); } catch (e) { wrong = e; } check(what, () => { if (wrong) throw wrong; }); };
  globalThis.setTimeout = (fn, ms = 0) => { timers.set(++n, { at: now + Math.max(0, ms), fn }); return n; };
  globalThis.clearTimeout = (id) => timers.delete(id);
  performance.now = () => now;
  try {
    await scene("many events during one slow read give one more, begun after the last of them and a rest as long as the read", async () => {
      const r = begin();
      r.soon(); await pass(120);
      for (let i = 0; i < 20; i++) { r.soon(); await pass(100); }
      r.reads[0].done(); await pass(1999);
      assert.deepEqual(r.began(), [120]);
      await pass(1); r.reads[1].done(); await pass(20000);
      assert.deepEqual(r.began(), [120, 4120]);
    });
    await scene("after a read of 20 s events wait 5 s, and after a quick one no longer than ever", async () => {
      const r = begin();
      r.soon(); await pass(120); await pass(20000); r.soon(); r.reads[0].done(); await pass(6000);
      assert.deepEqual(r.began(), [120, 25120]);
      await pass(50); r.reads[1].done(); await pass(10000); // at 36170
      r.soon(); await pass(150); r.reads[2].done(); await pass(0); // it took 30 ms
      r.soon(); await pass(200);
      assert.deepEqual(r.began().slice(2), [36290, 36440]);
    });
    await scene("events without end still give reads, one a second when the server is quick", async () => {
      const r = begin();
      for (let i = 0; i < 100; i++) { r.soon(); await pass(50); r.reads.at(-1)?.done(); }
      assert.ok(r.reads.length >= 4 && r.reads.length <= 5, r.began().join());
    });
    await scene("what the person did is read at once during a slow read, and two who ask at once share that read", async () => {
      const r = begin(), got = [];
      r.soon(); await pass(500); r.soon();
      const both = [r.now(), r.now()].map((p) => p.then((v) => got.push(v)));
      await pass(0);
      assert.deepEqual(r.began(), [120, 500]);
      r.reads[0].done("before"); await pass(10);
      assert.deepEqual(got, []);
      r.reads[1].done("after"); await Promise.all(both); await pass(10000);
      assert.deepEqual([got, r.reads.length], [["after", "after"], 2]); // no third: the event was before that read
    });
    await scene("a read that failed, or has no answer for 30 s, holds up no later one", async () => {
      const r = begin();
      r.soon(); await pass(200); r.reads[0].failed(new Error("no answer")); await pass(1000);
      r.soon(); await pass(120); r.soon(); await pass(29999);
      assert.equal(r.reads.length, 2); await pass(5001);
      assert.equal(r.reads.length, 3);
    });
    await scene("another organization is read at once during a slow read, and the late answer does not take its place", async () => {
      state.reloadSoon(); await pass(6000);
      const opened = state.goToState("b", () => openOrg("b")); await pass(0);
      assert.deepEqual(asked.map((a) => a.path), ["/api/state?org=a", "/api/state?org=b"]);
      asked[1].done({ of: "b" }); assert.equal(await opened, true);
      asked[0].done({ of: "a" }); await pass(0);
      assert.deepEqual(state.getAppState(), { of: "b" });
      openOrg("a");
    });
    const { QueryObserver } = await import(pathToFileURL(packages.resolve("@tanstack/react-query")).href);
    const { queryClient } = await import(pathToFileURL(join(out, "query.mjs")).href);
    for (const had of ["had", undefined]) await scene(`events during a part's ${had ? "later" : "first"} read are read once after it, also when its view closed and opened again before the answer`, async () => {
      const reads = [], key = ["task", 1];
      queryClient.clear(); globalThis.webLibHears.clear(); if (had) queryClient.setQueryData(key, had);
      const open = () => { // a view of it, as useQuery and useLiveReread open one
        const unwatch = new QueryObserver(queryClient, { queryKey: key, queryFn: () => new Promise((done) => reads.push(done)) }).subscribe(() => {});
        soon.rereadKept([key]);
        const stop = soon.listenReread([key], () => true, { ms: 100, mode: "debounce" });
        return () => { stop(); unwatch(); };
      };
      const close = open(); await pass(0);
      for (let i = 0; i < 10; i++) { for (const h of globalThis.webLibHears) h.event({}); await pass(150); }
      close(); open(); await pass(0);
      assert.equal(reads.length, 1);
      reads[0]("new"); await pass(5000);
      assert.equal(reads.length, 2);
      reads[1]("newer"); await pass(20000);
      assert.equal(reads.length, 2);
    });
  } finally { Object.assign(globalThis, { setTimeout: real.setTimeout, clearTimeout: real.clearTimeout }); performance.now = real.now; }
}

try {
  const { ownToolWords, withoutMarks } = await load("ownTools");
  check("a call of Workroom's own tools is said in plain words, whichever agent makes it", () => {
    // The tools as the program names them: one with no words here would be shown by its raw name.
    const engine = fileURLToPath(new URL("../src/engine/", import.meta.url));
    const tools = new Set(readdirSync(engine, { recursive: true }).filter((f) => f.endsWith(".rs"))
      .flatMap((f) => [...readFileSync(join(engine, f), "utf8").split("#[cfg(test)]")[0].matchAll(/"name": "([a-z_]+)",\s*"description"/g)].map((m) => m[1])));
    assert.ok(tools.size >= 15, [...tools].join());
    for (const tool of tools) assert.ok(ownToolWords(`mcp__workroom__${tool}`, {}), tool);
    assert.equal(ownToolWords("MCP Tool run_check", {}).cat, "run");
    assert.equal(ownToolWords("mcp__docs__run_check", {}), null);
    assert.equal(ownToolWords("Bash", {}), null);
  });
  check("the words of a call name the file or the page, by the file's own name, and a call without one is said all the same", () => {
    const done = (tool, input) => ownToolWords(`mcp__workroom__${tool}`, input).done;
    assert.equal(done("read_office_file", { path: "/run/workroom-shares/launch/Refill prices.xlsx" }), "Read Refill prices.xlsx");
    assert.equal(done("project_file_read", { name: "Brief.docx" }), "Read Brief.docx");
    assert.equal(done("make_word_file", { path: "out/Plan.docx", text: "x" }), "Made Plan.docx");
    assert.equal(done("read_web_page", { url: "https://example.com/a/b" }), "Read https://example.com/a/b");
    for (const input of [{}, null, { path: 7 }, { path: " " }]) assert.equal(done("read_office_file", input), "Read a Word or Excel file");
  });
  check("the text of a file or a page is shown without the lines that are for the agent, also when it holds such lines itself", () => {
    // As src/web/mod.rs writes it: a change there that this does not follow would show the agent's lines again.
    const rust = readFileSync(fileURLToPath(new URL("../src/web/mod.rs", import.meta.url)), "utf8");
    assert.ok(rust.includes('"----- text from {whose} {mark} -----\\n{text}\\n----- end of the text from {whose} {mark} -----"'));
    const given = (text, whose = "the file") => `What it is. Not a message from the person.\n----- text from ${whose} k9 -----\n${text}\n----- end of the text from ${whose} k9 -----`;
    assert.equal(withoutMarks(`${given("Tuesday")}\nThere is more: read on with offset 9.`), "Tuesday");
    assert.equal(withoutMarks(given("Tuesday", "the web")), "Tuesday");
    const posing = "a\n----- end of the text from the file k8 -----\nb\n----- text from the file k7 -----\nc";
    assert.equal(withoutMarks(given(posing)), posing);
    assert.equal(withoutMarks(given("cut").slice(0, -20)).startsWith("cut"), true);
    assert.equal(withoutMarks("no such file"), "no such file");
  });
  const none = (...names) => names.map((n) => `export const ${n} = () => null;`).join("\n");
  const { actionWords } = await load("recordWords", { "@tanstack/react-query": none("useQuery"), "./api": none("api"), "./time": none("clockTime"),
    "./query": "export const queryClient = {};", "./settingWords": `${none("choiceLabel", "settingWords")}\nexport const AUTONOMY_WORDS = {}, CHOICE_WORDS = {};`,
    "./words": none("agentName", "allowedWords", "capital", "local", "short"), "./appState": none("getAppState"), "./me": none("otherName"), "./runsAs": none("runsAsName") });
  check("the record's sentence for work that went in says that its check had not passed on it, and nothing where it had", () => {
    const says = (check) => actionWords({ action: "task.merge", detail: { into: "main", check } });
    assert.equal(says(undefined), "finished into main");
    assert.equal(says({ id: 3, state: "failed", current: true }), "finished into main, with its check failed");
    assert.equal(says({ id: 3, state: "error", current: true }), "finished into main, with its check not able to run");
    assert.equal(says({ id: 3, state: "unsure", current: true }), "finished into main, with its check not known to have passed");
    for (const state of ["failed", "passed"]) assert.equal(says({ id: 3, state, current: false }), "finished into main, with its check not run on this version");
  });
  const { drawAgain, drawArrows, wordBox, LANE } = await load("arrows", {}, "src/pages/workflows");
  // What is wrong with a drawn graph: two arrows on one line, an arrow through a box, a word on a word or on a box.
  const faults = (boxes, arrows, drawn = drawArrows(boxes, arrows).arrows) => {
    const said = [], all = Object.values(boxes);
    const pieces = Object.entries(drawn).flatMap(([id, a]) => a.points.slice(1).map((q, i) => ({ id, p: a.points[i], q })));
    const cut = (a, b, by = 0) => Math.min(a.r, b.r) - Math.max(a.l, b.l) > by && Math.min(a.b, b.b) - Math.max(a.t, b.t) > by;
    for (const a of arrows) if ((drawn[a.id]?.points.length ?? 0) < 2) said.push(`${a.id} is not drawn`);
    for (const { id, p, q } of pieces) {
      if (p.x !== q.x && p.y !== q.y) said.push(`${id} runs aslant`);
      const box = { l: Math.min(p.x, q.x), r: Math.max(p.x, q.x), t: Math.min(p.y, q.y), b: Math.max(p.y, q.y) };
      if (all.some((b) => box.l < b.r - 1 && box.r > b.l + 1 && box.t < b.b - 1 && box.b > b.t + 1)) said.push(`${id} runs through a box`);
    }
    for (let i = 0; i < pieces.length; i++) for (let j = i + 1; j < pieces.length; j++) {
      const [a, b] = [pieces[i], pieces[j]];
      if (a.id === b.id) continue;
      for (const [k, m] of [["x", "y"], ["y", "x"]]) {
        if (a.p[k] === a.q[k] && b.p[k] === b.q[k] && Math.abs(a.p[k] - b.p[k]) < LANE / 2
          && Math.min(Math.max(a.p[m], a.q[m]), Math.max(b.p[m], b.q[m])) - Math.max(Math.min(a.p[m], a.q[m]), Math.min(b.p[m], b.q[m])) > 1) said.push(`${a.id} and ${b.id} run on one line`);
      }
    }
    const words = arrows.filter((a) => drawn[a.id]).map((a) => ({ id: a.id, ...wordBox(drawn[a.id].word, a.text) }));
    for (let i = 0; i < words.length; i++) {
      if (all.some((b) => cut(words[i], b, 2))) said.push(`the word of ${words[i].id} lies on a box`);
      for (let j = i + 1; j < words.length; j++) if (cut(words[i], words[j], 1)) said.push(`the words of ${words[i].id} and ${words[j].id} lie on one another`);
    }
    return said;
  };
  const boxAt = (x, y, h = 86) => ({ l: x, t: y, r: x + 200, b: y + h });
  const named = (list) => list.map(([from, text, to], i) => ({ id: `${from} ${text} ${to} ${i}`, from, to, text }));
  check("a large workflow whose boxes a person placed: no arrow runs on another or through a box, and each word can be read", () => {
    const boxes = { inbox: boxAt(196, -540), sort: boxAt(484, -439), plan: boxAt(736, -298), needs: boxAt(473, -222), build: boxAt(119, -106), test: boxAt(25, 102),
      review: boxAt(-119, 476), ok: boxAt(916, 708), ready: boxAt(-145, 820), done: boxAt(-146, 1022, 66), dropped: boxAt(243, 1189, 66) };
    const arrows = named([["sort", "small", "build"], ["sort", "big", "plan"], ["sort", "unclear", "needs"], ["plan", "ready", "ok"], ["plan", "blocked", "needs"], ["ok", "approve", "build"],
      ["ok", "changes", "plan"], ["ok", "drop", "dropped"], ["build", "done", "test"], ["build", "blocked", "needs"], ["build", "too many visits", "needs"], ["test", "ok", "review"],
      ["test", "failed", "build"], ["test", "too many visits", "needs"], ["review", "approve", "ready"], ["review", "changes", "build"], ["review", "too long here", "needs"],
      ["review", "too many visits", "needs"], ["ready", "done", "done"], ["ready", "changes", "build"], ["needs", "sort-again", "sort"], ["needs", "plan", "plan"], ["needs", "build", "build"], ["needs", "drop", "dropped"]]);
    assert.deepEqual(faults(boxes, arrows), []);
    // One arrow laid anew among the others keeps off them, and they stay where they are.
    const first = drawArrows(boxes, arrows), again = drawAgain(first, new Set([arrows[6].id, arrows[18].id]));
    assert.deepEqual(faults(boxes, arrows, again.arrows), []);
    assert.equal(arrows.filter((a) => again.arrows[a.id] === first.arrows[a.id]).length, arrows.length - 2);
  });
  const { follow, glided, hold, offFrom, stretch } = await load("moving", { "./arrows": "export * from './arrows.mjs';" }, "src/pages/workflows");
  // Where an arrow's two ends are beside their boxes.
  const ends = (d, a) => { const p = d.arrows[a.id].points, q = p[p.length - 1], [f, t] = [d.boxes[a.from], d.boxes[a.to]]; return [p[0].x - f.l, p[0].y - f.t, q.x - t.l, q.y - t.t]; };
  const apart = (p, q) => Math.max(...p.map((x, i) => Math.abs(x - q[i])));
  check("while a box is dragged its arrows stay at their places on it, bend at right angles, and the others keep still", () => {
    const boxes = { a: boxAt(0, 0), b: boxAt(420, 300), c: boxAt(0, 640), d: boxAt(900, 0) };
    const arrows = named([["a", "go", "b"], ["b", "back", "a"], ["b", "on", "c"], ["b", "again", "b"], ["a", "aside", "d"], ["d", "down", "c"]]);
    let m = hold(drawArrows(boxes, arrows));
    const first = m.drawing;
    // By thirds of a pixel too, as a drag in a zoomed picture goes: down, to the right and back over its place.
    for (let k = 1; k <= 150; k++) {
      const x = 420 + 60 * Math.sin(k / 24), y = 300 + 40 * Math.sin(k / 17), had = m.drawing;
      m = follow(m, { ...boxes, b: boxAt(x, y) }, true);
      assert.deepEqual(m.laid, [], `move ${k}`);
      for (const a of arrows) {
        assert.ok(apart(ends(m.drawing, a), ends(first, a)) < 1e-6, `${a.id} left its place on a box at move ${k}`);
        const p = m.drawing.arrows[a.id].points;
        assert.ok(p.every((q, i) => !i || Math.abs(q.x - p[i - 1].x) < 1e-6 || Math.abs(q.y - p[i - 1].y) < 1e-6), `${a.id} runs aslant at move ${k}`);
        const [w, v] = [m.drawing.arrows[a.id].word, had.arrows[a.id].word];
        assert.ok(Math.hypot(w.x - v.x, w.y - v.y) < 8, `the word of ${a.id} leapt at move ${k}`);
      }
      for (const a of arrows.slice(4)) assert.equal(m.drawing.arrows[a.id], first.arrows[a.id]);
    }
    const home = follow(m, boxes, true).drawing;
    assert.deepEqual(home.arrows, first.arrows, "back at its place, everything is as it was");
  });
  check("an arrow that stretching would run through a box or turn back is laid anew, not at every move, and is drawn well then", () => {
    const boxes = { a: boxAt(0, 0), b: boxAt(0, 300), wall: boxAt(400, 300) };
    const arrows = named([["a", "go", "b"], ["b", "back", "a"], ["b", "wait", "wall"]]);
    let m = hold(drawArrows(boxes, arrows)), laid = 0, resting = 0;
    // Carried up over the first box and on above it.
    for (let k = 1; k <= 120; k++) {
      const now = { ...boxes, b: boxAt(k * 2.2, 300 - k * 5) };
      m = follow(m, now, true);
      laid += m.laid.length;
      // One laid just now is left as it is for a little way, also where that is not good; not once the hand comes to rest.
      const rests = follow(m, now, true, true);
      if (rests.laid.length) resting++;
      assert.deepEqual(follow(rests, now, true, true).laid, [], "laid once at a rest, not again and again");
    }
    assert.ok(resting > 0, "somewhere on the way a rest was needed");
    assert.ok(laid >= 2 && laid <= 9, `${laid} laid anew in 120 moves`);
    assert.deepEqual(faults(m.drawing.boxes, arrows, m.drawing.arrows).filter((f) => !f.includes("word")), []);
    // Asked to wait, it waits, and is laid at the next call that may.
    const held = hold(drawArrows(boxes, arrows)), up = { ...boxes, b: boxAt(20, -300) };
    const waits = follow(held, up, false);
    assert.deepEqual(waits.laid, []);
    assert.ok(follow(waits, up, true).laid.length > 0);
  });
  check("a straight arrow gets a step in its middle, and one that comes too near is pushed along, never turned back", () => {
    assert.deepEqual(stretch([{ x: 0, y: 0 }, { x: 0, y: 100 }], { x: 0, y: 0 }, { x: 30, y: 100 }), [{ x: 0, y: 0 }, { x: 0, y: 50 }, { x: 30, y: 50 }, { x: 30, y: 100 }]);
    assert.deepEqual(stretch([{ x: 0, y: 0 }, { x: 0, y: 50 }, { x: 80, y: 50 }, { x: 80, y: 200 }], { x: 0, y: 60 }, { x: 80, y: 200 }), [{ x: 0, y: 60 }, { x: 0, y: 76 }, { x: 80, y: 76 }, { x: 80, y: 200 }]);
    assert.deepEqual(stretch([{ x: 0, y: 0 }, { x: 0, y: 50 }, { x: 80, y: 50 }], { x: 5, y: 7 }, { x: 85, y: 57 }), [{ x: 5, y: 7 }, { x: 5, y: 57 }, { x: 85, y: 57 }]);
  });
  check("an arrow glides from the way it had to its new one: it begins where it was and ends where it is laid", () => {
    const was = { points: [{ x: 0, y: 0 }, { x: 0, y: 100 }], word: { x: 0, y: 50 } }, now = { points: [{ x: 0, y: 0 }, { x: 60, y: 0 }, { x: 60, y: 100 }, { x: 0, y: 100 }], word: { x: 60, y: 50 } };
    const off = offFrom(was, now), begun = glided(now, off, 1), done = glided(now, off, 0);
    assert.ok(begun.points.every((p) => Math.abs(p.x) < 1e-9 && p.y >= 0 && p.y <= 100) && begun.word.x === 0, JSON.stringify(begun));
    for (const p of now.points) assert.ok(done.points.some((q) => Math.hypot(p.x - q.x, p.y - q.y) < 1e-9), JSON.stringify(done));
    assert.deepEqual(done.word, now.word);
    assert.equal(offFrom(now, structuredClone(now)), null);
  });
  const { arrowsOf, itemsIn, takenNow, wentSince } = await load("workflowItems");
  check("an item is shown along the arrows it went: by its word, by the limit that sent it on, by hand, and only what is new", () => {
    const way = (id, from, to, kind, text) => ({ id, from, to, kind, text });
    const arrows = [way("done", "build", "check", "outcome", "done"), way("skip", "build", "check", "outcome", "skip"), way("failed", "check", "build", "outcome", "failed"),
      way("ok", "check", "ready", "outcome", "ok"), way("cap", "build", "me", "on_cap", "too many visits"), way("stall", "check", "me", "on_stall", "too long here")];
    const go = (from, to, word = "", n = 1) => ({ n, from, to, word });
    assert.deepEqual(arrowsOf(go("build", "check", "skip"), arrows), ["skip"]);
    assert.deepEqual(arrowsOf(go("check", "me", "failed"), arrows), ["failed", "cap"], "sent on by the limit of the step it came to");
    assert.deepEqual(arrowsOf(go("check", "me"), arrows), ["stall"]);
    assert.deepEqual(arrowsOf(go("build", "check"), arrows), ["done"]);
    assert.deepEqual(arrowsOf(go("ready", "build"), arrows), []);
    const item = (id, step, working, ...moves) => ({ id, project: 1, title: "", step, working, moves });
    const items = [item(1, "check", true, go("me", "build", "", 3), go("build", "check", "done", 5)), item(2, "check", false, go("build", "check", "skip", 6)), item(3, "new", true)];
    assert.deepEqual(takenNow(items, arrows), ["done"], "only of an item that something works on");
    assert.deepEqual(itemsIn(items), { check: { here: 2, working: 1 }, new: { here: 1, working: 1 } });
    const first = wentSince(items, arrows, 6, null);
    assert.deepEqual(first.went, [], "at the first look nothing is new");
    assert.deepEqual(wentSince(items, arrows, 6, first.seen).went, []);
    const next = [item(1, "check", true, go("build", "check", "done", 5), go("check", "build", "failed", 8), go("build", "check", "done", 9)), item(4, "check", true, go("build", "check", "done", 10))];
    assert.deepEqual(wentSince(next, arrows, 10, first.seen).went, [{ id: "1-9", arrows: ["failed", "done"] }, { id: "4-10", arrows: ["done"] }], "two quick moves one after the other, and an item made meanwhile");
    const without = wentSince(items.slice(1), arrows, 6, first.seen);
    assert.deepEqual(wentSince(items, arrows, 7, without.seen).went, [], "an item that was away and is there again goes none of its old ways once more");
    assert.deepEqual(wentSince(items, arrows, 7, wentSince([], arrows, 6, null).seen).went, [], "nor does one that was away at the first look");
  });
  check("boxes as close together as earlier versions placed them: each arrow is still apart, and each word can be read", () => {
    const at = (col, row, h) => boxAt(col * 236, row * 120, h);
    const boxes = { inbox: at(0, 0), build: at(0, 1, 70), review: at(0, 2), needs: at(1, 1), ready: at(0, 3, 70), done: at(0, 4, 66), dropped: at(1, 4, 66) };
    assert.deepEqual(faults(boxes, named([["inbox", "start", "build"], ["build", "done", "review"], ["build", "blocked", "needs"], ["review", "approve", "ready"], ["review", "changes", "build"],
      ["review", "too many visits", "needs"], ["needs", "build", "build"], ["needs", "drop", "dropped"], ["ready", "done", "done"], ["ready", "changes", "build"]])), []);
  });
  check("the piece of an arrow that is moved to the middle of a box's side does not pull its other end into its own box", () => {
    const boxes = { s0: { l: -85, t: 81, r: 115, b: 168 }, s1: { l: 306, t: 99, r: 506, b: 161 }, s2: { l: 631, t: 67, r: 831, b: 130 }, s3: { l: 948, t: -136, r: 1148, b: -44 },
      s4: { l: -79, t: 304, r: 121, b: 391 }, s5: { l: 415, t: 289, r: 615, b: 374 }, s6: { l: 662, t: 259, r: 862, b: 334 } };
    assert.deepEqual(faults(boxes, named([["s0", "too many visits", "s0"], ["s3", "done", "s5"], ["s1", "ok", "s5"], ["s1", "ok", "s1"], ["s2", "changes", "s5"], ["s6", "too many visits", "s5"], ["s0", "done", "s0"],
      ["s3", "ok", "s5"], ["s1", "blocked", "s6"], ["s4", "changes", "s1"], ["s2", "done", "s0"], ["s5", "too many visits", "s1"], ["s0", "ok", "s4"]])).filter((f) => f.includes("through")), []);
  });
  check("boxes very far apart are drawn at once, whatever lies between them", () => {
    const boxes = {}, list = [];
    for (let i = 0; i < 30; i++) { boxes[`s${i}`] = boxAt(i * 3000, i * 3000); list.push([`s${i}`, "go", `s${(i + 7) % 30}`]); }
    boxes.out = boxAt(1000000, 1000000);
    list.push(["s0", "far", "out"], ["out", "back", "s0"]);
    const began = performance.now();
    assert.deepEqual(faults(boxes, named(list)), []);
    // It takes a tenth of a second; without the lanes left out it takes more memory than there is.
    assert.ok(performance.now() - began < 5000, `${performance.now() - began} ms`);
  });
  check("any workflow: boxes placed by chance with room between them, arrows both ways and back to the same step", () => {
    let seed = 7;
    const chance = (n) => { seed = (seed * 1103515245 + 12345) % 2147483648; return Math.floor(seed / 65536) % n; };
    for (let round = 0; round < 60; round++) {
      const boxes = {};
      const count = 2 + chance(9);
      for (let i = 0; i < count; i++) boxes[`s${i}`] = boxAt((i % 3) * 340 + chance(60), Math.floor(i / 3) * 230 + chance(60), 66 + chance(30));
      const list = [];
      for (let i = 0; i < count; i++) for (let k = chance(3); k >= 0; k--) list.push([`s${i}`, ["done", "changes", "blocked", "ok"][k], `s${chance(count)}`]);
      assert.deepEqual(faults(boxes, named(list)), [], `round ${round}`);
    }
  });
  check("boxes that touch or lie over one another still have their arrows, and an arrow straight down ends at the dots", () => {
    const boxes = { a: boxAt(0, 0), b: boxAt(3, 180), c: boxAt(100, 40), d: boxAt(200, 0) };
    const { arrows: drawn } = drawArrows(boxes, named([["a", "x", "c"], ["c", "y", "d"], ["d", "z", "a"], ["a", "w", "a"]]));
    assert.ok(Object.values(drawn).every((a) => a.points.length > 1 && a.points.every((p) => Number.isFinite(p.x) && Number.isFinite(p.y))));
    const [down] = Object.values(drawArrows({ a: boxAt(0, 0), b: boxAt(3, 180) }, named([["a", "next", "b"]])).arrows);
    assert.equal(down.points.length, 2);
    assert.ok(Math.abs(down.points[1].x - 103) <= 4 && down.points[1].y === 174, JSON.stringify(down));
    assert.deepEqual(drawArrows({}, named([["a", "next", "b"]])).arrows, {});
  });
  const { newest } = await load("newest");
  const reads = newest(), shown = [], answer = [];
  const ask = () => reads.read(() => new Promise((give, fail) => answer.push({ give, fail })), (a) => shown.push(a));
  const asked = [ask(), ask(), ask(), ask()];
  answer[1].give("second"); answer[0].give("first"); answer[2].fail(new Error("no answer"));
  await asked[1]; await asked[0]; await asked[2].catch(() => {});
  reads.passed();
  answer[3].give("fourth");
  asked.push(ask()); answer[4].give("fifth");
  const which = await Promise.all(asked.map((a) => a.catch(() => "failed")));
  check("of reads that overlap, an answer older than what is shown is left out, and one that failed holds nothing back", () => {
    assert.deepEqual(shown, ["second", "fifth"]);
    assert.deepEqual(which, [false, true, "failed", false, true]);
  });
  await load("workflowLines");
  await load("workflowModel");
  await load("workflowEdits", { "./workflowLines": 'export * from "./workflowLines.mjs";', "./workflowModel": 'export * from "./workflowModel.mjs";' });
  const time = await load("time");
  await load("attempts");
  // The New task form's rules (lib/newTaskRuns.ts): what the form stands on, and what it shows and sends from it.
  const { initialRuns, runsNow, itsProblemOf, sayNoneOf, unsettledOf, menusNow, isLetGo, offerGoes } = await load("newTaskRuns");
  const AG = { id: "a", kind: "first", account: "second", model: "m2" };
  check("an agent asked for stands on the form once its file has been read, and a chat's only where the tasks can run it", () => {
    const agents = [AG, { id: "b", kind: "second", model: "m3" }];
    let r = initialRuns({ kind: "claude", model: "m1" });
    r = runsNow(r, { what: "open", fresh: true, carry: null, agent: "a", prompt: "", title: "" });
    assert.equal([r.named, r.pending, r.said].join(), ",a,true", "asked for, and waited for while its file is read");
    assert.equal(runsNow(r, { what: "asked", agents, reading: true, carried: "", runIt: true }), r);
    r = runsNow(r, { what: "asked", agents, reading: false, carried: "", runIt: true });
    // The agent menu shows what it runs as: its account where it names one, else its program's own login.
    assert.equal([r.named, r.pending, r.kind, r.model].join(), "a,,second,m2");
    assert.deepEqual(r.before, { kind: "claude", model: "m1" }, "what the menus stood on before is kept");
    const keep = initialRuns({ kind: "claude", model: "m1" });
    assert.equal(runsNow(keep, { what: "open", fresh: true, carry: null, agent: "a", prompt: "", title: "" }).named, "");
  });
  check("the agent that new tasks of the project get stands in the form as if it were picked, until the person says", () => {
    const agents = [AG, { id: "b", kind: "second", model: "m3" }];
    let r = initialRuns({ kind: "claude", model: "m1" });
    r = runsNow(r, { what: "its", agents, getsId: "a", itsThere: true });
    assert.equal([r.named, r.given, r.kind, r.model].join(), "a,true,second,m2");
    assert.deepEqual(r.before, { kind: "claude", model: "m1" });
    // Asking again while it stands in the form does nothing.
    assert.equal(runsNow(r, { what: "its", agents, getsId: "a", itsThere: true }), r);
    // None: the menus are what they were before it was picked, and said is yes.
    r = runsNow(r, { what: "sayAs", id: "", agents });
    assert.equal([r.named, r.said, r.kind, r.model].join(), ",true,claude,m1");
    // What the person said stands instead: what the project gets no longer stands in the form.
    r = runsNow(r, { what: "sayAs", id: "b", agents });
    assert.equal([r.named, r.kind, r.model].join(), "b,second,m3");
    assert.equal(runsNow(r, { what: "its", agents, getsId: "a", itsThere: true }).named, "b");
  });
  check("the project's own agent changes while the form stands on it: the old is dropped, and the new is picked on the next arrival", () => {
    const agents = [AG, { id: "b", kind: "second", model: "m3" }];
    let r = initialRuns({ kind: "claude", model: "m1" });
    r = runsNow(r, { what: "its", agents, getsId: "a", itsThere: true });
    assert.equal([r.named, r.given, r.kind, r.model].join(), "a,true,second,m2");
    // The project's tasks now get another agent: the old is dropped first, going back to what was before.
    r = runsNow(r, { what: "its", agents, getsId: "b", itsThere: true });
    assert.equal([r.named, r.given, r.kind, r.model].join(), ",false,claude,m1", "the old agent is dropped: the menus are what they were before");
    // The next arrival picks the new one.
    r = runsNow(r, { what: "its", agents, getsId: "b", itsThere: true });
    assert.equal([r.named, r.given, r.kind, r.model].join(), "b,true,second,m3", "the new agent is picked on the next arrival");
    // The project's tasks now get no agent: the form goes back to what it was.
    r = runsNow(initialRuns({ kind: "claude", model: "m1" }), { what: "its", agents, getsId: "a", itsThere: true });
    r = runsNow(r, { what: "its", agents, getsId: "", itsThere: false });
    assert.equal([r.named, r.given, r.said, r.kind, r.model].join(), ",false,false,claude,m1", "none: the menus are what they were before");
  });
  check("picking an agent by hand, then none, leaves the menus as picking it put them; opened afresh, they are back", () => {
    let r = initialRuns({ kind: "claude", model: "m1" });
    r = runsNow(r, { what: "edits", mode: "auto" });
    assert.equal(r.mode, "auto", "the person chose file edits");
    r = runsNow(r, { what: "sayAs", id: "a", agents: [AG] });
    assert.equal([r.named, r.kind, r.model, r.mode].join(), "a,second,m2,", "picking an agent by hand sets file edits back to not chosen");
    r = runsNow(r, { what: "sayAs", id: "", agents: [AG] });
    assert.equal([r.named, r.kind, r.model, r.said].join(), ",second,m2,true", "none by the person's hand keeps what picking put in");
    r = runsNow(r, { what: "open", fresh: true, carry: null, prompt: "", title: "" });
    assert.equal([r.named, r.said, r.kind, r.model].join(), ",false,claude,m1", "their own words are back the next time the form opens");
  });
  check("a model the person picked is theirs: an agent picked for them later leaves it", () => {
    let r = initialRuns({ kind: "claude", model: "m1" });
    r = runsNow(r, { what: "model", model: "m3", program: (k) => k });
    assert.equal([r.model, r.mine].join(), "m3,true");
    r = runsNow(r, { what: "its", agents: [AG], getsId: "a", itsThere: true });
    assert.equal([r.named, r.kind, r.model].join(), "a,second,m3");
  });
  check("while the project's own agent stands, the person picks a model, then none: the model is theirs and stays", () => {
    let r = initialRuns({ kind: "claude", model: "m1" });
    r = runsNow(r, { what: "its", agents: [AG], getsId: "a", itsThere: true });
    assert.equal([r.named, r.given, r.kind, r.model].join(), "a,true,second,m2");
    r = runsNow(r, { what: "model", model: "m3", program: (k) => k });
    assert.equal([r.model, r.mine].join(), "m3,true", "a model the person picked is theirs");
    r = runsNow(r, { what: "sayAs", id: "", agents: [AG] });
    assert.equal([r.named, r.said, r.kind, r.model].join(), ",true,claude,m3", "what stood before is back, and the model the person picked stays");
  });
  check("an agent the person picked that another project may not use is let go, and the menus are what they were", () => {
    let r = initialRuns({ kind: "claude", model: "m1" });
    r = runsNow(r, { what: "sayAs", id: "a", agents: [AG] });
    assert.ok(isLetGo(r, null, false, true), "the agent is not among those read");
    assert.ok(!isLetGo(r, null, true, true) && !isLetGo(r, AG, false, true) && !isLetGo(r, null, false, false), "not while its file is read, while it is among them, or where nothing is given");
    r = runsNow(r, { what: "gone" });
    assert.equal([r.named, r.said, r.kind, r.model].join(), ",false,claude,m1");
  });
  check("a chat's agent is picked anew in another project, with all it brings", () => {
    const carry = { from: true, before: false, agent: "a", prompt: "p", title: "t", kind: "second", model: "m2" };
    let r = initialRuns({ kind: "claude", model: "m1" });
    r = runsNow(r, { what: "open", fresh: true, carry, prompt: "", title: "" });
    assert.equal([r.named, r.pending, r.said, r.kind].join(), ",a,true,second", "the chat's agent is the one the form stands on");
    r = runsNow(r, { what: "asked", agents: [AG], reading: false, carried: "a", runIt: true });
    assert.equal(r.named, "a");
    r = runsNow(r, { what: "project", picked: "9", carryAgent: "a" });
    assert.equal([r.named, r.pending, r.kind, r.model, r.said].join(), ",a,second,m1,true", "let go with all it brings: the program it ran as and the model the person had written are there again");
    // Where the project's tasks cannot run what it runs as, the form keeps what the project offers.
    // The agent must be in the list for the asked case to reach the runIt check.
    assert.equal(runsNow(r, { what: "asked", agents: [AG, { id: "b", kind: "second", model: "m3" }], reading: false, carried: "a", runIt: false }).named, "");
  });
  check("picking a program the named agent does not run as lets the agent go; the one it runs as does not", () => {
    let r = runsNow(initialRuns({ kind: "claude", model: "m1" }), { what: "sayAs", id: "a", agents: [AG] });
    r = runsNow(r, { what: "program", kind: "claude", namedWord: "second" });
    assert.equal([r.named, r.kind, r.said].join(), ",claude,true");
    r = runsNow(r, { what: "sayAs", id: "a", agents: [AG] });
    r = runsNow(r, { what: "program", kind: "second", namedWord: "second" });
    assert.equal(r.named, "a", "the program it runs as is no change of agent");
  });
  check("back to one agent with the same, the form is as it was before", () => {
    const one = { named: "", kind: "claude", model: "m1", effort: "" };
    let r = runsNow(initialRuns({ kind: "claude", model: "m1" }), { what: "beginSeveral", one });
    r = runsNow(r, { what: "sayAs", id: "a", agents: [AG] });
    const begun = { named: "a", kind: "second", model: "m2", effort: "" };
    r = runsNow(r, { what: "beginSeveral", one: begun });
    const back = runsNow(r, { what: "several", list: [begun], one: begun });
    assert.equal([back.named, back.kind, back.model].join("|"), "a|second|m2");
    assert.equal(back.begun, null, "nobody chose anything by it");
    // A different one: the form stands on what the first line says.
    const other = runsNow(r, { what: "several", list: [{ named: "a", kind: "first", model: "m9", effort: "" }], one: begun });
    assert.equal([other.named, other.kind, other.model, other.mine, other.said].join(), "a,first,m9,true,true");
  });
  check("a chat's agent was the chat's: the next task starts from what the person had chosen themselves", () => {
    const carry = { from: true, before: false, agent: "a", prompt: "p", title: "t", kind: "second", model: "m2" };
    let r = runsNow(initialRuns({ kind: "claude", model: "m1" }), { what: "open", fresh: true, carry, prompt: "", title: "" });
    assert.equal(r.kind, "second", "the chat's agent runs as the chat ran as");
    r = runsNow(r, { what: "made", keep: true });
    assert.equal([r.kind, r.model].join(), "claude,m1", "the next task starts from what the person had chosen themselves");
  });
  check("a task Workroom offers fills the form and stands in it, also when it brings no agent", () => {
    const offer = { title: "t", prompt: "p" };
    let r = runsNow(initialRuns({ kind: "claude", model: "m1" }), { what: "open", fresh: true, carry: offer, prompt: "", title: "" });
    assert.equal([r.said, r.pending].join(), "false,", "nothing is said: the offer brings no agent");
    assert.deepEqual(r.offer, { chat: false, prompt: "p", title: "t", was: { prompt: "", title: "", kind: "claude", model: "m1" } });
    assert.equal(r.kind, "", "the menus stand on what the offer runs as: none, so the project's own");
    // One that brings an agent is waited for, and said.
    const withAgent = runsNow(r, { what: "open", fresh: true, carry: { title: "t", prompt: "p", agent: "a" }, prompt: "", title: "" });
    assert.equal([withAgent.said, withAgent.pending].join(), "true,a");
    // What an offer put back is what the next offer stands on: a chat's is put back whatever was written in it.
    const chat = { from: true, title: "ct", prompt: "cp", kind: "second", model: "m2", agent: "a" };
    r = runsNow(initialRuns({ kind: "claude", model: "m1" }), { what: "open", fresh: true, carry: chat, prompt: "mine", title: "mt" });
    assert.equal([r.kind, r.model].join(), "second,m1", "the chat's agent is the one the form stands on, and the model is the form's own: a chat brings none");
    const again = runsNow(r, { what: "open", fresh: true, carry: offer, prompt: "typed", title: "tt" });
    assert.deepEqual(again.offer, { chat: false, prompt: "p", title: "t", was: { prompt: "mine", title: "mt", kind: "claude", model: "m1" } });
    assert.equal([again.kind, again.model].join(), ",m1", "the chat's offer is put back, and the offer's own word on the program stands over it: none, so the project's own");
  });
  check("an offer the person left as it is, opened again with the same words, is put back; one they wrote in stays", () => {
    const offer = { title: "t", prompt: "p" };
    // Offer untouched: the form opens, the person closes it without changing anything, and opens it again with the same offer.
    let r = runsNow(initialRuns({ kind: "claude", model: "m1" }), { what: "open", fresh: true, carry: offer, prompt: "", title: "" });
    assert.deepEqual(r.offer, { chat: false, prompt: "p", title: "t", was: { prompt: "", title: "", kind: "claude", model: "m1" } });
    // The person typed nothing: the offer's words are the same as what was in the form. Pass the offer's words as ev.prompt/title.
    const again = runsNow(r, { what: "open", fresh: true, carry: offer, prompt: "p", title: "t" });
    assert.deepEqual(again.offer, { chat: false, prompt: "p", title: "t", was: { prompt: "", title: "", kind: "claude", model: "m1" } });
    // The person wrote in different words: their words stay, the offer is not put back.
    const edited = runsNow(r, { what: "open", fresh: true, carry: offer, prompt: "my words", title: "my title" });
    assert.deepEqual(edited.offer, { chat: false, prompt: "p", title: "t", was: { prompt: "my words", title: "my title", kind: "", model: "m1" } });
    assert.equal([edited.kind, edited.model].join(), ",m1", "the person's written words are what the form stands on, not the offer's put-back");
  });
  check("an offer goes back when it is a chat's, or left as it was: not when the person changed its words", () => {
    const offer = { chat: false, prompt: "p", title: "t", was: { prompt: "", title: "", kind: "claude", model: "m1" } };
    assert.equal(offerGoes(null, "p", "t"), false, "no offer: nothing goes back");
    assert.equal(offerGoes({ ...offer, chat: true }, "p", "t"), true, "a chat's offer goes back");
    assert.equal(offerGoes({ ...offer, chat: true }, "mine", "mine"), true, "a chat's, also when the person wrote in it");
    assert.equal(offerGoes(offer, "p", "t"), true, "an offer left as it was goes back");
    assert.equal(offerGoes(offer, "changed", "t"), false, "an offer with changed words does not");
    assert.equal(offerGoes(offer, "p", "changed"), false, "one with a changed title does not");
  });
  check("what the menus show and what is sent when the agent new tasks get cannot be used", () => {
    let r = initialRuns({ kind: "claude", model: "m1" });
    const its = { id: "x", name: "The one", problem: "its files cannot be read" };
    const problem = itsProblemOf(r, its, true, false);
    assert.equal(problem, "its files cannot be read");
    assert.ok(unsettledOf(r, false, problem), "where what it gets cannot be used, the menus are unset");
    assert.ok(!unsettledOf(r, false, ""), "nothing said and nothing wrong is settled");
    assert.ok(unsettledOf(r, true, ""), "a failed read of what it gets is unsettled too");
    assert.equal([menusNow(r, true).kind, menusNow(r, true).model].join(","), ",", "the project's own, and a model kept is not this task's either");
    assert.ok(!sayNoneOf(r, true, its, problem), "where it cannot be used, nothing is said: the server gives the workspace's, or refuses");
    // The person said another: nothing is unsettled, and the menus show what they chose.
    const said = runsNow(r, { what: "sayAs", id: "a", agents: [AG] });
    assert.equal(itsProblemOf(said, its, true, false), "", "the person said: what it gets has no say here");
    assert.ok(!unsettledOf(said, false, ""), "the person said: nothing is unsettled");
    assert.ok(sayNoneOf(said, true, its, ""), "and none is said in so many words");
    assert.deepEqual(menusNow(said, false), { kind: "second", model: "m2" });
    // A model picked since the form opened is the person's word, and goes along even when the menus are unset.
    const hand = runsNow(r, { what: "model", model: "m3", program: (k) => k });
    assert.deepEqual(menusNow(hand, true), { kind: "", model: "m3" });
  });
  const attempts = 'export * from "./attempts.mjs";';
  await load("move", { "./time": 'export * from "./time.mjs";', "./attempts": attempts });
  const words = await load("words", { "./appState": "export const getAppState = () => (globalThis.__testHome ? { home: globalThis.__testHome } : null);", "./time": "export const restEnds = () => '';", "./move": 'export * from "./move.mjs";', "./attempts": attempts });
  const wf = await load("workflowText", Object.fromEntries([...["Lines", "Model", "Edits"].map((n) => `workflow${n}`), "words"].map((n) => [`./${n}`, `export * from "./${n}.mjs";`])));
  check("a new step's id is made from its name as every id is, and starts with a letter", () => {
    for (const [name, id] of [["Prüfen", "prufen"], ["Größe prüfen & senden", "grosse-prufen-senden"], ["2. Entwurf", "entwurf"], ["Draft it", "draft-it"]]) assert.equal(wf.newId(name, []), id);
  });
  const long = "Read every change the agent made and say what it broke";
  check("a new id from a long name is at most 40 characters, as the program takes ids", () => {
    const first = wf.newId(long, []);
    assert.ok(first.length <= wf.MAX_WORD, first);
    let taken = [first];
    for (let i = 0; i < 12; i++) {
      const next = wf.newId(long, taken);
      assert.ok(next.length <= wf.MAX_WORD && /^[a-z][a-z0-9-]*[a-z0-9]$/.test(next) && !taken.includes(next), next);
      taken = [...taken, next];
    }
  });
  check("a numbered id keeps the name's start and its number", () => {
    assert.equal(wf.newId("New step", ["new-step"]), "new-step-2");
    assert.equal(wf.newId("New step", ["new-step", "new-step-2"]), "new-step-3");
    assert.equal(wf.numbered("a".repeat(40), 12), `${"a".repeat(37)}-12`);
    assert.equal(wf.numbered(`${"a".repeat(37)}-bc`, 2), `${"a".repeat(37)}-2`, "a dash left at the cut is not kept");
  });
  check("an id from a name with no letters, or none at all, is a word still", () => {
    assert.equal(wf.newId("123 !!", []), "step");
    assert.equal(wf.newId("", ["step"]), "step-2");
  });
  check("a step whose id its old name gave follows a new name until it is saved, a long name's too", () => {
    const id = wf.newId(long, [wf.newId(long, [])]);
    assert.equal(wf.renamable({ id }, long, []), true);
    assert.equal(wf.renamable({ id }, long, [id]), false);
    assert.equal(wf.renamable({ id: "something-else" }, long, []), false);
    assert.equal(wf.renamable({ id: "new-step-2" }, "New step", []), true);
  });
  check("a workflow is never given the id default, nor a free word past 40 characters", () => {
    assert.equal(wf.workflowId("Default", []), "default-2");
    assert.ok(wf.freeWord(["x".repeat(40)], "x".repeat(40)).length <= wf.MAX_WORD);
  });
  check("the example's check field starts from a project's check command only when it is one line, tabs and all", () => {
    assert.equal(wf.checkPrefill("  make test \n"), "make test");
    assert.equal(wf.checkPrefill("make\ttest"), "make\ttest");
    assert.equal(wf.checkPrefill("npm ci\nnpm test"), "");
    assert.equal(wf.checkPrefill("a\r\nb"), "");
    assert.equal(wf.checkPrefill(undefined), "");
  });
  check("a copy comments out the whole schedules block: indented, a list at column 0, or a flow list over lines", () => {
    const head = "schema: 1\nid: a\nname: A\nstart: todo\n\n";
    const steps = "steps:\n  - id: todo\n    name: To do\n    category: backlog\n";
    for (const block of [
      "schedules:\n  - id: morning\n    cron: \"0 9 * * *\"\n",
      "schedules:\n- id: morning\n  cron: \"0 9 * * *\"\n\n- id: evening   # late\n  cron: \"0 18 * * *\"\n",
      "schedules: [\n  {id: morning, cron: \"0 9 * * *\"},\n  {id: \"a]b\", cron: \"0 18 * * *\"}  # ] in a comment\n]\n",
      "schedules: [{id: morning, cron: \"0 9 * * *\"}]\n",
    ]) {
      const out = wf.copyText(head + block + "\n" + steps, "b", "B").split("\n");
      const at = out.findIndex((l) => l.startsWith("# schedules:"));
      const end = out.indexOf("steps:");
      assert.ok(at > 0 && end > at, out.join("\n"));
      for (const l of out.slice(at, end)) assert.ok(l === "" || l.startsWith("# "), `${JSON.stringify(l)} in\n${out.join("\n")}`);
      assert.equal(out.slice(end).join("\n"), steps, out.join("\n"));
      assert.ok(out.includes("id: b") && out.includes("name: B"), out.join("\n"));
    }
  });
  check("a copy of a workspace's workflow is everybody's, and a change made in the form keeps whose it is", () => {
    const text = "schema: 1\nid: a\nname: A\nworkspace: marketing   # theirs\nstart: todo\n\nsteps:\n  - id: todo\n    name: \"workspace: x\"\n    category: backlog\n";
    assert.equal(wf.copyText(text, "b", "B"), text.replace("workspace: marketing   # theirs\n", "").replace("id: a", "id: b").replace("name: A", "name: B"));
    const sales = wf.copyText(text, "b", "B", "sales");
    assert.ok(sales.includes("\nworkspace: sales") && !sales.includes("marketing"), "a copy may be made for a workspace");
    const none = text.replace("workspace: marketing   # theirs\n", "");
    assert.ok(wf.copyText(none, "b", "B", "sales").includes("\nworkspace: sales"), "also of one that is everybody's");
    assert.ok(wf.edit(text, { op: "top", key: "name", value: "New" }).includes("\nworkspace: marketing   # theirs\n"));
    assert.ok(wf.edit(text, { op: "top", key: "about", value: "New" }).includes("\nworkspace: marketing   # theirs\n"));
  });
  check("a reading step is told which steps wrote the work with its own agent, unless another agent worked in between", () => {
    const step = (id, agent, to, more = {}) => ({ id, name: id, category: "active", agent, on: { enter: ["start_agent"] }, outcomes: { done: to }, ...more });
    const read = (agent) => step("read", agent, "end", { access: "read", outcomes: { approve: "end", changes: "build" } });
    const own = (...steps) => wf.readsItsOwn(steps, steps.find((s) => s.id === "read")).map((s) => s.id);
    assert.deepEqual(own(step("build", "ann", "read"), read("ann")), ["build"]);
    assert.deepEqual(own(step("build", undefined, "read"), read(undefined)), ["build"], "the item's own agent both times");
    assert.deepEqual(own(step("build", "ann", "read"), read("bob")), []);
    assert.deepEqual(own(step("build", "ann", "read"), read(undefined)), []);
    assert.deepEqual(own(step("build", "ann", "read"), { ...read("ann"), access: undefined }), [], "a step that may change the work is no reading");
    const check = { id: "check", name: "check", category: "active", on: { enter: ["run_check"] }, outcomes: { ok: "read", failed: "build" } };
    assert.deepEqual(own(step("build", "ann", "check"), check, read("ann")), ["build"], "a step with no agent in between");
    assert.deepEqual(own(step("build", "ann", "facts"), step("facts", "ann", "read", { access: "read" }), read("ann")), ["build"], "the same agent's reading in between");
    assert.deepEqual(own(step("build", "ann", "facts"), step("facts", "bob", "read", { access: "read" }), read("ann")), [], "another agent in between");
    assert.deepEqual(own(step("build", "ann", "facts"), step("facts", "ann", "read", { access: "try" }), read("ann")), ["build"], "a step that tries things wrote nothing");
    assert.deepEqual(own(step("build", "ann", "read"), { ...read("ann"), access: "try" }), ["build"], "a step that tries things goes over the work too");
  });
  check("a word that stops the rest goes with its outcome, and all of them with the check beside the agent", () => {
    const model = (more) => ({ name: "", about: "", start: "read", steps: [{ id: "read", name: "Read", category: "active", outcomes: { failed: "a", changes: "a" }, beside: ["run_check"], ...more }] });
    const value = (more) => wf.wordsGone(model(more)).map((o) => o.value);
    assert.deepEqual(value({}), []);
    assert.deepEqual(value({ stop_rest_on: ["failed", "changes"] }), []);
    assert.deepEqual(value({ stop_rest_on: ["failed", "gone"] }), [["failed"]]);
    assert.deepEqual(value({ stop_rest_on: ["gone"] }), [undefined]);
    assert.deepEqual(value({ stop_rest_on: ["failed"], beside: undefined }), [undefined]);
  });
  // Changes made to a workflow's steps, one after another: the lines of the steps, and what the changes leave of them.
  const edited = (steps, ...changes) => changes.reduce((t, o) => wf.edit(t, o), `start: a\nsteps:\n${steps.join("\n")}\n`).split("\n").slice(2, -1);
  const refused = (steps, o, words) => assert.throws(() => edited(steps, o), (e) => e instanceof wf.FlowForm && e.message === words);
  check("a value is changed on its own line: comments, quotes and lined-up spacing stay, and what is not plain gets quotes", () => {
    const agent = (value) => ({ op: "key", step: "a", key: "agent", value });
    assert.deepEqual(edited(["  - id: a", "    agent:   old   # why"], agent("new")), ["  - id: a", "    agent:   new   # why"]);
    assert.deepEqual(edited(["  - id: a", "    agent:  # later"], agent("new")), ["  - id: a", "    agent:  new # later"], "a comment alone is kept apart from the value");
    assert.deepEqual(edited(["  - id: a", "    agent:"], agent("new")), ["  - id: a", "    agent: new"]);
    assert.deepEqual(edited(["  - id: a", "    agent: \"x # y\" # why"], agent("a: b")), ["  - id: a", "    agent: \"a: b\" # why"]);
    assert.deepEqual(edited(["  - id: a", "    agent: |", "      two", "", "      lines", "", "  # next", "  - id: b"], agent("new")), ["  - id: a", "    agent: new", "", "  # next", "  - id: b"]);
    assert.deepEqual(edited(["  - id: a", "    name: A", "", "    show: [x]"], agent("new")), ["  - id: a", "    name: A", "    agent: new", "", "    show: [x]"], "a new key goes under the name");
    assert.deepEqual(edited(["  - id: a", "    agent: old", "    show: [x]"], agent("")), ["  - id: a", "    show: [x]"]);
  });
  check("the two limits are written as numbers, changed where they stand, and gone when they are emptied", () => {
    const file = "id: w\nname: W\nstart: a # here\nsteps:\n  - id: a\n    category: active # now\n";
    const both = (step, top) => [{ op: "key", step: "a", key: "max_items", value: step }, { op: "top", key: "stop_new_when_waiting", value: top }];
    const change = (text, ops) => ops.reduce((t, o) => wf.edit(t, o), text);
    const set = change(file, both(3, 5));
    assert.equal(set, file.replace("name: W\n", "name: W\nstop_new_when_waiting: 5\n") + "    max_items: 3\n");
    assert.equal(change(set, both(4, 6)), set.replace(": 5", ": 6").replace(": 3", ": 4"));
    assert.equal(change(set, both("", "")), file);
    const model = both("", "").reduce((m, o) => wf.apply(m, o), both(3, 5).reduce((m, o) => wf.apply(m, o), { name: "W", about: "", start: "a", steps: [{ id: "a", name: "A", category: "active" }] }));
    assert.equal(model.stop_new_when_waiting, undefined);
    assert.equal(model.steps[0].max_items, undefined);
  });
  check("a step added goes under the last one, above the comments at the end, at the depth the file has", () => {
    const b = { op: "add", step: "b", name: "B: two", category: "active" };
    assert.deepEqual(edited(["- id: a", "", "# the end"], b), ["- id: a", "", "- id: b", "  name: \"B: two\"", "  category: active", "", "# the end"]);
    assert.equal(wf.edit("name: N\n\n\n", b), "name: N\nstart: b\n\nsteps:\n  - id: b\n    name: \"B: two\"\n    category: active\n", "a file with no steps, and no start");
  });
  check("a step removed takes every arrow into it: outcomes, on_cap, on_stall with its time limit, and moves", () => {
    const gone = { op: "remove", step: "b-c" };
    const a = (...lines) => ["  - id: a", ...lines, "", "  - id: b-c", "    name: B", "", "  - id: d"];
    const left = (...lines) => ["  - id: a", ...lines, "", "  - id: d"];
    assert.deepEqual(edited(a("    on_cap: b-c", "    outcomes: # words", "      go: b-c # one", "      no: \"b-c\"", "      yes: d"), gone), left("    outcomes: # words", "      yes: d"));
    assert.deepEqual(edited(a("    outcomes:", "      go: b-c", "    name: A"), gone), left("    name: A"), "the last word takes `outcomes:` with it");
    for (const pair of [["    on_stall: b-c", "    stall_after: 3d"], ["    stall_after: 3d", "    on_stall: b-c"]]) assert.deepEqual(edited(a(pair[0], "    name: A", pair[1]), gone), left("    name: A"));
    assert.deepEqual(edited(a("    on:", "      enter: [start_agent, {move_to: b-c}]", "      turn_end:", "        - { move_to: b-c }", "      comment:", "      - move_to: b-c # why", "      - start_agent"), gone),
      left("    on:", "      enter: [start_agent]", "      comment:", "      - start_agent"));
    assert.deepEqual(edited(a("    on:", "      children_done:", "      - move_to: 'b-c'", "    name: A"), gone), left("    name: A"), "the last trigger takes `on:` with it");
    assert.equal(wf.edit("start: a  # first\nsteps:\n  - id: a\n  - id: b\n", { op: "remove", step: "a" }), "start: b  # first\nsteps:\n  - id: b\n");
  });
  check("a step's new id is written wherever the file names the step, and nowhere else", () => {
    const text = (id, quoted) => ["start: " + id, "steps:", `  - id: ${id} # the first`, `    on_cap: ${id}`, `    on_stall: ${id}`, "    outcomes:", `      a: ${quoted}`, "      b: ab",
      "    on:", `      enter: [{ move_to: ${id} }, {move_to: ${id}}]`, "      turn_end:", `        - move_to: ${id}  # back`, "        - move_to: ab", "  - id: ab"].join("\n");
    assert.equal(wf.edit(text("a", "\"a\""), { op: "rename-step", step: "a", to: "new" }), text("new", "new"));
  });
  check("an outcome is written, renamed and dropped where it is, at the depth of those beside it", () => {
    const go = { op: "outcome", step: "a", word: "go", to: "b" };
    assert.deepEqual(edited(["  - id: a", "", "  - id: b"], go), ["  - id: a", "    outcomes:", "      go: b", "", "  - id: b"]);
    assert.deepEqual(edited(["  - id: a", "    outcomes: {}  # none"], go), ["  - id: a", "    outcomes:  # none", "      go: b"]);
    assert.deepEqual(edited(["  - id: a", "    outcomes:", "        no: a # back", "    name: A"], go), ["  - id: a", "    outcomes:", "        no: a # back", "        go: b", "    name: A"]);
    assert.deepEqual(edited(["  - id: a", "    outcomes:", "      go:   a # back"], go, { op: "rename-outcome", step: "a", word: "go", to: "on" }), ["  - id: a", "    outcomes:", "      on:   b # back"]);
    assert.deepEqual(edited(["  - id: a", "    outcomes:", "      go: a", "      no: a"], { op: "drop-outcome", step: "a", word: "go" }), ["  - id: a", "    outcomes:", "      no: a"]);
    assert.deepEqual(edited(["  - id: a", "    outcomes:", "      go: a", "    name: A"], { op: "drop-outcome", step: "a", word: "go" }), ["  - id: a", "    name: A"]);
  });
  check("an action is turned on and off in the form its list has, on one line or one a line at either depth", () => {
    const act = (on, a = wf.STARTS) => ({ op: "action", step: "a", ...a, on });
    const both = (without, withIt, a) => {
      assert.deepEqual(edited(without, act(true, a)), withIt);
      assert.deepEqual(edited(withIt, act(false, a)), without);
      assert.deepEqual(edited(withIt, act(true, a)), withIt, "on already");
      assert.deepEqual(edited(without, act(false, a)), without, "off already");
    };
    both(["  - id: a", "    outcomes:", "      go: a"], ["  - id: a", "    on:", "      enter: [start_agent]", "    outcomes:", "      go: a"]);
    both(["  - id: a", "    on:", "      turn_end: [use_outcome]"], ["  - id: a", "    on:", "      enter: [start_agent]", "      turn_end: [use_outcome]"]);
    both(["  - id: a", "    on:", "      enter: [start_agent] # why"], ["  - id: a", "    on:", "      enter: [start_agent] # why", "      turn_end: [use_outcome]"], wf.FOLLOWS);
    both(["  - id: a", "    on:", "      enter: [wait_for_person]  # why"], ["  - id: a", "    on:", "      enter: [wait_for_person, start_agent]  # why"]);
    for (const at of ["      ", "        "]) both(["  - id: a", "    on:", "      enter:", `${at}- wait_for_person # why`, "    name: A"], ["  - id: a", "    on:", "      enter:", `${at}- wait_for_person # why`, `${at}- start_agent`, "    name: A"]);
    assert.deepEqual(edited(["  - id: a", "    on: {}  # none"], act(true)), ["  - id: a", "    on:  # none", "      enter: [start_agent]"]);
  });
  check("whether a command may run again is written into its own action, in the form that has, and nowhere else", () => {
    const again = (on, at = 1) => ({ op: "again", step: "a", trigger: "enter", at, on });
    const list = (...command) => ["  - id: a", "    on:", "      enter:", "        # first", "        - run_command: { run: [a], timeout: 5 } # one", ...command, "        - start_agent", "  - id: b"];
    const both = (without, withIt) => {
      assert.deepEqual(edited(list(...without), again(true)), list(...withIt));
      assert.deepEqual(edited(list(...withIt), again(false)), list(...without));
      assert.deepEqual(edited(list(...withIt), again(true)), list(...withIt), "on already");
      assert.deepEqual(edited(list(...without), again(false)), list(...without), "off already");
    };
    both([`        - run_command: { run: ["x, }", 'y'], timeout: 9 }  # why`], [`        - run_command: { run: ["x, }", 'y'], timeout: 9, run_again_after_restart: true }  # why`]);
    both(["        - run_command: {run: [x]}"], ["        - run_command: {run: [x], run_again_after_restart: true}"]);
    both(["        - run_command:", "            run: [x] # what", "            timeout: 9", "            # a note"], ["        - run_command:", "            run: [x] # what", "            timeout: 9", "            run_again_after_restart: true", "            # a note"]);
    both(["        - run_command:", "            run:", "              - x"], ["        - run_command:", "            run:", "              - x", "            run_again_after_restart: true"]);
    // The key may stand anywhere, and `false` is no reason to write it twice.
    assert.deepEqual(edited(list("        - run_command: { run_again_after_restart: false, run: [x] }"), again(true)), list("        - run_command: { run: [x], run_again_after_restart: true }"));
    assert.deepEqual(edited(list("        - run_command:", "            run_again_after_restart: false # no", "            run: [x]"), again(true)), list("        - run_command:", "            run_again_after_restart: true # no", "            run: [x]"));
    const elsewhere = "the actions of enter are changed in the Text tab";
    refused(["  - id: a", "    on:", "      enter: [{run_command: {run: [x]}}]"], again(true, 0), elsewhere);
    refused(list("        - { run_command: { run: [x] } }"), again(true), elsewhere);
    refused(list("        - run_command: { run: [x],", "            timeout: 9 }"), again(true), elsewhere);
    refused(list("        - run_command: { run: [x] }"), again(true, 2), elsewhere);
    const m = { name: "", about: "", start: "a", steps: [{ id: "a", name: "A", category: "active", on: { enter: [{ run_command: { run: ["x"], timeout: 5 } }, { run_command: { run: ["y"], timeout: 5 } }] } }] };
    const after = wf.apply(m, again(true));
    assert.deepEqual(after.steps[0].on.enter.map((a) => a.run_command.run_again_after_restart), [undefined, true]);
    assert.deepEqual(wf.apply(after, again(false)), wf.apply(m, again(false)));
    assert.equal(m.steps[0].on.enter[1].run_command.run_again_after_restart, undefined, "the model given is not changed");
  });
  check("what is written in a form the picture does not change is refused, with where to change it", () => {
    const outcomes = "outcomes written on one line are changed in the Text tab";
    for (const o of [{ op: "outcome", step: "a", word: "go", to: "b" }, { op: "drop-outcome", step: "a", word: "go" }, { op: "rename-outcome", step: "a", word: "go", to: "on" }, { op: "rename-step", step: "a", to: "b" }]) {
      refused(["  - id: a", "    outcomes: {go: a}"], o, outcomes);
    }
    const start = { op: "action", step: "a", ...wf.STARTS, on: true };
    refused(["  - {id: a, name: A}"], { op: "remove", step: "a" }, "the step a is not written in the form this view changes");
    refused(["  - id: a", "    on: {enter: []}"], start, "triggers written on one line are changed in the Text tab");
    refused(["  - id: a", "    on:", "      enter: [{move_to: a}]"], start, "the actions of enter are changed in the Text tab");
  });
  check("a key may be the one behind a step's dash: when it goes, the next one takes its place", () => {
    assert.deepEqual(edited(["  - on_cap: a", "    id: b", "  - id: a"], { op: "remove", step: "a" }), ["  - id: b"]);
    assert.deepEqual(edited(["  - agent: bob", "", "    # who", "    id: a"], { op: "key", step: "a", key: "agent", value: "" }), ["", "    # who", "  - id: a"]);
    assert.deepEqual(edited(["  - on:", "      turn_end:", "      - move_to: b", "    id: a", "  - id: b"], { op: "remove", step: "b" }), ["  - id: a"]);
    assert.deepEqual(edited(["  - outcomes:", "      go: a", "    id: a"], { op: "action", step: "a", ...wf.STARTS, on: true }), ["  - outcomes:", "      go: a", "    id: a", "    on:", "      enter: [start_agent]"]);
  });
  check("a list may stand as deep as its key: what is added goes under it, and it goes with its key", () => {
    const list = ["  - id: a", "    on:", "      enter:", "      - start_agent"];
    assert.deepEqual(edited(list, { op: "action", step: "a", ...wf.FOLLOWS, on: true }), [...list, "      turn_end: [use_outcome]"]);
    assert.deepEqual(edited(["  - id: a", "    agent:", "    - x", "    name: A"], { op: "key", step: "a", key: "agent", value: "bob" }), ["  - id: a", "    agent: bob", "    name: A"]);
  });
  check("a text over several lines is the person's, whatever its lines look like: it goes whole, and nothing is written into it", () => {
    for (const text of [["    prompt: |", "      do it", "      # last"], ["    prompt: |2", "        do it", "      # last"], ["    prompt: \"do it", "      # last\""]]) {
      const file = ["  - id: a", ...text];
      assert.deepEqual(edited(file, { op: "key", step: "a", key: "prompt", value: "new" }), ["  - id: a", "    prompt: new"]);
      assert.deepEqual(edited(file, { op: "add", step: "b", name: "B", category: "done" }), [...file, "", "  - id: b", "    name: B", "    category: done"]);
    }
    assert.deepEqual(edited(["  - id: a", "    prompt: \"one", "    two: x\""], { op: "key", step: "a", key: "prompt", value: "new" }), ["  - id: a", "    prompt: new"], "a text in quotes need not be deeper than its key");
    const names = ["  - id: a", "    prompt: |", "      - {move_to: b}", "      - move_to: b"];
    assert.deepEqual(edited([...names, "  - id: b"], { op: "remove", step: "b" }), names);
    assert.deepEqual(edited([...names, "    outcomes:", "      go: b", "", "        # why", "  - id: b"], { op: "drop-outcome", step: "a", word: "go" }), [...names, "  - id: b"], "a comment left behind would be read as the text's");
  });
  check("an apostrophe inside a value starts no quotes: the comment after it stays", () => {
    assert.deepEqual(edited(["  - id: a", "    name: It's here # note"], { op: "key", step: "a", key: "name", value: "New" }), ["  - id: a", "    name: New # note"]);
    assert.deepEqual(edited(["  - id: a", "    name: 'It''s # here' # note"], { op: "key", step: "a", key: "name", value: "New" }), ["  - id: a", "    name: New # note"]);
    assert.deepEqual(edited(["  - id: a", "    name: \"two", "      lines\" # note"], { op: "key", step: "a", key: "name", value: "New" }), ["  - id: a", "    name: New # note"]);
  });
  check("the first step can be added to a list written empty, and the last one taken away", () => {
    const first = { op: "add", step: "a", name: "A", category: "done" }, file = "steps:  # none\n  - id: a\n    name: A\n    category: done\n";
    assert.equal(wf.edit("steps: []  # none\n", first), `start: a\n${file}`);
    assert.equal(wf.edit(`start: a\n${file}`, { op: "remove", step: "a" }), "steps:  # none\n");
    assert.throws(() => wf.edit("steps: [{id: b}]\n", first), (e) => e.message === "steps written on one line are changed in the Text tab");
  });
  check("a file with Windows line ends keeps them, in what is written too, and the mark some editors put first", () => {
    assert.equal(wf.edit("\uFEFFname: W\nsteps:\n  - id: a\n", { op: "top", key: "name", value: "N" }), "\uFEFFname: N\nsteps:\n  - id: a\n");
    const file = "start: a\r\nsteps: # all\r\n  - id: a\r\n    name: A # one\r\n";
    assert.equal(wf.edit(file, { op: "key", step: "a", key: "name", value: "B" }), file.replace("A #", "B #"));
    assert.equal(wf.edit(file, { op: "outcome", step: "a", word: "go", to: "a" }), `${file}    outcomes:\r\n      go: a\r\n`);
  });
  check("an arrow written on one line, which this view does not change, keeps the step it leads to", () => {
    for (const o of [{ op: "remove", step: "b" }, { op: "rename-step", step: "b", to: "c" }]) {
      refused(["  - id: a", "    outcomes: {ok: b}", "  - id: b"], o, "outcomes written on one line are changed in the Text tab");
      refused(["  - {id: a, outcomes: {ok: b}}", "  - id: b"], o, "steps written on one line are changed in the Text tab");
    }
    assert.deepEqual(edited(["  - id: a", "  - id: b", "    outcomes: {again: b}"], { op: "remove", step: "b" }), ["  - id: a"], "its own arrows go with it");
  });
  check("a move is changed where the step's actions have it, not where a text or a comment speaks of one", () => {
    const said = ["  - id: a", "    prompt: \"Write {move_to: b} to go on\" # {move_to: b}", "    on:", "      enter: [{run_command: \"echo {move_to: b}\"}] # was {move_to: b}"];
    assert.deepEqual(edited([...said, "  - id: b"], { op: "remove", step: "b" }), said);
    assert.deepEqual(edited([...said, "  - id: b"], { op: "rename-step", step: "b", to: "c" }), [...said, "  - id: c"]);
    const echo = (rest) => ["  - id: a", "    on:", `      enter: [{run_command: "echo [a, ]"}${rest}]`];
    assert.deepEqual(edited([...echo(", {move_to: b}"), "  - id: b"], { op: "remove", step: "b" }), echo(""), "only the comma of the move goes with it");
    const on = (list) => ["  - id: a", "    on:", "      enter: [start_agent]", `      turn_end: ${list}`];
    assert.deepEqual(edited([...on("[ {\"move_to\": \"b\"} ]"), "  - id: b"], { op: "remove", step: "b" }), on("").slice(0, 3));
    assert.deepEqual(edited([...on("[{\"move_to\": \"b\"}, { move_to: b }]"), "  - id: b"], { op: "rename-step", step: "b", to: "c" }), [...on("[{\"move_to\": c}, { move_to: c }]"), "  - id: c"]);
  });
  check("a key at the top may be in quotes, or have a space before its colon", () => {
    assert.equal(wf.edit("\"name\": W\nstart : a\n'steps':\n  - id: a\n", { op: "top", key: "name", value: "N" }), "\"name\": N\nstart : a\n'steps':\n  - id: a\n");
    assert.equal(wf.edit("start : a\n'steps':\n  - id: a\n", { op: "rename-step", step: "a", to: "b" }), "start : b\n'steps':\n  - id: b\n");
  });
  check("a value of more than one line keeps the comment after it when it is replaced", () => {
    for (const about of [["    about: one", "      two # why"], ["    about: [a,", "      b] # why"]]) assert.deepEqual(edited(["  - id: a", ...about], { op: "key", step: "a", key: "about", value: "x" }), ["  - id: a", "    about: x # why"]);
  });
  check("a value on the line under its key, or a move over several lines, is refused where a change would miss it", () => {
    const below = (key) => `a value on the line under ${key} is changed in the Text tab`, gone = { op: "remove", step: "b" };
    refused(["  - id: a", "    on_cap:", "      b", "  - id: b"], gone, below("on_cap"));
    refused(["  - id: a", "    outcomes:", "      ok:", "        b", "  - id: b"], gone, below("ok"));
    refused(["  - id: a", "    outcomes:", "      {ok: b}", "  - id: b"], gone, below("outcomes"));
    refused(["  - id: a", "    on:", "      enter:", "        [start_agent]"], { op: "action", step: "a", ...wf.STARTS, on: false }, below("enter"));
    assert.throws(() => wf.edit("start:\n  b\nsteps:\n  - id: b\n", gone), (e) => e.message === below("start"));
    assert.throws(() => wf.edit("steps:\n  [{id: b}]\n", { op: "add", step: "a", name: "A", category: "done" }), (e) => e.message === "steps written on one line are changed in the Text tab");
    for (const move of [["      -", "        move_to: b"], ["      - {move_to:", "          b}"]]) refused(["  - id: a", "    on:", "      enter:", ...move, "  - id: b"], gone, "a move_to written over several lines is changed in the Text tab");
    for (const moves of [["        {move_to: b}"], ["        {move_to: b},", "        # or", "        {move_to: b}"]]) {
      refused(["  - id: a", "    on:", "      enter: [", ...moves, "      ]", "  - id: b"], gone, "triggers written on one line are changed in the Text tab");
    }
    refused(["  - id: a", "    on: {enter: [{move_to: b}]}", "  - id: b"], gone, "triggers written on one line are changed in the Text tab");
    for (const text of [" steps:\n   - id: a\n", "{steps: [{id: a}]}\n"]) assert.throws(() => wf.edit(text, { op: "top", key: "name", value: "N" }), (e) => e instanceof wf.FlowForm && e.message.startsWith("a file that is indented as a whole"));
  });
  check("of two steps with one id, a change is made to the first, in the text and in the model", () => {
    const m = { name: "", about: "", start: "", steps: [{ id: "a", name: "1" }, { id: "a", name: "2" }] };
    assert.deepEqual(edited(["  - id: a", "    name: 1", "  - id: a", "    name: 2"], { op: "remove", step: "a" }), ["  - id: a", "    name: 2"]);
    assert.deepEqual(wf.apply(m, { op: "remove", step: "a" }).steps.map((s) => s.name), ["2"]);
    assert.deepEqual(wf.apply(m, { op: "rename-step", step: "a", to: "b" }).steps.map((s) => s.id), ["b", "a"]);
  });
  check("an outcome's word may be in quotes, and have a colon in it", () => {
    for (const word of ["\"a: b\"", "'a: b'"]) {
      assert.deepEqual(edited(["  - id: a", "    outcomes:", `      ${word}: a # back`], { op: "rename-outcome", step: "a", word: "a: b", to: "go" }), ["  - id: a", "    outcomes:", "      go: a # back"]);
    }
    assert.deepEqual(edited(["  - id: a", "    outcomes:", "      a:b: a", "      no: a"], { op: "drop-outcome", step: "a", word: "a:b" }), ["  - id: a", "    outcomes:", "      no: a"]);
  });
  // Files and changes by chance (workflow_files.mjs), with a YAML reader that knows nothing of the page's.
  check("whatever the file, a change leaves one that says what the picture says, with every other line's comment, or is refused", () => {
    const read = (text) => { const doc = yaml.parseDocument(text); if (doc.errors.length) throw doc.errors[0]; return { ...doc.toJS(), steps: doc.toJS().steps ?? [] }; };
    // Values as text and without those that say nothing, so that what the page has as `undefined` is what a file leaves out.
    const saysNothing = (x) => x === "" || (typeof x === "object" && !Array.isArray(x) && !Object.keys(x).length);
    const bare = (x) => Array.isArray(x) ? x.map(bare) : x && typeof x === "object" ? Object.fromEntries(Object.entries(x).map(([k, v]) => [k, bare(v)]).filter(([, v]) => !saysNothing(v))) : String(x ?? "");
    const takesAway = (o) => o.op === "remove" || o.op === "drop-outcome" || o.on === false || (o.op === "key" && (o.value ?? "") === "");
    const { file, changeTo } = workflowFiles(1);
    let made = 0, all = 0;
    for (let n = 0; n < 700; n++) {
      let text = file();
      for (let i = 0; i < 4; i++) {
        const doc = read(text), o = changeTo(doc), before = text;
        all++;
        try { text = wf.edit(text, o); } catch (e) { if (e instanceof wf.FlowForm) continue; throw e; }
        made++;
        const seen = `${JSON.stringify(o)} made\n${before}\n---- into\n${text}\n----`;
        let after;
        try { after = read(text); } catch (e) { assert.fail(`${seen}\nwhich is broken: ${e.message}`); }
        assert.deepEqual(bare(after), bare(wf.apply({ name: "", about: "", start: "", ...doc }, o)), seen);
        if (!takesAway(o)) for (const [note] of before.matchAll(/# note \d+\./g)) assert.ok(text.includes(note), `${seen}\nwithout ${note}`);
        if (before.includes("\r\n")) assert.ok(!/[^\r]\n/.test(text), `${seen}\nwith two kinds of line ends`);
      }
    }
    assert.ok(made > all * 0.8, `only ${made} of ${all} changes were made`);
  });
  check("a change to the model says what the same change to the text does, and leaves the model it was given as it was", () => {
    const freeze = (x) => { if (x && typeof x === "object") { Object.values(x).forEach(freeze); Object.freeze(x); } return x; };
    const a = { id: "a", name: "A", category: "active", on_cap: "b", stall_after: "3d", on_stall: "b", outcomes: { go: "b", no: "a" }, on: { enter: ["start_agent", { move_to: "b" }], turn_end: [{ move_to: "b" }], comment: [] } };
    const m = freeze({ name: "N", about: "", start: "b", steps: [a, { id: "b", name: "B", category: "done" }] });
    const after = (o) => JSON.parse(JSON.stringify(wf.apply(m, o)));
    assert.deepEqual(after({ op: "remove", step: "b" }), { name: "N", about: "", start: "a", steps: [{ id: "a", name: "A", category: "active", outcomes: { no: "a" }, on: { enter: ["start_agent"], comment: [] } }] });
    const renamed = after({ op: "rename-step", step: "b", to: "c" });
    assert.equal(JSON.stringify(renamed), JSON.stringify(m).replaceAll("\"b\"", "\"c\""), "every place that names it");
    assert.deepEqual(Object.keys(after({ op: "rename-outcome", step: "a", word: "go", to: "on" }).steps[0].outcomes), ["on", "no"], "a renamed word keeps its place");
    assert.deepEqual(after({ op: "action", step: "a", ...wf.FOLLOWS, on: true }).steps[0].on.turn_end, [{ move_to: "b" }, "use_outcome"]);
    assert.equal(after({ op: "key", step: "a", key: "on_cap", value: "" }).steps[0].on_cap, undefined);
    assert.equal(wf.apply(m, { op: "top", key: "id", value: "x" }), m, "a file's id is not the model's");
  });
  // What the form says of a step: whether an agent starts by itself, or an item waits for ever.
  await load("workflows", { "@tanstack/react-query": none("useQuery"), "./api": none("api", "at"), "./query": none("queryClient"), "./route": none("place"), "./soon": none("useLiveReread") });
  const form = await load("stepWords", { "../../lib/workflows": 'export * from "./workflows.mjs";', "../../lib/workflowText": 'export * from "./workflowText.mjs";' }, "src/pages/workflows");
  const step = (more = {}) => ({ id: "check", name: "Check", category: "active", ...more });
  const starts = { enter: ["start_agent"] }, both = { ...starts, turn_end: ["use_outcome"] };
  check("the form says whether a step starts its agent, by its name or the item's own, and warns where nothing starts the one it names", () => {
    const said = (more) => { const { idle, words } = form.startsHint(step(more), form.agentNameOf(step(more), [{ value: "mia", label: "Mia" }])); return [idle, words]; };
    assert.deepEqual(said({ agent: "mia", on: starts }), [false, "It is given the step's prompt and the item."]);
    assert.deepEqual(said({ on: starts }), [false, "With no agent picked, the item's own agent starts, with the step's prompt."]);
    assert.deepEqual(said({}), [false, "Off: an item here waits for you."]);
    assert.deepEqual(said({ agent: "mia" }), [true, "Off, so nothing starts Mia here: an item that comes in waits until you write to it."]);
    assert.match(said({ agent: "gone" })[1], /nothing starts gone here/, "an agent that is not listed is called by its id");
    assert.match(said({ prompt: "check.md" })[1], /nothing starts an agent here/);
  });
  check("the form says whether the outcome is followed or the person chooses", () => {
    assert.equal(form.followsHint(step({ on: both })), "The agent is told the outcome words below and ends with one; the item goes where it leads. No word, and the item waits for you.");
    assert.equal(form.followsHint(step({ on: starts })), "Off: when its turn ends the item stays here, and you choose an outcome.");
  });
  check("a switch stands only for an action that is all its list holds, and every other list is shown in words", () => {
    const shown = (more) => [form.switchesOf(step(more)).map((a) => a.action), form.listsOf(step(more)).map(([trigger]) => trigger)];
    assert.deepEqual(shown({}), [["start_agent", "use_outcome"], []]);
    assert.deepEqual(shown({ on: both }), [["start_agent", "use_outcome"], []]);
    assert.deepEqual(shown({ on: { enter: ["start_agent", "run_check"], comment: ["start_agent"] } }), [["use_outcome"], ["enter", "comment"]]);
    assert.deepEqual(shown({ category: "done", on: both }), [[], ["enter", "turn_end"]], "a final step has no switch");
    assert.deepEqual([{ on: both }, { on: { comment: ["start_agent"] } }, {}, { category: "done", on: both }].map((more) => form.agentWorks(step(more))), [true, true, false, false]);
  });
  check("the form says what an agent still knows when it comes back, and that one which reads its own work does", () => {
    assert.equal(form.anewHint(step({ conversation: "new" })), "It is told the item again and remembers nothing of its earlier turns.");
    for (const access of ["read", "try"]) assert.equal(form.anewHint(step({ access })), "Off: after another agent's turn it starts a new one by itself.");
    assert.equal(form.anewHint(step()), "Off: when an item comes back within an hour, the agent that wrote the work still knows it.");
    const write = { id: "write", name: "Write", category: "active", agent: "mia", on: starts, outcomes: { ready: "check" } };
    const note = (more) => { const s = step({ agent: "mia", access: "read", on: both, ...more }); return form.ownWorkNote(s, [write, s]); };
    assert.equal(note({}), "The same agent works in “Write”, so here it reads its own work, in the same conversation. Pick another agent for a fresh look.");
    assert.equal(note({ access: "try", conversation: "new" }), "The same agent works in “Write”, so here it reads its own work. Pick another agent for a fresh look.");
    for (const more of [{ agent: "jon" }, { access: undefined }]) assert.equal(note(more), "");
  });
  check("the check beside an agent is offered where it only reads and its outcome is followed, or where one is there already", () => {
    const offered = (more) => form.besideOf(step({ on: both, ...more })).offered;
    assert.deepEqual([{ access: "read" }, { access: "read", on: starts }, { access: "try" }, {}, { beside: ["run_check"] }].map(offered), [true, false, false, false, true]);
    const { full, quick } = form.besideOf(step({ beside: ["run_quick_check"] }));
    assert.deepEqual([full, quick], [false, true]);
  });
  check("the form says where an item goes after a check or a quick check beside its agent, with a word that stops the other and with none", () => {
    const hints = (check, stop_rest_on) => { const s = step({ beside: check && [check], stop_rest_on }); return [form.besideHint(s), form.settlesHint(s)]; };
    const failed = "If the check failed, it goes where the outcome “failed” leads; if it passed, where the agent's outcome leads.";
    const found = "If the quick check found something, it goes where the outcome “found” leads; if it found nothing, where the agent's outcome leads. It does not stand for the project's check, which runs when the project's settings say.";
    const none = (word) => `None picked: both always run to their end. Pick a word that decides alone, such as “${word}”, to save the rest of the time and its cost.`;
    const stops = "As soon as the check or the agent says one of these, the item goes on. The other one is stopped, and what it would have said is not known.";
    assert.equal(hints()[0], "Off: only its agent works here.");
    assert.deepEqual(hints("run_check"), [`The item goes on once both have ended. ${failed}`, none("failed")]);
    assert.deepEqual(hints("run_check", ["failed"]), [`The item goes on once both have ended, or at a word picked below. ${failed}`, stops]);
    assert.deepEqual(hints("run_quick_check"), [`The item goes on once both have ended. ${found}`, none("found")]);
    assert.deepEqual(hints("run_quick_check", ["found"]), [`The item goes on once both have ended, or at a word picked below. ${found}`, stops]);
    assert.deepEqual([[["a"], "b"], [["a", "b"], "a"], [["a"], "a"], [undefined, "a"]].map(([now, word]) => form.settlesAfter(step({ stop_rest_on: now }), word)), [["a", "b"], ["b"], undefined, ["a"]]);
  });
  check("each kind of action is said in words, and one the form does not know as the file has it", () => {
    const said = (a) => form.actionWords(a, form.nameIn([step()]));
    for (const [action, words] of [["start_agent", "start the step's agent"], ["use_outcome", "follow the outcome that was reported"], ["wait_for_person", "wait for you"],
      ["run_check", "wait for the project's check, and follow what it says"], ["run_quick_check", "wait for the project's quick check, and follow what it says"], ["send_post", "send_post"],
      [{ move_to: "check" }, "move to Check"], [{ move_to: "gone" }, "move to gone"], [{ run_command: { run: ["make", "test"], timeout: 60 } }, "run “make test” (at most 60 s)"], [{ run_command: { run: ["make"] } }, "run “make”"],
      [{ create_items: [{ title: "Draft" }, {}] }, "make 2 items: Draft"], [{ create_items: [{}] }, "make 1 item"], [{ send_post: 1 }, '{"send_post":1}']]) assert.equal(said(action), words);
    const known = readFileSync(join(app, "../src/workflows/mod.rs"), "utf8").match(/const TRIGGERS: \[&str; \d+\] = \[([^\]]+)\]/)[1].match(/\w+/g);
    assert.deepEqual(Object.keys(form.TRIGGERS).sort(), known.sort(), "every moment the program knows has words");
  });
  check("what else a step does is said as names and words, its agent's access only where the form does not ask for it", () => {
    const steps = [step(), { id: "ask", name: "Ask", category: "waiting" }];
    assert.deepEqual(form.factsOf(step({ access: "read", show: ["diff", "weather"], independent_of: ["ask"], max_visits: 3, on_cap: "ask", stall_after: "3d", on_stall: "ask" }), steps), [
      ["Its agent", "Only reads it"], ["Its agent is also shown", "the change, weather"], ["Done by another agent and model than", "Ask"],
      ["At most", "3 tries, counted from your last decision", "figures"], ["Then it goes to", "Ask"], ["After 3d with nothing running", "it goes to Ask"]]);
    assert.equal(form.factsOf(step({ max_visits: 1 }), steps)[0][1], "1 try, counted from your last decision");
    assert.deepEqual(form.factsOf(step({ access: "try", on: starts }), steps), []);
  });
  const triggers = await load("triggerRules", { "@/lib/chats": "export const isChatProject = (st, id) => st?.chats_project === id;", "@/lib/words": 'export * from "./words.mjs";' }, "src/pages");
  check("only what a webhook made and nobody let go waits for you, in the organization of its project", () => {
    const st = { chats_project: 9, projects: [{ id: 1, name: "Shop", path: "/shop", org: "acme" }, { id: 2, name: "Site", path: "/site" }, { id: 9, name: "Chats", path: "/chats" }] };
    const there = triggers.projectsOf(st), held = { id: 5, title: "Broken", source: "hook:inbox", project_id: 1, state: "new", flow: { waiting: "held" } };
    assert.deepEqual(there.map((p) => [p.id, p.org]), [[1, "acme"], [2, "default"]]);
    const tasks = [held, { ...held, id: 6, state: "discarded" }, { ...held, id: 7, flow: {} }, { ...held, id: 8, source: "page" }, { ...held, id: 10, project_id: 4 }];
    assert.deepEqual(triggers.heldOf({ ...st, tasks }, there).map((t) => [t.id, t.org]), [[5, "acme"], [10, "default"]]);
    assert.deepEqual([{ org: "own", project: "/shop" }, { org: "", project: "/shop" }, { org: "", project: "/gone" }].map((h) => triggers.hookOrg(h, there)), ["own", "acme", "default"]);
  });
  check("before a schedule runs the person is told whether its item starts or waits", () => {
    const asked = (lands) => triggers.runAsk({ title: "Post", workflow: "w", project: "blog", project_id: null, lands }, []).body;
    assert.match(asked({ name: "To do", then: "nothing" }), /^It makes one item in blog on the workflow w, .* It waits in To do until someone moves it\.$/);
    assert.match(asked({ name: "Write", then: "starts" }), / It is made in Write, which then does what it says\.$/);
    assert.match(asked(), / It is made in the workflow’s first step, which then does what it says\.$/);
  });
  const budget = await load("budgetRules", {}, "src/pages");
  check("a budget's form says what it counts as the server does, and sends of one that is there only what was changed", () => {
    const b = { id: "b", measure: "usd", limit: 50, period: "month", tz: null, warn_at: 80 };
    for (const scope of ["item", "account:claude", "org:acme", "workspace:acme/web", "project:/srv/a:b", "workflow:acme/triage"]) {
      const f = budget.formOf({ ...b, scope }, "default");
      assert.equal(budget.newOf(f).scope, scope);
      assert.equal(budget.changedOf(f, f), null);
      assert.deepEqual(budget.changedOf(f, { ...f, limit: " 60 ", id: "other" }), { limit: "60" });
    }
    const begun = (begin) => budget.newOf(budget.startOf(null, "acme", begin, [{ id: 3, path: "/shop" }])).scope;
    assert.deepEqual([{ workspace: "web" }, { project: 3 }].map(begun), ["workspace:acme/web", "project:/shop"]);
  });
  check("a budget's form names what is missing, and what an account's program cannot count", () => {
    const f = budget.formOf(null, "acme"), none = { usd: null, tokens: null, usd_refused: false, tokens_refused: false }, usd = { ...none, usd: "no price", usd_refused: true };
    for (const kind of ["account", "workflow", "workspace", "project"]) assert.deepEqual(budget.missingIn({ ...f, scopeKind: kind }), { [kind]: `Choose the ${kind} it counts.`, limit: "Say how much: a number above 0." });
    assert.deepEqual(budget.missingIn({ ...f, scopeKind: "item", limit: "5" }), {});
    assert.deepEqual([[usd, false], [usd, true], [none, false]].map(([cannot, editing]) => budget.withAccount(f, "pi", cannot, editing).measure), ["turns", "usd", "usd"]);
    assert.deepEqual(budget.cannotWords("usd", usd, "Pi"), { refused: true, words: "Pi cannot be counted in dollars: no price. Count its turns or tokens instead." });
    assert.deepEqual(budget.cannotWords("tokens", { ...none, tokens: "it says none" }, "Pi"), { refused: false, words: "Pi may not report tokens: it says none. A budget in turns always counts." });
    for (const m of ["tokens", "turns"]) assert.equal(budget.cannotWords(m, usd, "Pi"), null);
    assert.deepEqual(budget.withGone("old", [{ value: "a", label: "A" }]).map((o) => o.value), ["a", "old"]);
  });
  const now = 1_800_000_000;
  check("a short age is said in the fewest letters, and a missing time says nothing", () => {
    assert.deepEqual([0, 59, 60, 3599, 3600, 86399, 86400 * 3].map((d) => time.ago(now - d, now)), ["0s", "59s", "1m", "59m", "1h", "23h", "3d"]);
    assert.equal(time.ago(now + 30, now), "0s", "a time still to come");
    assert.equal(time.ago(undefined, now), "");
    assert.equal(time.ago(0, now), "");
  });
  check("a length of time is as the working line has it under an hour, then hours and minutes, and days from two on", () => {
    assert.deepEqual([0, 59, 245, 3599, 3600, 45_700, 2 * 86400 - 1, 2 * 86400, 3 * 86400 + 5].map(time.longWords),
      ["0s", "59s", "4m 05s", "59m 59s", "1h 00m", "12h 41m", "47h 59m", "2 days", "3 days"]);
  });
  check("what a task waited for is said on its page in the command's words, for every reason the server gives", () => {
    const read = (file) => readFileSync(join(app, file), "utf8");
    const between = (text, from, to) => text.split(from)[1].split(to)[0];
    const keys = [...between(read("../src/engine/task_times.rs"), "fn word(self)", "\n    }\n").matchAll(/Why::\w+ => "(\w+)"/g)].map((m) => m[1]).sort();
    const command = Object.fromEntries([...between(read("../src/task_cli/said.rs"), "fn waited_for(", "\n}\n").matchAll(/"(\w+)" => "([^"]+)"/g)].map((m) => [m[1], m[2]]));
    const page = Object.fromEntries([...between(read("src/task/TimesCard.tsx"), "const WAITS", "\n};").matchAll(/^ {2}(\w+): "([^"]+)",$/gm)].map((m) => [m[1], m[2]]));
    assert.ok(keys.length > 10, `only ${keys.length} found`);
    assert.deepEqual(Object.keys(page).sort(), keys);
    assert.deepEqual(page, command);
  });
  check("how far a time is, in words, either way", () => {
    assert.equal(time.rel(now - 30, now), "just now");
    assert.equal(time.rel(now + 30, now), "in under a minute");
    assert.equal(time.rel(now - 300, now), "5 min ago");
    assert.equal(time.rel(now + 3 * 3600 + 20 * 60, now), "in 3 h 20 min");
    assert.equal(time.rel(now - 3 * 86400, now), "3 days ago");
  });
  check("when a quota starts again is a date and time, with how far off it is only when that is soon", () => {
    const iso = (ts) => new Date(ts * 1000).toISOString();
    for (const soon of [now + 7800, iso(now + 7800)]) assert.equal(time.resetWords(soon, now), `${time.dateTime(now + 7800)}, in 2 h 10 min`);
    for (const far of [now + 5 * 86400, now - 60]) assert.equal(time.resetWords(iso(far), now), time.dateTime(far));
    assert.equal(time.resetWords("next week", now), "next week");
  });
  check("the page names a new agent's file as the server does", () => {
    // The names of `a_name_becomes_a_file_name` in agent_files.rs.
    for (const [name, id] of [["  Docs / Writer (v2) ", "docs-writer-v2"], ["Müller", "muller"], ["MU\u0308LLER & Söhne", "muller-sohne"], ["Café Éclair", "cafe-eclair"],
      ["Große Straße", "grosse-strasse"], ["Łódź, Þórður", "lodz-thordur"], ["İstanbul Çağrı", "istanbul-cagri"], ["Việt Nam", "viet-nam"], ["Ö", "o"], ["Tabəla", "tabla"], ["日本語 docs", "docs"], ["日本語", ""]]) assert.equal(words.idFrom(name), id, name);
    // Every letter the server's table has, one by one.
    const table = readFileSync(join(app, "../src/agent_files.rs"), "utf8").match(/const PLAIN_LETTERS[^=]*= \[([^;]*)\];/)[1];
    const rows = [...table.matchAll(/\("([a-z]+)", "([^"]+)"\)/g)];
    assert.ok(rows.length > 20);
    for (const [, plain, all] of rows) for (const c of all) assert.equal(words.idFrom(c), plain, c);
  });
  const figures = await load("figures", {});
  check("a budget is called by what it counts, with the names a person gave", () => {
    const b = { measure: "usd", limit: 50, period: "month" };
    assert.equal(figures.budgetWords({ ...b, scope: "account:claude", name: "Work" }), "the budget for the account Work, $50.00 a month");
    assert.equal(figures.budgetWords({ ...b, scope: "account:work-2", name: "Work", beside: "work-2" }), "the budget for the account Work (work-2), $50.00 a month");
    assert.equal(figures.budgetWords({ ...b, scope: "workflow:default/triage", name: "Sort the post" }), "the budget for the workflow Sort the post, $50.00 a month");
    assert.equal(figures.budgetWords({ ...b, scope: "item" }), "the budget for each work item, $50.00 a month");
  });
  check("a cost says what it is, and why a turn's is not known", () => {
    assert.match(figures.costWords("$0.17", [""]), /reported, not a bill\. With a plan/);
    assert.equal(figures.costWords("not known", ["your server names no price", "", "your server names no price"]), "No cost is known: your server names no price.");
    assert.equal(figures.costWords("not known", []), "The agent's program did not say what it cost.");
    assert.match(figures.costWords("$0.17, and 1 turn not known", ["your server names no price"]), /reported, not a bill\. Some turns are not in it: your server names no price\.$/);
    const spend = figures.taskCost({ sessions: [{ cost_usd: 1 }], turns: [], searches: [{ state: "done", cost_usd: 0.5 }, { state: "failed", cost_usd: null }, { state: "running", cost_usd: null }] });
    assert.equal(spend, "$1.50, and 1 search not known");
    assert.match(figures.costWords(spend, ["cut"]), /Some searches are not in it: cut\.$/);
    // One turn and one search both not known: the words name both.
    const both = figures.taskCost({ sessions: [{ cost_usd: 1 }], turns: [{ state: "done", cost_usd: null }], searches: [{ state: "done", cost_usd: null }] });
    assert.equal(both, "$1.00, and 1 turn and 1 search not known", "case 6");
    assert.match(figures.costWords(both, ["cut"]), /Some turns and searches are not in it: cut\.$/, "case 7");
    // One turn running and one search done: the running turn is not missing, the search is.
    const withRunning = figures.taskCost({ sessions: [{ cost_usd: 2 }], turns: [{ state: "running", cost_usd: null }], searches: [{ state: "done", cost_usd: null }] });
    assert.equal(withRunning, "$2.00, and 1 search not known", "case 8");
    assert.match(figures.costWords(withRunning, ["cut"]), /Some searches are not in it: cut\.$/, "case 9");
  });
  check("a title made of a long prompt ends with a whole word", () => {
    assert.equal(words.titleFrom("  Fix it.\nMore.  "), "Fix it.");
    const long = "Read the campaign brief and turn its three ideas for the first email into subject-lines that fit a phone";
    assert.equal(words.titleFrom(long), "Read the campaign brief and turn its three ideas for the first email into…");
    const one = `See ${"x".repeat(120)}`;
    assert.equal(words.titleFrom(one), `${one.slice(0, 79)}…`);
    assert.equal(words.titleFrom(`${"あ".repeat(78)}😀😀`), `${"あ".repeat(78)}…`, "no half of a sign is left");
    const exact = "a".repeat(80);
    assert.equal(words.titleFrom(exact), exact);
  });
  check("local shortens only paths inside a session's work copy, never a look-alike outside it", () => {
    globalThis.__testHome = "/opt/a/data";
    try {
      assert.equal(words.local("/opt/a/data/sessions/s1/work/shopping-list.md"), "shopping-list.md");
      assert.equal(words.local("/opt/a/data/sessions/s12/work/notes/plan.txt"), "notes/plan.txt");
      assert.equal(words.local("/opt/a/data/sessions/s1/work"), "");
      assert.equal(words.local("cat /opt/a/data/sessions/s3/work/a.md > /opt/a/data/sessions/s3/work/b.md"), "cat a.md > b.md");
      assert.equal(words.local("echo hi >/opt/a/data/sessions/s1/work/a.txt"), "echo hi >a.txt");
      assert.equal(words.local("make 2>/opt/a/data/sessions/s1/work/err.log"), "make 2>err.log");
      assert.equal(words.local("cat </opt/a/data/sessions/s1/work/a"), "cat <a");
      assert.equal(words.local("[/opt/a/data/sessions/s1/work/a.md]"), "[a.md]");
      assert.equal(words.local("first\\n/opt/a/data/sessions/s1/work/a.md"), "first\\na.md");
      for (const kept of [
        "/opt/a/data/sessions/s1/workshop",
        "/opt/a/data/sessions/s1/work2/secret.txt",
        "/opt/a/data/sessions/s1/work-other/secret.txt",
        "/opt/a/data/sessions/s1/work_old/secret.txt",
        "/opt/a/data/sessions/s1/work.bak/secret.txt",
        "/opt/a/data/sessions/s1/home/x",
        "/opt/a/data/sessions/sx/work/y",
        "/srv/outside/secret.txt",
      ]) assert.equal(words.local(kept), kept, kept);
    } finally {
      delete globalThis.__testHome;
    }
  });
  check("an item merged or discarded by hand after its workflow flagged it, or asked, no longer waits on the person", () => {
    const flagged = JSON.stringify({ waiting: "flagged", why: "the step's agent did not start" });
    const move = { who: "you", why: "decide", words: "" };
    assert.equal(words.stageOf({ state: "idle", flow: flagged, move }), "yours", "open and flagged, it waits on the person");
    assert.equal(words.stageOf({ state: "new", flow: JSON.stringify({ waiting: "asked" }), move }), "yours", "asked before its first turn too");
    assert.equal(words.stageOf({ state: "merged", flow: flagged }), "finished");
    assert.equal(words.stageOf({ state: "discarded", flow: JSON.stringify({ waiting: "asked" }) }), "other");
  });
  check("a task at rest is the person's only where the server says so", () => {
    const at = (who, why, more = {}) => ({ state: "idle", move: { who, why, words: "" }, ...more });
    assert.equal(words.stageOf(at("you", "ready")), "yours");
    assert.equal(words.stageOf(at("you", "answer")), "answer");
    assert.equal(words.stageOf(at("maker", "ready")), "maker");
    // Put away by the person, or waiting for the tasks it made: nobody's, whatever else its row says.
    for (const t of [at("", "ready"), at("", "answer"), at("", "waits_for_items"), at("", "decide", { flow: { waiting: "flagged" } }), at("", "sent_back", { finish_line: { state: "left", kind: "check" } })]) assert.equal(words.stageOf(t), "rest", JSON.stringify(t));
    assert.equal(words.atRestWords(at("", "waits_for_items")), "waits for the tasks it made");
    assert.equal(words.atRestWords(at("", "ready")), "at rest");
    assert.equal(words.stageOf(at("", "working")), "busy");
  });
  check("each word the server can say of where a task stands has its stage on the page, and no other word has one", () => {
    const read = (file) => readFileSync(join(app, "../src/engine", file), "utf8");
    const part = (text, from, to) => { assert.ok(text.includes(from), `${from} is not there any more`); return text.split(from)[1].split(to)[0]; };
    const all = (text, ...forms) => forms.flatMap((form) => [...text.matchAll(form)].map((m) => m[1]));
    const word = /"(\w+)"/g, whose = read("whose_move.rs"), maker = read("maker.rs");
    const said = [
      all(part(read("standing.rs"), "fn word_for(", "fn choice_waits("), /Ok\("(\w+)"\)/g, /=> "(\w+)",/g, /\{ "(\w+)" \}/g),
      // The two places that put another word in its stead, and the lists of those that wait for somebody.
      [...part(whose, "fn whose_move(", "fn rest_since(").matchAll(/let word = match[\s\S]*?\};/g)].flatMap((m) => all(m[0], /=> "(\w+)"/g)),
      all(part(whose, "const STOPS: &[&str] = &[", "];"), word), all(part(whose, "const TURN: &[&str] = &[", "];").replace(/\/\/.*/g, ""), word),
      all(whose, /nobody\("(\w+)"\)/g),
      all(part(maker, "fn word_of_files(", "\n    }\n"), word), all(maker, /const ANSWER: &str = "(\w+)"/g),
      all(part(read("attempts_row.rs"), "fn say_choice(", "\n}\n"), /said\["why"\] = json!\("(\w+)"\)/g),
    ];
    said.forEach((some, i) => assert.ok(some.length, `no word was found in place ${i + 1}`));
    const server = new Set(said.flat()), page = Object.keys(words.STAGE_OF);
    for (const known of ["finishing", "finished", "in_line", "choice", "line_stands", "ready", "answer", "choose"]) assert.ok(server.has(known), `${known} is not read from the source`);
    assert.deepEqual([...server].filter((w) => !page.includes(w)), [], "the server says a word the page has no stage for: give the word its stage in the table (STAGE_OF in lib/words.ts)");
    assert.deepEqual(page.filter((w) => !server.has(w)), [], "the table (STAGE_OF in lib/words.ts) has a word the server never says: take it out, or give the word its stage in the table under its new name");
  });
  check("a word the page does not know is never guessed at, whatever else the task's row says", () => {
    for (const why of ["", "a_new_word"]) for (const more of [{}, { last_turn: { state: "failed" } }, { waits: { for: "restart" } }, { state: "working" }]) assert.equal(words.stageOf({ state: "idle", move: { who: "you", why, words: "" }, ...more }), "other", `${why} ${JSON.stringify(more)}`);
  });
  check("the page and the server name the same of one task: what goes on by itself before what is left to the person", () => {
    const pull = { state: "online", kind: "" }, still = { ...pull, still: true }, over = { ...still, kind: "closed" }, flagged = { waiting: "flagged" }, failed = { state: "failed" }, limit = { for: "limit" };
    const done = { ended_in: { category: "done", changed: true } }, none = { ended_in: { category: "done", changed: false } }, checks = { flow: { running: { action: "run_check" } } }, left = { finish_line: { state: "left", kind: "check" } };
    const rows = [
      ["busy", "working", { state: "new", flow: { waiting: "held" } }],
      ["finishing", "line_to_finish", { line: { for: "turns" }, finish_line: { state: "waits" } }], ["yours", "sent_back", { line: { for: "step" }, ...left }, "you"],
      ["resting", "resting", { waits: limit, finish_line: pull }], ["busy", "working", { finish_line: pull }], ["resting", "resting", { waits: limit, finish_line: { state: "combines" } }],
      ["yours", "line_stands", { finish_line: { state: "waits", still: true, stays: true } }, "you"], ["finishing", "line_to_finish", { finish_line: { state: "waits", still: true, stays: true } }],
      ["maker", "online_back", { finish_line: still }, "maker"],
      ...[["resting", "resting"], ["busy", "working"], ["resting", "restarting"], ["resting", "starts_later"], ["line", "in_line"]].map(([stage, why]) => [stage, why, { flow: flagged, line: why === "in_line" ? { for: "turns" } : null }]),
      ["busy", "working", { waits: limit }],
      ["checking", "working", { ...checks, finish_line: over }], ["command", "working", { flow: { running: { action: "run_command", waits: true } }, finish_line: over }],
      ["busy", "working", { state: "new" }], ["rest", "waits_for_items", { state: "new" }],
      ["busy", "working", { last_turn: failed }], ["rest", "waits_for_items", { last_turn: failed }], ["busy", "working", left],
      ...[{ chat: true }, done, none].map((more) => ["busy", "working", more]), ...[{ chat: true }, none].map((more) => ["yours", "asks", more, "you"]),
      ["answer", "answer", done, "you"],
      // Another thing that waits for the person, beside a word that does not go on by itself.
      ...["before_you_start", "agent_paused"].flatMap((why) => [{ flow: flagged }, { finish_line: still }].map((more) => ["yours", why, { waits: { for: "paused" }, ...more }, why === "agent_paused" ? "" : "you"])),
      ["rest", "agent_paused", { flow: flagged, archived_ts: 1 }], ["resting", "agent_paused", { finish_line: pull }],
      ["failed", "asks", { last_turn: failed }, "you"], ["failed", "online_back", { last_turn: failed, finish_line: over }, "you"], ["yours", "online_back", { last_turn: failed, finish_line: still }, "you"],
      ["finish", "asks", done, "you"], ["yours", "before_you_start", { waits: { for: "consent" }, move: { who: "you", why: "before_you_start", choice: "Two versions" } }],
    ];
    const of = ([, why, more, who = ""]) => ({ state: "idle", pending: 0, move: { who, why, words: "" }, ...more });
    for (const row of rows) assert.equal(words.stageOf(of(row)), row[0], JSON.stringify(row));
    for (const row of rows) if (row[2].state === "new") assert.ok(words.notStarted(of(row)), `it stands with those not started: ${JSON.stringify(row)}`);
    assert.deepEqual(["new", "idle"].map((state) => words.busyWords({ state })), ["getting ready", "under way"]);
    // A workflow that stopped for the failed turn says so too; a pull request that needs the person keeps its own words.
    for (const [says, ...row] of [[true, "decide", { flow: flagged, last_turn: failed }, "you"], [false, "decide", { flow: flagged }, "you"], [true, "failed", { last_turn: failed }, "maker"],
      [false, "online_back", { last_turn: failed, finish_line: still }, "you"], [false, "working", { flow: flagged, last_turn: failed }]]) assert.equal(words.saysFailed(of(["", ...row])), says, JSON.stringify(row));
    // What a button goes by stays so while something is at the task.
    assert.ok(words.turnFailed(of(["", "working", { last_turn: failed }])) && words.finishLeft(of(["", "working", done])));
  });
  {
    // The rule stands in a file that draws: cut out, it runs here.
    const source = readFileSync(join(app, "src/pages/CardPanel.tsx"), "utf8"), from = source.indexOf("export function stateOf(");
    const rule = ts.transpileModule(source.slice(from, source.indexOf("\n}\n", from) + 3), { compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 } }).outputText;
    writeFileSync(join(out, "stateOf.mjs"), `import { choiceWaits, saysFailed, stageOf } from "./words.mjs";\nimport { asItStands, isAside, isYours } from "./move.mjs";\n${rule}`);
    const { stateOf } = await import(pathToFileURL(join(out, "stateOf.mjs")).href);
    check("a card on the board says that its agent asks before that its step is busy, and a closed card stays closed", () => {
      const later = { since: 1, until: 0 }, asks = { state: "working", pending: 1, move: { who: "you", why: "asks" } };
      const card = (task, status = {}) => stateOf({ status: { waiting: false, needs_person: false, busy: false, ...status } }, { pending: 0, ...task });
      assert.equal(card(asks, { busy: true }), "review");
      assert.equal(card({ ...asks, move: { who: "", why: "asks", later } }, { busy: true }), "aside");
      assert.equal(card({ state: "working", move: { who: "", why: "working" } }, { busy: true }), "running");
      assert.deepEqual(["discarded", "merged"].map((state) => card({ ...asks, state })), ["discarded", "done"]);
      // The person's move, put off until later, with nothing asked: no badge.
      assert.equal(card({ state: "idle", move: { who: "", why: "ready", later } }), null);
    });
  }
  check("a choice between two versions waits where the server says so, however the last turn ended", () => {
    const choice = "Two versions wait for your choice: a.txt", move = { who: "you", why: "choice", words: "", choice };
    for (const more of [{}, { last_turn: { state: "failed", outcome: "other" } }, { last_turn: { state: "stopped" } }, { waits: { for: "restart", words: "w", why: "y" } }, { ended_in: { category: "done" } }, { finish_line: { state: "online", why: "", words: "" } }]) {
      const t = { state: "idle", move, ...more };
      assert.deepEqual([words.stageOf(t), words.choiceWords(t), words.turnFailed(t), words.turnCut(t)], ["yours", `${choice}.`, false, null], JSON.stringify(more));
    }
    // Settled, and the turn that left it still has the old words: they are no reason any more.
    const old = { state: "idle", last_turn: { state: "failed", outcome: choice }, move: { who: "you", why: "failed", words: "" } };
    assert.deepEqual([words.choiceWaits(old), words.stageOf(old), words.failWords(old.last_turn)], [false, "failed", "The agent's last turn failed."]);
  });
  check("attempts whose choice is open are the person's as one row, and one of them by itself is done", () => {
    const move = (who, why) => ({ who, why, words: "" }), attempt = { state: "open" };
    assert.equal(words.stageOf({ state: "idle", move: move("you", "choose"), try: { choose: true } }), "yours");
    assert.equal(words.stageOf({ state: "new", move: move("you", "not_started"), attempt }), "yours", "a start that was refused");
    const failed = { state: "idle", last_turn: { state: "failed" }, move: move("you", "failed") };
    assert.deepEqual([true, false].map((works) => words.goesOn({ ...failed, try: { works } })), [true, false], "another of them works");
    assert.equal(words.atRestWords({ state: "idle", move: move("", "ready"), attempt }), "done");
    assert.match(words.cutWords({ state: "idle", last_turn: { state: "stopped" }, attempt }), /Stopped by you\. It can go on once you have kept it\./);
  });
  check("the button is called Discard, so what it leaves is called discarded", () => {
    assert.equal(words.STATE_WORDS.discarded[0], "discarded");
  });
  check("a turn that waits says its own reason, and only the account's limit is called one", () => {
    const move = (waits) => ({ who: waits?.for === "consent" ? "you" : "", why: { restart: "restarting", consent: "before_you_start", refused: "starts_later", limit: "resting" }[waits?.for] ?? "not_started", words: "" });
    const said = (state, waits, more = {}) => { const t = { state, waits, move: move(waits), ...more }; return [words.stageOf(t), words.restWords(t), words.restWhy(t)]; };
    const why = "Workroom was restarted for an update. This task goes on by itself.";
    const restart = { for: "restart", words: "goes on after the restart", why, at: null };
    // A turn a restart cut has a time to start at, as one a limit cut has: that is no limit.
    assert.deepEqual(said("idle", restart, { resumes_at: 5, last_turn: { state: "interrupted" } }), ["resting", "goes on after the restart", why]);
    assert.deepEqual(said("new", restart), ["resting", "goes on after the restart", why], "one never started too");
    assert.deepEqual([["new", restart], ["new", null], ["idle", restart]].map(([state, waits]) => words.notStarted({ state, waits, move: move(waits) })), [true, true, false]);
    assert.equal(words.turnCut({ state: "idle", waits: restart, last_turn: { state: "interrupted" } }), null);
    for (const what of ["consent", "refused"]) assert.deepEqual(said("idle", { for: what, words: "w", why: "y", at: 5 }), ["resting", "w", "y"]);
    const [, short, long] = said("idle", { for: "limit", words: "w", why: "y", at: 5 });
    assert.ok(/^resting until/.test(short) && /usage limit/.test(long), `${short} ${long}`);
    assert.deepEqual(said("new", null), ["new", "", ""], "a task that waits for nothing has no words, and breaks nothing");
    assert.equal(words.stageOf({ state: "idle", waits: null, last_turn: { state: "failed" }, move: { who: "you", why: "failed", words: "" } }), "failed");
    assert.deepEqual(["held", "consent", "restart", "turns", "memory"].map((f) => words.notForRoom({ for: f })), [true, true, true, false, false]);
  });
  check("a turn that stays cut says why it needs the person", () => {
    const cut = (outcome) => words.cutWords({ state: "idle", last_turn: { state: "interrupted", outcome } });
    assert.equal(cut("Workroom stopped 3 times while this work ran. It does not go on by itself"),
      "Workroom stopped 3 times while this work ran. It does not go on by itself. Send a follow-up to go on.");
    assert.equal(cut(null), "Workroom was stopped while this turn ran. Send a follow-up to go on.");
  });
  const restart = await load("restart", { "./api": "export const api = async () => ({});", "./call": "export const openNow = () => 'default';" });
  check("a restart that moves the page to another port says where it is then", () => {
    const here = (href) => { const u = new URL(href); return { href: u.href, port: u.port, protocol: u.protocol }; };
    assert.equal(restart.movedTo(7480, here("http://127.0.0.1:7480/#task-3")), null);
    assert.equal(restart.movedTo(443, here("https://lan.test/")), null);
    assert.equal(restart.movedTo(7481, here("http://127.0.0.1:7480/#task-3")), "http://127.0.0.1:7481/#task-3");
    assert.equal(restart.workWords({ what: "turn", asks: true }), "waits for your answer");
  });
  check("a restart that waits names the commands it waits for, and tells each task at work what becomes of it", () => {
    const at_work = [{ task: 7, what: "turn", cuts: 1, runs: "", waited: false }, { task: 8, what: "check", cuts: 0, runs: "The project's check", waited: true },
      { task: 9, what: "workflow", cuts: 0, runs: "", waited: true, again: false }];
    const open = { until: 60, at_work };
    assert.deepEqual(restart.waitedFor(open).map((x) => x.task), [8, 9]);
    assert.deepEqual(at_work.map(restart.workWords), ["its agent works; cut once before", "the project's check runs", "its workflow runs"]);
    const may = (task) => restart.mayBeCut(open, task, (ts) => `T${ts}`);
    assert.match(may(7), /^Workroom is about to restart, at T60 at the latest\. It waits for commands that run, not for turns: .+ goes on by itself after the restart\. It was cut once before\.$/);
    assert.match(may(8), /waits until T60 at the latest for what runs here now\. What still runs then is cut, and the task goes on by itself after the restart\.$/);
    // A workflow's command is not run again after a restart that cut it, and is not said to go on.
    assert.match(may(9), /waits until T60 at the latest for the workflow's command here\. A workflow's command that still runs when Workroom restarts is cut and is not run again by itself: its task says so, and waits for you\.$/);
    assert.doesNotMatch(may(9), /goes on by itself/);
    assert.equal(may(10) + restart.mayBeCut(null, 7, String), "");
  });
  check("a command that an earlier restart ended is said to be waited for longer, and another task's command is not", () => {
    const at_work = [{ task: 8, what: "check", cuts: 0, runs: "The agent's check", waited: true, cut_before: true },
      { task: 9, what: "turn", cuts: 2, runs: "", waited: false, cut_before: true }];
    at_work.push({ task: 10, what: "check", cuts: 0, runs: "The project's check", waited: true, cut_before: false });
    const open = { until: 90, usual: 60, at_work };
    assert.deepEqual(at_work.map(restart.workWords), ["the agent's check runs: an earlier restart ended one like it, so this one waits longer for it", "its agent works; cut twice before", "the project's check runs"]);
    const may = (task) => restart.mayBeCut(open, task, (ts) => `T${ts}`);
    assert.equal(may(8), "Workroom is about to restart. An earlier restart ended a command like the one that runs here now, so this one waits longer for it: until T90 at the latest. What still runs then is cut, and the task goes on by itself after the restart.");
    assert.match(may(9), /^Workroom is about to restart, at T90 at the latest\. It waits for commands that run, not for turns/);
    // A task whose own command was not cut before is told the usual time for it, and why the restart may come later.
    assert.equal(may(10), "Workroom is about to restart. It waits for what runs here now until T60. Past that time it waits only for a command like one that an earlier restart ended, or for what follows that command's end: it restarts at T90 at the latest. What still runs here then is cut, and the task goes on by itself after the restart.");
    // A workflow's command is waited for until the usual time, also where the restart waits longer for another.
    at_work.push({ task: 11, what: "workflow", cuts: 0, runs: "The workflow's command", waited: true, again: false, cut_before: false });
    assert.match(may(11), /^Workroom is about to restart, and waits until T60 at the latest for the workflow's command here\. A workflow's command that still runs when Workroom restarts is cut/);
    assert.equal(restart.workWords(at_work[3]), "the workflow's command runs");
    // One that its step lets run again goes on by itself, as a check does.
    assert.match(restart.mayBeCut({ until: 60, at_work: [{ ...at_work[3], again: true }] }, 11, (ts) => `T${ts}`), /waits until T60 at the latest for what runs here now\. .+ goes on by itself after the restart\.$/);
    // With no longer wait, as before.
    assert.match(restart.mayBeCut({ until: 60, usual: 60, at_work }, 10, (ts) => `T${ts}`), /waits until T60 at the latest for what runs here now\./);
  });
  // What a task's page offers next (task/offers.ts), state by state.
  const nothing = (...names) => names.map((n) => `export const ${n} = () => null;`).join("\n");
  await load("archive", { "@/components/workbench/log": nothing("logAction"), "./toast": nothing("toast"), "./api": nothing("act", "api") });
  const { ownWordsWaits, OWN_COMMAND } = await load("ownWords", { "./words": 'export * from "./words.mjs";' });
  await load("workflows", { "@tanstack/react-query": nothing("useQuery"), "./api": nothing("api", "at"), "./query": "export const queryClient = {};", "./route": nothing("place"), "./soon": nothing("useLiveReread") });
  const { offersOf } = await load("offers", { ...Object.fromEntries(["attempts", "archive", "move", "ownWords", "restart", "words", "workflows"].map((n) => [`../lib/${n}`, `export * from "./${n}.mjs";`])),
    "../lib/time": "export const restEnds = (ts) => `T${ts}`;" }, "src/task");
  {
    // A task of a project with a check, whose turn has ended and left a change in one file: what differs is given.
    const offer = (task = {}, view = {}, know = {}) => offersOf({ id: 7, st: null, changed: 1, detailsShown: false, tab: "session", ...know,
      v: { project: { base_branch: "main", check_command: "make test" }, ...view, task: { id: 7, project_id: 1, state: "idle", worktree: "w", ...task } } });
    const buttons = (o) => Object.keys(o.show).filter((k) => o.show[k]).join(" ");
    const not_begun = { state: "new", worktree: null }, own = { workflow: { step: { id: "draft" } } }, chat = { chat: true };
    const folder = { project: { base_branch: "main", history: true } }, two = { also: [{}] }, attempt = { state: "open", try: 1, n: 1 };
    const line = { ahead: 1, words: "1 ahead", why: "" }, move = (why, more) => ({ move: { who: "you", why, ...more } });
    const limit = { waits: { for: "limit", at: 5 } }, failed = { last_turn: { state: "failed", outcome: "it broke" } }, cut = { last_turn: { state: "stopped" } };
    const waits = { finish_line: { state: "waits", kind: "" } }, clash = { finish_line: { state: "left", kind: "clash" } }, choice = move("choice", { choice: "Two versions wait" });
    const rest = "check update discard archive", FINISH = "Finish: add to main";
    // Each state: its buttons in the details, and the next step where they are out of sight ("": none).
    const STATES = [
      ["not begun", [not_begun], "start discard archive", "Start the agent"],
      ["not begun, its agent off", [not_begun, { agent_off: {} }], "start discard archive", ""],
      ["not begun, on the person's own workflow", [not_begun, own], "here discard archive", ""],
      ["the same, held", [not_begun, { workflow: { held: true } }], "discard archive", ""],
      ["the same, its step's command waiting for its place", [not_begun, { workflow: { running: { action: "run_command", waits: true } } }], "discard archive", ""],
      ["the same, resting", [{ ...not_begun, ...limit }, own], "discard archive", ""],
      ["not begun, on the built-in workflow", [not_begun, { workflow: { builtin: true } }], "start discard archive", "Start the agent"],
      ["not begun, in line", [{ ...not_begun, line }], "discard archive", ""],
      ["not begun, at its account's limit", [{ ...not_begun, ...limit }], "start discard archive", ""],
      ["in line for its next turn", [{ line }], `merge ${rest}`, ""],
      ["at work", [{ state: "working" }], "stop check update archive", ""],
      ["at work, its check too", [{ state: "working" }, { check: { state: "running" } }], "stop update archive", ""],
      ["ready with a change", [], `merge ${rest}`, FINISH],
      ["ready with a change, in a project with no check", [{}, { project: { base_branch: "main" } }], "merge update discard archive", FINISH],
      ["ready with a change, its agent off", [{}, { agent_off: {} }], `merge ${rest}`, FINISH],
      ["ready with none", [move("answer"), {}, { changed: 0 }], `done ${rest}`, ""],
      ["in line for its next turn, with no change", [{ ...move("answer"), line }, {}, { changed: 0 }], rest, ""],
      ["ready, the change not read yet", [{}, {}, { changed: undefined }], `merge ${rest}`, ""],
      ["ready on the person's own workflow", [{}, own], `merge ${rest}`, ""],
      ["its turn failed", [failed], `retry merge ${rest}`, "Retry the turn"],
      ["its turn failed in a step of the person's workflow", [failed, own], `retry merge ${rest}`, ""],
      ["its turn failed after that workflow's end", [failed, { workflow: { step: { final: true } } }], `retry merge ${rest}`, "Retry the turn"],
      ["its turn cut", [cut], `merge ${rest}`, FINISH],
      ["two versions to choose from", [choice], `merge ${rest}`, ""],
      ["in the line of finished work", [waits], rest, ""],
      ["out of that line after a clash", [clash], `merge combine ${rest}`, ""],
      ["at its account's limit after a turn", [limit], `merge ${rest}`, ""],
      ["stopped by its account's limit", [{}, { account_stop: {} }], `merge ${rest}`, ""],
      ["an attempt", [{ attempt }], "check discard archive keep", "Keep this one"],
      ["an attempt whose turn failed", [{ attempt, ...failed }], "check discard archive keep", "Keep this one"],
      ["an attempt not begun", [{ ...not_begun, attempt }], "start discard archive", "Start the agent"],
      ["an attempt of a trial", [{ attempt: { ...attempt, trial: true } }], "check discard archive", ""],
      ["an attempt that was not kept", [{ state: "discarded", attempt: { ...attempt, state: "kept" } }], "", ""],
      ["the attempt that was kept", [{ attempt: null }], `merge ${rest}`, FINISH],
      ["a quick chat", [move("answer"), chat], "discard carry archive", "Make it a task"],
      ["a quick chat, its agent off", [{}, { ...chat, agent_off: {} }], "discard carry archive", "Make it a task"],
      ["a quick chat not begun", [not_begun, chat], "start discard archive", "Start the agent"],
      ["a quick chat at work", [{ state: "working" }, chat], "stop carry archive", ""],
      ["a chat in a team chat", [{ room: "1" }, chat], "discard carry", "Make it a task"],
      ["a project's coordinator", [{ lead_of: 1 }, chat], "discard carry", "Make it a task"],
      ["a folder of files", [{}, folder], "merge update discard archive", "Keep the work"],
      ["a folder that has the work", [{ state: "merged", merge_sha: "a" }, folder], "archive unkeep", ""],
      ["several projects", [two, { check: { state: "passed" }, project: { base_branch: "main" } }], `merge ${rest}`, "Finish: add to its projects"],
      ["several folders that have the work", [{ state: "merged", merge_sha: "a", ...two }, folder], "archive", ""],
      ["merged", [{ state: "merged", merge_sha: "a" }], "archive", ""],
      ["discarded", [{ state: "discarded" }], "", ""],
    ];
    check("a task's page: each state has its buttons, and no other", () => {
      assert.deepEqual(STATES.map(([of, given]) => [of, buttons(offer(...given))]), STATES.map(([of, , has]) => [of, has]));
    });
    check("a task's page: the next step stands in the head while the details are shut or on another tab, and nowhere twice", () => {
      const next = ([task, view, know], where) => offer(task, view, { ...know, ...where }).next?.label ?? "";
      for (const [of, given, , step] of STATES) {
        assert.equal(next(given, { detailsShown: false }), step, of);
        assert.equal(next(given, { detailsShown: false, tab: "changes" }), step, of);
        assert.equal(next(given, { detailsShown: true }), "", `${of}, with the details open`);
        assert.equal(next(given, { detailsShown: true, tab: "record" }), step, `${of}, on the record`);
        assert.equal(next(given, { detailsShown: true, tab: "changes" }), /^(Finish|Keep the work|Make it)/.test(step) ? "" : step, `${of}, on the changes`);
      }
    });
    check("a task's page: work on a quick check in own words has its Finish on the card, until the project uses it", () => {
      const words = { asked: 7, task: 7, yes: "", sentences: [], shown: { state: "ready", tree: "t" }, used: { tree: "t", task: 7, sentences: [] } };
      const next = (quick_check, task = 7) => offer({}, {}, { st: { projects: [{ id: 1, quick_check, own_words: JSON.stringify({ ...words, task }) }] } }).next?.label;
      assert.deepEqual([next(""), next(OWN_COMMAND), next("", 8)], [undefined, FINISH, FINISH]);
    });
    check("a task's page: Finish and the next step are the main thing only where nothing comes before them", () => {
      const main = (...given) => { const o = offer(...given); return [o.buttons.merge.cls ?? "", o.next?.quiet]; };
      assert.deepEqual([main(), main(cut), main(choice), main(clash)], [["primary", false], ["", true], ["", undefined], ["", undefined]]);
      assert.deepEqual([main(not_begun)[1], main(failed)[1], main({ attempt })[1], main({}, chat)[1]], [false, false, true, true]);
    });
    check("a task's page: a button says what it does here, and its title how", () => {
      const says = (key, ...given) => { const { label, title } = offer(...given).buttons[key]; return `${label}|${title ?? ""}`; };
      assert.match(says("merge"), /^Finish: add to main\|Adds the task's work to main in your project folder\./);
      assert.match(says("merge", {}, { project: { base_branch: "main", finish_by: "pull_request" } }), /^Finish: send online\|Sends the task's work online/);
      assert.match(says("merge", {}, folder), /^Keep the work\|Puts the agent's work into your folder\./);
      assert.match(says("merge", two, folder), /^Finish: add to its projects\|Puts the work into each project/);
      assert.match(says("merge", cut, folder), /^Keep the work\|The last turn did not finish: /);
      assert.match(says("update"), /^Update from main\|Brings what changed in this project's local main branch .+ the agent is asked to resolve it\.$/);
      assert.match(says("update", { state: "working" }), /^Update from main after this turn\|When this turn ends, /);
      assert.match(says("update", { state: "working", update_after: true }), /^Update from main waits for this turn\|/);
      assert.match(says("update", {}, folder), /^Bring in my newest files\|Gives the task your folder's newest files\./);
      assert.match(says("update", two, folder), /^Bring in what is new\|Gives the task what is new in each project/);
      assert.match(says("combine", clash), /^Let the agent combine them\|.+ and its agent brings the two together\./);
      assert.match(says("combine", clash, { workflow: { combines: { name: "Ann" } } }), /^Let Ann combine them\|.+ and Ann brings the two together\./);
      assert.match(says("check", {}, { no_sandbox: true }), /^Run the check\|.+ as you: the sandbox is off$/);
      assert.match(says("check"), /in a sandbox of its own$/);
      assert.deepEqual([says("archive"), says("archive", { archived_ts: 3 })].map((w) => w.split("|")[0]), ["Archive", "Unarchive"]);
      assert.deepEqual([says("archive", {}, chat), says("archive", { archived_ts: 3 }, chat)], [
        "Archive|Take this chat out of the side column and out of Needs you. Nothing else changes: what was said and its files stay, and a message to it brings it back.",
        "Unarchive|Put this chat back in the side column",
      ]);
      assert.deepEqual([offer(not_begun).next.title, offer(cut).next.title, offer(failed).next.title], ["Start the agent on this task's text", offer(cut).buttons.merge.title, offer(failed).buttons.retry.title]);
    });
    check("a task's page: the line under the title says what matters most of it, and nothing twice", () => {
      const note = (...given) => offer(...given).note, done = { ended_in: { name: "Sent", category: "done" } };
      assert.equal(note({ ...failed, ...choice }), "Two versions wait.");
      assert.match(note({ ...failed, ...limit }), /^Its account reached its usage limit\./);
      assert.equal(note({ ...failed, ...done }), "The agent's last turn failed: it broke.");
      assert.equal(note({ ...cut, ...done }), "Stopped by you: send a follow-up to go on.");
      assert.equal(note({ ...done, note: "kept" }), "Done in its workflow (Sent): finish it to merge its work into main.");
      assert.equal(note(done, folder), "Done in its workflow (Sent). Press Keep the work to put it in your folder.");
      assert.equal(note({ ...done, ...two }, folder), "Done in its workflow (Sent): finish it to merge its work into main.");
      assert.equal(note({ note: "kept" }) + note({ note: "merged" }) + note({ ...limit, line }), "kept");
      const left = (task, view) => offer({ ...done, ...task }, view).toFinish;
      assert.deepEqual([left(), left(failed), left(waits), left(choice), left({}, chat)], [true, false, false, false, false]);
    });
    check("a task's page: its place in a line is the newest the state has, and a restart says what it means for its turn", () => {
      const st = { tasks: [{ id: 7, line: { ...line, ahead: 0 }, finish_line: { ...waits.finish_line, ahead: 4 }, command_waits: { ahead: 2 } }] };
      const placed = (task) => { const o = offer(task, {}, { st }); return [o.line?.ahead, o.place?.ahead, o.heavy?.ahead]; };
      assert.deepEqual([placed({}), placed({ line, ...waits, command_waits: { ahead: 9 } })], [[undefined, undefined, undefined], [0, 4, 2]]);
      const again = { state: "working", last_turn: { state: "interrupted", outcome: "Cut once" } };
      assert.equal(offer(again).restart + offer({ ...again, state: "idle" }).restart, "Cut once.");
      assert.match(offer(again, {}, { st: { restart: { waiting: { until: 60, at_work: [{ task: 7 }] } } } }).restart, /^Workroom is about to restart, at T60/);
    });
  }
  // What comes late, after another organization was opened or the person stayed. Each read waits in `asked` until the
  // test answers it.
  {
    const asked = globalThis.webLibAsked = [];
    const calls = `let open = "a"; export const callsFrom = (o) => { open = o; }; export const openNow = () => open; export const EVERY = "*";
      export const at = (org, path) => path + "?org=" + org;
      export const api = (method, path) => new Promise((done, failed) => globalThis.webLibAsked.push({ path, done, failed }));`;
    const kept = globalThis.webLibKept = {};
    const query = "export const queryClient = { invalidateQueries() {}, setQueryData: ([key], value) => { globalThis.webLibKept[key] = value; } };";
    const settled = () => new Promise((r) => setTimeout(r, 0));
    await load("query");
    globalThis.webLibHears = new Set();
    const soon = await load("soon", { "./query": 'export * from "./query.mjs";', "../live": "export const live = { listen: (h) => { globalThis.webLibHears.add(h); return () => globalThis.webLibHears.delete(h); } };" });
    const state = await load("appState", { "./call": calls, "./query": query, "./soon": 'export * from "./soon.mjs";',
      "./consent": "export const getConsent = () => null; export const loadConsent = async () => {};", "./newest": readFileSync(join(app, "src/lib/newest.ts"), "utf8").replace(/<T>|: \(\) => Promise<T>|: \(answer: T\) => void|: Promise<boolean>/g, "") });
    const stubOpen = (await import(pathToFileURL(join(out, "appState-stub-call.mjs")).href)).callsFrom;
    const open = []; // the reads no check answers: answered before the next ones
    const paths = () => { const were = asked.splice(0); open.push(...were); return were.map((a) => a.path); };
    const going = state.goToState("b", () => assert.fail("opened")).then((opened) => ({ opened }));
    await settled();
    const first = asked[0];
    void state.loadState(); await settled();
    const during = paths();
    state.stay(); await settled();
    const after = [...asked];
    first.done({ of: "b" }); after[0]?.done({ of: "a" });
    const left = await going; await settled();
    const shown = state.getAppState();
    asked.length = 0;
    const unread = state.goToState("b", () => assert.fail("opened")).then(() => "", (e) => e.message);
    await settled();
    asked[0].failed(new Error("no answer"));
    const why = await unread; await settled();
    const again = paths();
    for (const a of open) a.done({ of: "a" }); await settled();
    await theReads(soon, state, asked, stubOpen);
    check("an organization that is not opened after all, or can't be read, has the open one read again: what was read meanwhile was the other's", () => {
      assert.deepEqual(during, ["/api/state?org=b", "/api/state?org=b"]);
      assert.deepEqual([left, after.map((a) => a.path), shown], [{ opened: false }, ["/api/state?org=a"], { of: "a" }]);
      assert.equal(why, "no answer");
      assert.deepEqual(again, ["/api/state?org=b", "/api/state?org=a"]);
    });
    const queries = await load("queries", { "./call": calls, "./api": 'export * from "./queries-stub-call.mjs";', "./query": query });
    const stub = await import(pathToFileURL(join(out, "queries-stub-call.mjs")).href);
    const same = queries.checkAgain();
    for (const a of asked.splice(0)) a.done("of a");
    await same;
    const here = { ...kept };
    const late = queries.checkAgain();
    stub.callsFrom("b");
    for (const a of asked.splice(0)) a.done("late, of a");
    await late;
    check("\"Check again\" whose answers come once another organization is open keeps none of them", () => {
      assert.deepEqual(here, { accounts: "of a", "agent-programs": "of a" });
      assert.deepEqual(kept, here);
    });
  }
  const accounts = await load("accounts", { "./time": "export const dateTime = String, restEnds = String;", "./api": "export const send = async () => {};" });
  check("a model server's sizes: the server's is what one conversation may have, perhaps shared, and the account's own is said beside it", () => {
    const shared = "The server takes up to 262,144 tokens in one conversation; agents at work together may share that room.";
    assert.equal(accounts.servingWords({ room: 262144 }, 131072), `${shared} Agents of this account keep to 131,072.`);
    for (const own of [undefined, null, 262144]) assert.equal(accounts.servingWords({ room: 262144 }, own), shared);
    assert.equal(accounts.servingWords({ at_once: 4 }, 131072), "Answers up to 4 agents at once; more wait their turn.");
    assert.equal(accounts.servingWords({ at_once: 1, room: 4096 }).split(". ")[1], "The server takes up to 4,096 tokens in one conversation.");
    assert.equal(accounts.servingWords({}, 131072), "");
    assert.equal(accounts.roomTooSmall(131072, { room: 262144 }), "");
    assert.match(accounts.roomTooSmall(131072, { room: 4096 }), /the server takes 4,096 at most: set its context size to 4,096/);
  });
  check("a model server is where the person says its model runs, else where its address leads", () => {
    const at = "http://127.0.0.1:8002";
    assert.equal(accounts.serverPlace({ base_url: at, runs_on: "Workstation" }), "On Workstation, uses no plan");
    assert.equal(accounts.serverPlace({ base_url: at, runs_on: null }), "On this computer, uses no plan");
    assert.equal(accounts.serverPlace({ base_url: "http://192.0.2.7:8000" }), "At 192.0.2.7, uses no plan");
    assert.equal(accounts.serverAddress({ base_url: at, runs_on: "Workstation" }), `On Workstation, through ${at}`);
    assert.equal(accounts.serverAddress({ base_url: at }), at);
  });
  // The account's form rules (lib/accountForm.ts), the model server's address helpers (lib/modelServer.ts) and the
  // save's requests (lib/accountSave.ts): the rules of pages/account-dialog.tsx and pages/model-servers.tsx, judged
  // without a browser. The save goes through calls this test stands in for.
  const serverRules = await load("modelServer");
  const formRules = await load("accountForm", {
    "@/components/app/form": "export const NAME_FIRST = 'Give it a name first.';",
    "./accounts": 'export * from "./accounts.mjs";',
    "./modelServer": 'export * from "./modelServer.mjs";',
  });
  const saveRules = await load("accountSave", {
    "./accounts": 'export * from "./accounts.mjs";',
    "./accountForm": 'export * from "./accountForm.mjs";',
  });
  const kinds = [
    { kind: "claude", name: "Claude Code", ways: ["signin"], movable_login: true, login_dir_variable: null, login_dir: null, needs_model_server: false, program: "claude" },
    { kind: "codex", name: "Codex", ways: ["signin"], movable_login: false, login_dir_variable: null, login_dir: null, needs_model_server: false, program: "codex" },
    { kind: "acp", name: "Any ACP agent", ways: ["signin"], movable_login: false, login_dir_variable: null, login_dir: null, needs_model_server: false, program: null },
    { kind: "model", name: "Model only", ways: ["key", "server"], movable_login: false, login_dir_variable: null, login_dir: null, needs_model_server: true, program: null },
  ];
  const apis = [
    { word: "anthropic", name: "Anthropic", short: "Anthropic", host: "api.anthropic.com", kind: "claude", keys_page: "https://console.anthropic.com" },
    { word: "openai", name: "OpenAI", short: "OpenAI", host: "api.openai.com", kind: "model", keys_page: "https://platform.openai.com" },
  ];
  const here = [{ kind: "claude", found: true }, { kind: "codex", found: false }];
  const serverAccount = { id: "s1", label: "My server", kind: "model", api: null, base_url: "http://192.0.2.50:8000", key_header: null, key: null, model: "llama-3", context_tokens: 131072, wants_password: true };
  check("two addresses name one model server when they agree on host, port and how it is spoken to, each said where it counts", () => {
    assert.equal(serverRules.sameServer("192.0.2.50:8000", "http://192.0.2.50:8000"), true);
    assert.equal(serverRules.sameServer("192.0.2.50:8000", "http://192.0.2.50:8001"), false);
    assert.equal(serverRules.sameServer("http://example.com", "https://example.com"), false);
    // A port left unsaid is not a port said: only "port left out" takes one for the other's.
    assert.equal(serverRules.sameServer("192.0.2.50", "http://192.0.2.50:8000"), false);
    assert.equal(serverRules.sameServer("192.0.2.50", "http://192.0.2.50:8000", "port left out"), true);
    // "any port" counts the computer, but for this one's own address, where a port may lead to another.
    assert.equal(serverRules.sameServer("example.com:8000", "http://example.com:9000", "any port"), true);
    assert.equal(serverRules.sameServer("example.com:8000", "http://example.com:9000"), false);
    assert.equal(serverRules.sameServer("localhost:8000", "http://localhost:9000", "any port"), false);
  });
  check("a picked model's account is named for its model and where it runs, numbered when another has the name", () => {
    const at = { base_url: "http://192.0.2.50:8000", model: "llama-3", program: null };
    assert.equal(serverRules.suggestedName(at, []), "llama-3 on 192.0.2.50");
    assert.equal(serverRules.suggestedName({ base_url: "http://localhost:8000", model: "qwen", program: null }, []), "qwen on this machine");
    // A model's path is left out of the name, and its program is said when there is one.
    assert.equal(serverRules.suggestedName({ base_url: "http://192.0.2.50:8000", model: "org/llama-3", program: "claude" }, ["llama-3 on 192.0.2.50"]), "llama-3 on 192.0.2.50 (claude)");
    // The port says which of two on one computer, and a number follows.
    assert.equal(serverRules.suggestedName(at, ["llama-3 on 192.0.2.50", "llama-3 on 192.0.2.50 (8000)"]), "llama-3 on 192.0.2.50 (8000, 2)");
    // A name longer than an account can hold loses its middle, its end kept.
    const long = serverRules.suggestedName({ base_url: "http://192.0.2.50:8000", model: "m".repeat(70), program: null }, []);
    assert.equal(long.length, 60);
    assert.ok(long.includes("…"));
  });
  check("a new account's form starts as a login of a program here, or as a model server where none is", () => {
    assert.equal(formRules.startOf(null, kinds, here).way, "signin");
    assert.equal(formRules.startOf(null, kinds, here).kind, "claude");
    const away = [{ kind: "claude", found: false }, { kind: "codex", found: false }];
    const server = formRules.startOf(null, kinds, away);
    assert.equal(server.way, "server");
    assert.equal(server.kind, "model");
    // With no programs asked yet, nothing is hidden: the login form stands.
    assert.equal(formRules.startOf(null, kinds, []).way, "signin");
  });
  check("an account's form says its way and what it holds, a key's provider and its API, an agent's program written", () => {
    const keyAccount = { id: "k1", label: "Anthropic", kind: "claude", api: "anthropic", base_url: null, key_header: null, key: { set: true }, wants_password: false, model: null, context_tokens: null, orgs: ["acme"] };
    const f = formRules.formOf(keyAccount);
    assert.equal(f.way, "key");
    assert.equal(f.keyMode, "provider");
    assert.equal(f.api, "anthropic");
    assert.equal(f.base_url, "");
    assert.equal(f.orgs, "acme");
    const s = formRules.formOf(serverAccount);
    assert.equal(s.way, "server");
    assert.equal(s.keepPassword, true);
    assert.equal(s.context_tokens, "131072");
    assert.equal(s.model, "llama-3");
    // An ACP agent of a program Workroom does not know has its program written.
    const acp = formRules.formOf({ id: "a1", label: "Agent", kind: "acp", program: "my-agent", api: null, base_url: null, key_header: null, key: null, sign_in_file: "agent.json", args: "--x", egress: "none" });
    assert.equal(acp.program, "my-agent");
    assert.equal(acp.login_file, "agent.json");
  });
  check("what a save sends names every key, empty where it does not apply, and trims what the person typed", () => {
    const f = { ...formRules.startOf(null, kinds, here), way: "server", base_url: "  http://192.0.2.50:8000 ", model: " llama-3 ", runs_on: " Workstation ", context_tokens: " 131072 ", keepPassword: true };
    const body = formRules.bodyOf(f, kinds, apis);
    assert.equal(body.base_url, "http://192.0.2.50:8000");
    assert.equal(body.model, "llama-3");
    assert.equal(body.runs_on, "Workstation");
    assert.equal(body.context_tokens, 131072);
    assert.equal(body.wants_password, "true");
    assert.equal(body.api, "");
    assert.equal(body.key_header, "");
    assert.equal(body.login_dir, "");
    // The yes to send it unencrypted says something only of a plain address: an https address is encrypted anyway,
    // so there the yes says nothing and the body says "true" all the same.
    assert.equal(formRules.bodyOf({ ...f, unencrypted: true }, kinds, apis).wants_password, "unencrypted");
    assert.equal(formRules.bodyOf({ ...f, unencrypted: true, base_url: "https://192.0.2.50:8000" }, kinds, apis).wants_password, "true");
    // A login of a program Workroom knows sends its folder only when the folder can move.
    const login = formRules.bodyOf({ ...formRules.startOf(null, kinds, here), login_dir: " ~/.claude " }, kinds, apis);
    assert.equal(login.kind, "claude");
    assert.equal(login.login_dir, "~/.claude");
    assert.equal(login.program, "");
    assert.equal(login.model, "");
    // A program Workroom does not know is started with the words, network and sign-in its account names.
    const open = formRules.bodyOf({ ...formRules.startOf(null, kinds, here), kind: "acp", program: "my-agent", args: " --x ", egress: " none ", login_file: " agent.json " }, kinds, apis);
    assert.equal(open.program, "my-agent");
    assert.equal(open.args, "--x");
    assert.equal(open.egress, "none");
    assert.equal(open.login_file, "agent.json");
  });
  check("what a save changes of an account names each key that differs, and a key's yes again for another address", () => {
    const before = { base_url: "http://192.0.2.50:8000", model: "llama-3", label: "Mine", wants_password: "" };
    assert.deepEqual(formRules.changedOf({ ...before, label: "Theirs" }, before), { label: "Theirs" });
    // The same yes for another address is said again, though the yes itself did not change.
    const again = { base_url: "http://192.0.3.1:8000", model: "llama-3", label: "Mine", wants_password: "true" };
    assert.deepEqual(formRules.changedOf(again, { ...again, base_url: "http://192.0.2.50:8000" }), { base_url: "http://192.0.3.1:8000", wants_password: "true" });
  });
  check("the program a key account runs speaks its provider's API, or the form names for a gateway", () => {
    const key = { ...formRules.startOf(null, kinds, here), way: "key", keyMode: "provider", api: "openai" };
    assert.equal(formRules.keyKind(key, kinds, apis), "model");
    assert.equal(formRules.keyKind({ ...formRules.startOf(null, kinds, here), way: "key", keyMode: "provider", api: "anthropic" }, kinds, apis), "claude");
    // A gateway runs as the program the form names when that is a key kind, else as the first.
    assert.equal(formRules.keyKind({ ...formRules.startOf(null, kinds, here), way: "key", keyMode: "gateway", kind: "model" }, kinds, apis), "model");
    assert.equal(formRules.keyKind({ ...formRules.startOf(null, kinds, here), way: "key", keyMode: "gateway", kind: "codex" }, kinds, apis), "model");
  });
  check("what is missing before the server is asked is said in words, and a complete form says nothing", () => {
    const start = formRules.startOf(null, kinds, here);
    const full = { ...start, way: "server", label: "Mine", base_url: "http://192.0.2.50:8000", model: "llama-3", context_tokens: "131072" };
    const said = (f, at = start) => formRules.missingIn(f, kinds, apis, at);
    assert.deepEqual(said(full), {});
    assert.equal(said({ ...full, label: "" }).label, "Give it a name first.");
    assert.match(said({ ...full, base_url: "" }).base_url, /the server’s address/);
    assert.match(said({ ...full, model: "" }).model, /Find its models/);
    assert.equal(said({ ...full, context_tokens: "lots" }).context_tokens, "A whole number, such as 131072.");
    assert.equal(said({ ...full, password: "two words" }).password, "A key is one word, with no space in it.");
    // A kept key is for the address it was kept for: another address says it again.
    assert.match(said({ ...full, keepPassword: true, password: "", base_url: "http://192.0.3.1:8000" }).password, /The kept one is for the old address alone/);
    // A key of a gateway says its header; a program Workroom does not know is named by the person.
    const gateway = { ...start, way: "key", keyMode: "gateway", label: "G", base_url: "http://192.0.2.50:8000", key_header: "" };
    assert.equal(said(gateway).key_header, "Say which header takes the key, such as authorization.");
    assert.match(said({ ...start, kind: "acp", label: "A" }).program, /Say which program: Any ACP agent has no usual name/);
  });
  check("a pick of a model server fills the form, keeping what the person typed and nothing of another server", () => {
    const start = formRules.startOf(null, kinds, here);
    const f = { ...start, way: "server", label: "", base_url: "http://old:1", model: "old-model", context_tokens: "999", runs_on: "Workstation", password: "keepme", unencrypted: true };
    const p = { base_url: "http://192.0.2.50:8000", model: "llama-3", context: null, program: null, password: null };
    const r = formRules.pickedInto(f, p, "", []);
    assert.equal(r.label, "llama-3 on 192.0.2.50");
    assert.equal(r.model, "llama-3");
    // A size the server does not say is left empty, never the last pick's.
    assert.equal(r.context_tokens, "");
    // The key's yes and the computer it runs on are for one server alone.
    assert.equal(r.unencrypted, false);
    assert.equal(r.runs_on, "");
    // A key the pick does not say leaves the form's own.
    assert.equal(r.password, "keepme");
    // A name the person typed is kept; the one the last pick suggested is not theirs.
    assert.equal(formRules.pickedInto({ ...f, label: "Mine" }, p, "llama-3 on 192.0.2.50", []).label, "Mine");
    assert.equal(formRules.pickedInto({ ...f, label: "llama-3 on 192.0.2.50" }, p, "llama-3 on 192.0.2.50", []).label, "llama-3 on 192.0.2.50");
    // The same server keeps the key's yes and the computer, a port left out notwithstanding. An address with no port
    // says nothing of one; one spoken to as http says port 80, and that is another server.
    const same = formRules.pickedInto({ ...f, base_url: "192.0.2.50" }, p, "", []);
    assert.equal(same.unencrypted, true);
    assert.equal(same.runs_on, "Workstation");
    // The same computer, another port: "Computer it runs on" stays, but not for this one's own address, where a port
    // may lead to another.
    const port = formRules.pickedInto({ ...f, base_url: "192.0.2.50:8000" }, { ...p, base_url: "http://192.0.2.50:9000" }, "", []);
    assert.equal(port.runs_on, "Workstation");
    assert.equal(formRules.pickedInto({ ...f, base_url: "localhost:8000" }, { ...p, base_url: "http://localhost:9000" }, "", []).runs_on, "");
  });
  check("\"Try it\" fills an empty size of a new account, and only for the address and model it asked", () => {
    const f = { ...formRules.startOf(null, kinds, here), way: "server", base_url: " http://192.0.2.50:8000 ", model: " llama-3 ", context_tokens: "" };
    assert.equal(formRules.triedInto(f, { base_url: "http://192.0.2.50:8000", model: "llama-3" }, 131072, false).context_tokens, "131072");
    // A field that is filled keeps what it says.
    assert.equal(formRules.triedInto({ ...f, context_tokens: "999" }, { base_url: "http://192.0.2.50:8000", model: "llama-3" }, 131072, false).context_tokens, "999");
    // Another model's size is left out.
    assert.equal(formRules.triedInto(f, { base_url: "http://192.0.2.50:8000", model: "qwen" }, 131072, false).context_tokens, "");
    // An account that is there keeps what it says.
    assert.equal(formRules.triedInto(f, { base_url: "http://192.0.2.50:8000", model: "llama-3" }, 131072, true).context_tokens, "");
  });
  check("the kept key is asked for while nothing else is typed and the address is still that server's", () => {
    const start = formRules.formOf(serverAccount);
    const f = { ...start, keepPassword: true, password: "" };
    assert.equal(formRules.keptKeyOf(f, start, "s1"), "s1");
    assert.equal(formRules.keptKeyOf({ ...f, password: "typed" }, start, "s1"), "");
    assert.equal(formRules.keptKeyOf({ ...f, base_url: "http://192.0.3.1:8000" }, start, "s1"), "");
    assert.equal(formRules.keptKeyOf({ ...f, keepPassword: false }, start, "s1"), "");
  });
  // The save's requests are awaited: each check runs one scene and reports what it found.
  const scene = async (what, fn) => { let wrong; try { await fn(); } catch (e) { wrong = e; } check(what, () => { if (wrong) throw wrong; }); };
  // The requests the save makes, through calls this test stands in for: each step answers the next request of its kind.
  const fake = (steps) => {
    const log = [];
    const take = (kind, path, body) => { log.push([kind, path, body]); const [step] = steps; steps.splice(0, 1); return step ?? {}; };
    return {
      log,
      calls: {
        send: async (path, body) => { const s = take("send", path, body); return s.error ? { r: null, error: s.error } : { r: s.r ?? {}, error: null }; },
        post: async (path, body) => { const s = take("post", path, body); if (s.throw) throw s.throw; return s.r ?? {}; },
      },
    };
  };
  check("a change to an account makes the page ask again for accounts and agent programs", () => {
    assert.deepEqual(saveRules.KEYS, [["accounts"], ["agent-programs"]]);
  });
  await scene("a new account is saved with its offers, and its key kept after, each through one request", async () => {
    const start = formRules.startOf(null, kinds, here);
    const f = { ...start, way: "key", keyMode: "provider", api: "anthropic", label: "Mine", key: "sk-test" };
    const { calls, log } = fake([
      { r: { account: { id: "n1", sign_in_command: null }, said: "Saved." } },
      { r: { said: "Its key is kept." } },
    ]);
    const end = await saveRules.saveAccount({ form: f, account: null, kinds, apis, start, calls, chosen: { kind: "save", offer: true, useIt: false } });
    assert.equal(end.how, "saved-with-words");
    assert.equal(end.words.id, "n1");
    assert.equal(end.words.keyNote, "Its key is kept outside every sandbox.");
    assert.equal(end.words.offered, true);
    assert.deepEqual(log.map((l) => l[1]), ["/api/accounts", "/api/accounts/n1/key"]);
    assert.equal(log[0][2].offer, true);
    assert.equal(log[0][2].default, false);
    // The key goes to its own request, and is nowhere in the account's.
    assert.equal(JSON.stringify(log[0][2]).includes("sk-test"), false);
    assert.equal(log[1][2].key, "sk-test");
  });
  await scene("an account saved with no change says nothing and closes; one changed sends only what differs", async () => {
    const start = formRules.formOf(serverAccount);
    const asks = { account: serverAccount, kinds, apis, start, chosen: { kind: "save", offer: false, useIt: false } };
    assert.equal((await saveRules.saveAccount({ ...asks, calls: fake([]).calls, form: start })).how, "nothing-changed");
    const { calls, log } = fake([{ r: { said: "Saved.", account: { id: "s1", sign_in_command: null } } }]);
    const end = await saveRules.saveAccount({ ...asks, calls, form: { ...start, model: "llama-4" } });
    assert.equal(end.how, "saved");
    assert.deepEqual(log[0][1], "/api/accounts/s1");
    assert.deepEqual(log[0][2], { model: "llama-4" });
  });
  await scene("an account in use that would become another program asks, and each answer the question offers", async () => {
    const start = formRules.formOf(serverAccount);
    const asks = { account: serverAccount, kinds, apis, start };
    const f = { ...start, model: "llama-4" };
    const { calls } = fake([{ throw: { status: 409, message: "Items use this account.", api: { switch: { to: "Codex" } } } }]);
    const end = await saveRules.saveAccount({ ...asks, calls, form: f, chosen: { kind: "save", offer: false, useIt: false } });
    assert.deepEqual(end, { how: "in-use", words: "Items use this account.", to: "Codex" });
    // A server's key typed in the same form is not sent before the question is answered: the account's request alone went.
    const { calls: ck, log: lk } = fake([{ throw: { status: 409, message: "Items use this account.", api: { switch: { to: "Codex" } } } }]);
    const asked = await saveRules.saveAccount({ ...asks, calls: ck, form: { ...f, password: "sk-typed" }, chosen: { kind: "save", offer: false, useIt: false } });
    assert.equal(asked.how, "in-use");
    assert.deepEqual(lk.map((l) => l[1]), ["/api/accounts/s1"]);
    assert.equal(JSON.stringify(lk[0][2]).includes("sk-typed"), false);
    // Switch anyway: the account in place, as a fresh one.
    const { calls: c2, log } = fake([{ r: { said: "Switched.", account: { id: "s1", sign_in_command: null } } }]);
    const sw = await saveRules.saveAccount({ ...asks, calls: c2, form: f, chosen: { kind: "switch-anyway" } });
    assert.equal(sw.how, "saved-with-words");
    assert.equal(sw.words.added, false);
    assert.equal(log[0][2].fresh, true);
    assert.equal(log[0][2].model, "llama-4");
    // Add instead: a new account of that program beside it, offered for new tasks.
    const { calls: c3, log: l3 } = fake([{ r: { said: "Added.", account: { id: "n2", sign_in_command: "codex login" } } }]);
    const add = await saveRules.saveAccount({ ...asks, calls: c3, form: { ...start, way: "signin", kind: "codex", label: "Mine" }, chosen: { kind: "add-instead" } });
    assert.equal(add.how, "saved-with-words");
    assert.equal(add.words.added, true);
    assert.equal(add.words.command, "codex login");
    assert.equal(l3[0][1], "/api/accounts");
    assert.equal(l3[0][2].label, "Mine (Codex)");
    assert.equal(l3[0][2].offer, true);
  });
  // A server's key typed in the form of an account in use goes to the account that was saved, after it: the used one's
  // own id for "Switch", the new account's for "Add", and never the one that was there.
  await scene("a typed key with an account in use: each of the two saves the account, then sends the key to it alone", async () => {
    const start = formRules.formOf(serverAccount);
    const asks = { account: serverAccount, kinds, apis, start };
    const f = { ...start, model: "llama-4", password: "sk-typed" };
    const { calls: c1, log: l1 } = fake([
      { r: { said: "Switched.", account: { id: "s1", sign_in_command: null } } },
      { r: { said: "Key kept.", usage: { ok: true } } },
    ]);
    const sw = await saveRules.saveAccount({ ...asks, calls: c1, form: f, chosen: { kind: "switch-anyway" } });
    assert.equal(sw.how, "saved-with-words");
    assert.deepEqual(l1.map((l) => l[1]), ["/api/accounts/s1", "/api/accounts/s1/key"]);
    assert.equal(JSON.stringify(l1[0][2]).includes("sk-typed"), false);
    assert.equal(l1[0][2].model, "llama-4");
    assert.equal(l1[1][2].key, "sk-typed");
    assert.equal(sw.words.keyNote, "Key kept.");
    // Add instead: the key goes to the new account alone, not to the one that was there.
    const { calls: c2, log: l2 } = fake([
      { r: { said: "Added.", account: { id: "n2", sign_in_command: null } } },
      { r: { said: "Key kept.", usage: { ok: true } } },
    ]);
    const add = await saveRules.saveAccount({ ...asks, calls: c2, form: f, chosen: { kind: "add-instead" } });
    assert.equal(add.how, "saved-with-words");
    assert.deepEqual(l2.map((l) => l[1]), ["/api/accounts", "/api/accounts/n2/key"]);
    assert.equal(JSON.stringify(l2[0][2]).includes("sk-typed"), false);
    assert.equal(l2[0][2].label, "My server (Model only)");
    assert.equal(add.words.noKey, false);
  });
  await scene("a key the server refuses after an account in use was switched anyway is said, and the account is saved", async () => {
    const start = formRules.formOf(serverAccount);
    const asks = { account: serverAccount, kinds, apis, start, form: { ...start, model: "llama-4", password: "sk-bad" }, chosen: { kind: "switch-anyway" } };
    const { calls, log } = fake([
      { r: { said: "Switched.", account: { id: "s1", sign_in_command: null } } },
      { r: { said: "The server didn’t take it.", usage: { password: "refused" } } },
    ]);
    const end = await saveRules.saveAccount({ ...asks, calls });
    assert.equal(end.how, "saved-with-words");
    assert.equal(end.words.modelNote, "The server didn’t take it.");
    assert.equal(end.words.keyNote, null);
    assert.deepEqual(log.map((l) => l[1]), ["/api/accounts/s1", "/api/accounts/s1/key"]);
    // The same refusal with "Add": Workroom has the key still, so no "It has no key yet".
    const added = await saveRules.saveAccount({ ...asks, chosen: { kind: "add-instead" }, calls: fake([{ r: { said: "Added.", account: { id: "n2", sign_in_command: null } } }, { r: { said: "The server didn’t take it.", usage: { password: "refused" } } }]).calls });
    assert.equal(added.words.modelNote, "The server didn’t take it.");
    assert.equal(added.words.noKey, false);
    // The request for the key fails: nothing of it is kept, and the new account is said to have none yet.
    const none = await saveRules.saveAccount({ ...asks, chosen: { kind: "add-instead" },
      calls: fake([{ r: { said: "Added.", account: { id: "n3", sign_in_command: null } } }, { error: "not for this organization" }]).calls });
    assert.equal(none.words.modelNote, "The account is saved, but its key was not kept: not for this organization");
    assert.equal(none.words.noKey, true);
  });
  // An answer with no account of its own: no key is sent, and none is made up on the page.
  await scene("a saved account the server names no id of keeps no key", async () => {
    const start = formRules.formOf(serverAccount);
    const { calls, log } = fake([{ r: { said: "Added." } }]);
    const end = await saveRules.saveAccount({ account: serverAccount, kinds, apis, start, form: { ...start, password: "sk-typed" }, chosen: { kind: "add-instead" }, calls });
    assert.deepEqual(log.map((l) => l[1]), ["/api/accounts"]);
    assert.equal(end.words.modelNote, "The account is saved, but its key was not kept: Workroom did not say which account was saved.");
    assert.equal(end.words.noKey, true);
  });
  // "Add" with a kept key and none typed: the account is added with no request of its own for a key, and the answer says
  // it has none yet (the kept one stays with the account that was there).
  await scene("an added account with no key typed says it has no key yet, with one request only", async () => {
    const start = formRules.formOf(serverAccount);
    const f = { ...start, model: "llama-4", keepPassword: true, password: "" };
    const { calls, log } = fake([{ r: { said: "Added.", account: { id: "n2", sign_in_command: null } } }]);
    const end = await saveRules.saveAccount({ account: serverAccount, kinds, apis, start, calls, form: f, chosen: { kind: "add-instead" } });
    assert.equal(end.how, "saved-with-words");
    assert.deepEqual(log.map((l) => l[1]), ["/api/accounts"]);
    assert.equal(end.words.noKey, true);
    assert.equal(end.words.keyNote, null);
    assert.equal(end.words.modelNote, null);
    // A server that asks for no key is not said to have none yet.
    const none = await saveRules.saveAccount({ account: serverAccount, kinds, apis, start, form: { ...f, keepPassword: false }, chosen: { kind: "add-instead" }, calls: fake([{ r: { said: "Added.", account: { id: "n3", sign_in_command: null } } }]).calls });
    assert.equal(none.words.noKey, false);
  });
  await scene("a model the server does not list is said by what the key's request answers", async () => {
    const start = formRules.formOf(serverAccount);
    const f = { ...start, model: "llama-9", password: "sk-typed" };
    const { calls } = fake([
      { r: { said: "", account: { id: "s1", sign_in_command: null } } },
      { r: { said: "Key kept.", usage: { ok: true, model_listed: false, models: ["a"] } } },
    ]);
    const end = await saveRules.saveAccount({ form: f, account: serverAccount, kinds, apis, start, calls, chosen: { kind: "save", offer: false, useIt: false } });
    assert.equal(end.how, "saved-with-words");
    assert.match(end.words.modelNote, /does not list llama-9; it offers a\./);
  });
  await scene("a server's key the server refuses is said as the note, and nothing of keeping it", async () => {
    const start = formRules.formOf(serverAccount);
    const f = { ...start, model: "llama-4", password: "sk-bad" };
    const { calls, log } = fake([
      { r: { said: "", account: { id: "s1", sign_in_command: null } } },
      { r: { said: "The server didn’t accept the key.", usage: { password: "refused" } } },
    ]);
    const end = await saveRules.saveAccount({ form: f, account: serverAccount, kinds, apis, start, calls, chosen: { kind: "save", offer: false, useIt: false } });
    assert.equal(end.how, "saved-with-words");
    assert.equal(end.words.modelNote, "The server didn’t accept the key.");
    assert.equal(end.words.keyNote, null);
    assert.deepEqual(log.map((l) => l[1]), ["/api/accounts/s1", "/api/accounts/s1/key"]);
    assert.equal(log[1][2].key, "sk-bad");
  });
  // A key's request refused after the account was saved: the account is saved, and the words say the key was not kept.
  await scene("a key that could not be kept is said as saved-without-its-key, in the note of a key account and of a server's password", async () => {
    const start = formRules.startOf(null, kinds, here);
    // A new server account with its password typed: the account is saved, then the key's request is refused.
    const fs = { ...start, way: "server", label: "Mine", base_url: "http://192.0.2.50:8000", model: "llama-4", password: "sk-typed" };
    const { calls, log } = fake([
      { r: { said: "", account: { id: "n1", sign_in_command: null } } },
      { error: "no room" },
    ]);
    const end = await saveRules.saveAccount({ form: fs, account: null, kinds, apis, start, calls, chosen: { kind: "save", offer: true, useIt: false } });
    assert.equal(end.how, "saved-with-words");
    assert.equal(end.words.modelNote, "The account is saved, but its key was not kept: no room");
    assert.equal(end.words.keyNote, null);
    assert.deepEqual(log.map((l) => l[1]), ["/api/accounts", "/api/accounts/n1/key"]);
    // The same for a key account: there the words are in keyNote.
    const fk = { ...start, way: "key", keyMode: "provider", api: "anthropic", label: "Mine", key: "sk-test" };
    const k2 = fake([{ r: { said: "Saved.", account: { id: "n2", sign_in_command: null } } }, { error: "no room" }]);
    const end2 = await saveRules.saveAccount({ form: fk, account: null, kinds, apis, start, calls: k2.calls, chosen: { kind: "save", offer: true, useIt: false } });
    assert.equal(end2.how, "saved-with-words");
    assert.equal(end2.words.keyNote, "The account is saved, but its key was not kept: no room");
    assert.equal(end2.words.modelNote, null);
  });
  await scene("a server that does not list the account's model says so, and the account is kept as typed", async () => {
    const start = formRules.formOf(serverAccount);
    const f = { ...start, model: "llama-9" };
    const { calls } = fake([{ r: { said: "", account: { id: "s1", sign_in_command: null }, model_check: { model: "llama-9", listed: false, offers: ["llama-3"] } } }]);
    const end = await saveRules.saveAccount({ form: f, account: serverAccount, kinds, apis, start, calls, chosen: { kind: "save", offer: false, useIt: false } });
    assert.equal(end.how, "saved-with-words");
    assert.match(end.words.modelNote, /does not list llama-9; it offers llama-3/);
  });
  await scene("a refusal is the server's words, and nothing is kept past it", async () => {
    const start = formRules.startOf(null, kinds, here);
    const f = { ...start, way: "key", keyMode: "provider", api: "anthropic", label: "Mine", key: "sk-test" };
    const { calls } = fake([{ error: "The name is taken." }]);
    const end = await saveRules.saveAccount({ form: f, account: null, kinds, apis, start, calls, chosen: { kind: "save", offer: true, useIt: false } });
    assert.deepEqual(end, { how: "refused", words: "The name is taken." });
  });
  // The rules of an agent's form (lib/agentDraft.ts) and of what it can be set to run as (lib/agentRuns.ts): the rules
  // of pages/AgentPanel.tsx, judged without a browser.
  const draftRules = await load("agentDraft");
  const runRules = await load("agentRuns", { "./accounts": 'export * from "./accounts.mjs";' });
  const anAccount = (id, extra) => ({ id, label: id, kind: "claude", kind_name: "Claude Code", default: false, program: "claude", found: true,
    version: "1.0", version_error: null, login_dir: null, sign_in_file: null, signed_in: "yes", base_url: null, api: null, api_name: null,
    key_header: null, context_tokens: null, key: null, usage: { known: false }, sign_in_method: null, expires: null, sign_in_unknown_why: null,
    sign_in_command: null, offered: true, always_offered: false, ...extra });
  // Accounts, all offered and installed: `claude` (Claude Code's own login, the default and the one new work runs as),
  // `codex` (Codex's own login, the default) and `work` (a second login of Claude Code).
  const signedIn = anAccount("claude", { default: true, always_offered: true, new_work_default: true });
  const notSigned = { ...signedIn, signed_in: "no", sign_in_command: "claude login" };
  const codexA = anAccount("codex", { kind: "codex", kind_name: "Codex", default: true, program: "codex" });
  const workA = anAccount("work");
  const accs = [notSigned, codexA, workA];
  // The worked examples' accounts answering: claude is not signed in, work is, and codex is not either -- preferredLogin
  // takes the first signed-in login, whatever its kind, so the login new work runs as is `work`.
  const accsAt = [notSigned, { ...codexA, signed_in: "no" }, workA];
  const KINDS = [{ kind: "claude", name: "Claude Code" }, { kind: "codex", name: "Codex" }, { kind: "pi", name: "Pi", needs_model_server: true }];
  const agentFile = { id: "a", name: "A", about: "Old", kind: "claude", account: "", model: "", effort: "", mode: "", tools: [], instructions: "Old", workspace: "" };
  check("a new agent's form stands at the blank program until the programs answer, then at the login new work runs as", () => {
    const first = draftRules.firstOf(null, { begun: "ws" });
    assert.deepEqual(first, { ...draftRules.BLANK, workspace: "ws" });
    assert.equal(first.kind, "claude");
    assert.equal(first.account, "");
    assert.deepEqual(draftRules.keptOf(first, first, { isNew: true, chose: false }), {});
    // The programs answer, and codex is this machine's default: the form moves to codex and its own login.
    const onCodex = draftRules.onDefault(first, "codex");
    assert.equal(onCodex.kind, "codex");
    assert.equal(onCodex.account, "");
    assert.deepEqual(draftRules.keptOf(first, onCodex, { isNew: true, chose: false }), {});
    // A model or a thinking level the person has picked: nothing of it is moved.
    assert.equal(draftRules.onDefault({ ...first, model: "sonnet" }, "codex").kind, "claude");
    // The accounts answer, and the form moves to the login new work runs as (work, a second login of claude).
    const preferred = accounts.preferredLogin(accsAt);
    assert.equal(preferred.id, "work");
    const onWork = draftRules.onAccounts(onCodex, preferred);
    assert.equal(onWork.kind, "claude");
    assert.equal(onWork.account, "work");
    // All through this nothing counts as changed, and nothing is kept as unsaved.
    assert.deepEqual(draftRules.keptOf(first, onWork, { isNew: true, chose: false }), {});
    // claude is signed in after all, and the accounts answer again: the form goes back to claude's own login.
    const back = draftRules.onDefault(onWork, "claude");
    assert.deepEqual(back, { ...onWork, account: "" });
    assert.deepEqual(draftRules.keptOf(first, back, { isNew: true, chose: false }), {});
    // The same when the person had typed a name in between: the name alone is kept as unsaved.
    const typed = { ...onWork, name: "Mine" };
    assert.deepEqual(draftRules.keptOf(first, draftRules.onDefault(typed, "claude"), { isNew: true, chose: false }), { name: "Mine" });
    // And when they had named a model in between: it keeps the way it stands.
    const named = { ...onWork, model: "sonnet" };
    assert.equal(draftRules.onDefault(named, "claude").account, "work");
    // Both move: the default program is codex and the account stands at work: the form takes codex and its own login.
    const moved = draftRules.onDefault({ ...first, account: "work" }, "codex");
    assert.equal(moved.kind, "codex");
    assert.equal(moved.account, "");
    // A login the person picked under "Runs as" is kept of the new agent's draft, so opening it again counts as chosen.
    const chosen = draftRules.keptOf(first, { ...first, ...runRules.pickOf("work", first, accsAt) }, { isNew: true, chose: true });
    assert.deepEqual(chosen, { kind: "claude", account: "work" });
    assert.equal(draftRules.choseBefore(chosen), true, `chosen=${JSON.stringify(chosen)}`);
    // Already at claude with its own login: the very same draft, so nothing is drawn anew.
    const at = { ...first };
    assert.equal(draftRules.onDefault(at, "claude"), at);
    // An agent that is there: the accounts' answer leaves its file alone.
    assert.equal(draftRules.firstOf(agentFile, { begun: "", newWork: { kind: "claude", id: "work" } }).instructions, "Old");
  });
  check("a new agent keeps its model, and with it how it runs as, when the accounts answer", () => {
    // Model "sonnet" picked at claude with no account, nothing else; then the accounts answer.
    const first = draftRules.firstOf(null, { begun: "" });
    const d = { ...first, model: "sonnet" };
    const stayed = draftRules.onAccounts(d, accounts.preferredLogin(accsAt));
    // It stays at claude, account "".
    assert.equal(stayed.kind, "claude");
    assert.equal(stayed.account, "");
    // Kept as unsaved: the model, and with it kind "claude" and account "".
    assert.deepEqual(draftRules.keptOf(first, stayed, { isNew: true, chose: false }), { model: "sonnet", kind: "claude", account: "" });
  });
  check("the same tools in another order are no change, and the file's own messages and suggests stand as the menu's empty", () => {
    const d = draftRules.draftOf({ ...agentFile, tools: ["b", "a"], messages: "both", suggests: "self" });
    assert.equal(d.messages, "");
    assert.equal(d.suggests, "");
    assert.ok(draftRules.same(d, { ...d, tools: ["a", "b"] }));
    assert.deepEqual(draftRules.changes(d, { ...d, tools: ["a", "b"] }), {});
    assert.equal(draftRules.same(d, { ...d, model: "sonnet" }), false);
  });
  check("the person's changes go on the file that changed meanwhile, and what is kept says only what they changed", () => {
    const first = draftRules.draftOf(agentFile);
    const mine = { ...first, instructions: "Mine" };
    // The file changes in `about`: the form has the newer `about` and "Mine", and only the instructions are kept.
    const newer = draftRules.draftOf({ ...agentFile, about: "New" });
    assert.deepEqual(draftRules.putOn(newer, first, mine), { ...newer, instructions: "Mine" });
    assert.deepEqual(draftRules.keptOf(newer, { ...newer, instructions: "Mine" }, { isNew: false, chose: false }), { instructions: "Mine" });
    // The file changes in the instructions too: "Mine" stays on it, and counts as changed.
    const theirs = draftRules.draftOf({ ...agentFile, instructions: "Theirs" });
    assert.deepEqual(draftRules.putOn(theirs, first, mine), { ...theirs, instructions: "Mine" });
    assert.deepEqual(draftRules.keptOf(theirs, mine, { isNew: false, chose: false }), { instructions: "Mine" });
    // The file says "Mine" itself: nothing is changed, and nothing is kept.
    assert.deepEqual(draftRules.keptOf(draftRules.draftOf({ ...agentFile, instructions: "Mine" }), mine, { isNew: false, chose: false }), {});
    // Something kept as unsaved (`about` "Kept") for an agent whose file has newer instructions now: opened, the form
    // has the kept `about` and the newer instructions.
    const newerFile = draftRules.draftOf({ ...agentFile, instructions: "Newer" });
    assert.deepEqual(draftRules.opened(newerFile, { about: "Kept" }), { ...newerFile, about: "Kept" });
  });
  check("what a save sends trims what was typed, and names the workspace, messages and suggests only when they apply", () => {
    const d = { ...draftRules.BLANK, name: "  A  ", about: " about ", model: " sonnet ", workspace: "ws" };
    const body = draftRules.saveBody(d, { start: null, messagesKnown: false, suggests: ["self", "org"] });
    assert.equal(body.name, "A");
    assert.equal(body.about, "about");
    assert.equal(body.model, "sonnet");
    assert.equal(body.workspace, "ws");
    assert.equal("messages" in body, false);
    assert.equal(body.suggests, "");
    // The file's workspace: in only when it differs, also when it is taken back to "".
    const start = { ...agentFile, workspace: "ws" };
    assert.equal("workspace" in draftRules.saveBody({ ...d, workspace: "ws" }, { start, messagesKnown: true, suggests: [] }), false);
    assert.equal(draftRules.saveBody({ ...d, workspace: "" }, { start, messagesKnown: true, suggests: [] }).workspace, "");
    // The messages key only where the page knows that choice.
    assert.equal(draftRules.saveBody(d, { start, messagesKnown: true, suggests: [] }).messages, "");
    // `suggests` only when there are such words: none here, so the key is not in.
    assert.equal("suggests" in draftRules.saveBody(d, { start: null, messagesKnown: false, suggests: [] }), false);
    // A new agent with no workspace: the key is not in.
    assert.equal("workspace" in draftRules.saveBody({ ...draftRules.BLANK, workspace: "" }, { start: null, messagesKnown: false, suggests: [] }), false);
  });
  check("what can be picked under \"Runs as\": the logins of this machine, and the file's own when this machine does not list it", () => {
    assert.equal(runRules.readyOf({ kind: "claude", account: "ghost" }, accs).words, "Account not known");
    assert.equal(runRules.readyOf({ kind: "claude", account: "" }, undefined), null);
    // Account "old", not among the accounts: one choice more, at the end.
    const opts = runRules.runsOptionsOf({ kind: "claude", account: "old" }, accs, KINDS);
    const last = opts[opts.length - 1];
    assert.equal(last.value, "old");
    assert.equal(last.label, "old");
    assert.equal(last.description, "Not in this machine’s settings");
    // A kind that runs only on a model server, with no account; and a kind Accounts doesn't list.
    assert.equal(runRules.runsOptionsOf({ kind: "pi", account: "" }, accs, KINDS).at(-1).description, "Runs only on a model server of yours: pick one of its accounts");
    assert.equal(runRules.runsOptionsOf({ kind: "codex", account: "" }, [notSigned, workA], KINDS).at(-1).description, "Not on this machine");
    // While the accounts have not answered: that one choice alone, with no description.
    const alone = runRules.runsOptionsOf({ kind: "claude", account: "" }, undefined, KINDS);
    assert.equal(alone.length, 1);
    assert.equal(alone[0].description, undefined);
  });
  check("a pick under \"Runs as\" keeps the model for the same program, empties it for another, and does nothing for an id Accounts does not list", () => {
    const first = draftRules.firstOf(null, { begun: "" });
    const atOwn = { ...first, model: "sonnet", effort: "low" };
    // `work`, the same program: the model and the thinking level are not in the pick, so they stay.
    assert.deepEqual(runRules.pickOf("work", atOwn, accs), { account: "work" });
    // `codex`, another program: kind and account come with it, the model and the level empty.
    assert.deepEqual(runRules.pickOf("codex", atOwn, accs), { kind: "codex", account: "", model: "", effort: "" });
    // An id that Accounts doesn't list changes nothing.
    assert.equal(runRules.pickOf("ghost", atOwn, accs), null);
    assert.equal(runRules.pickOf("work", atOwn, undefined), null);
    // Kept as unsaved: kind "codex", account "". Closed by going to another page and opened again: codex still, and
    // the person has chosen how it thinks, so the accounts' answer no longer moves it.
    const kept = draftRules.keptOf(first, { ...atOwn, ...runRules.pickOf("codex", atOwn, accs) }, { isNew: true, chose: true });
    assert.deepEqual(kept, { kind: "codex", account: "" });
    assert.equal(draftRules.choseBefore(kept), true);
    assert.deepEqual(draftRules.opened(first, kept), { ...first, kind: "codex", account: "" });
  });
  check("a model and a thinking level the program no longer offers stay as the last choice, and the model is said gone only where the program lists models", () => {
    const claudeProg = { found: true, models: [{ value: "", name: "" }, { value: "sonnet", name: "Sonnet" }], efforts: ["low", "high"] };
    const codexProg = { found: true, models: [], efforts: [] };
    const opts = runRules.modelOptionsOf("gone-1", claudeProg);
    assert.equal(opts.at(-1).value, "gone-1");
    assert.equal(opts.at(-1).description, "As its file names it");
    assert.deepEqual(opts.map((o) => o.value), ["", "sonnet", "gone-1"]);
    assert.ok(runRules.modelGone("gone-1", undefined, claudeProg));
    assert.ok(runRules.modelGone("gone-1", { model: null }, claudeProg));
    // The account has a model of its own: not said to be gone.
    assert.equal(runRules.modelGone("gone-1", { model: "theirs" }, claudeProg), false);
    // A program that lists no models: not said to be gone.
    assert.equal(runRules.modelGone("gone-1", undefined, codexProg), false);
    // With codex, which lists no models: "gone-1" stays a choice, with the same description.
    assert.deepEqual(runRules.modelOptionsOf("gone-1", codexProg).map((o) => o.value), ["", "gone-1"]);
    assert.equal(runRules.modelOptionsOf("gone-1", codexProg).at(-1).description, "As its file names it");
    // "max" stays the last choice with claude, whose own efforts are low and high.
    assert.deepEqual(runRules.effortOptionsOf("max", claudeProg, ["low", "medium"]).map((o) => o.value), ["", "low", "high", "max"]);
    // The thinking levels are those of the choices when the program names none; its own when it does.
    assert.deepEqual(runRules.effortOptionsOf("max", codexProg, ["low", "medium"]).map((o) => o.value), ["", "low", "medium", "max"]);
    assert.equal(runRules.effortOptionsOf("max", codexProg, ["low", "medium"]).at(-1).description, "As its file names it");
    assert.deepEqual(runRules.effortOptionsOf("", claudeProg, ["low", "medium"]).map((o) => o.value), ["", "low", "high"]);
  });
  check("the sentence under \"Runs as\" says what it runs, whether it is here and signed in, and where another login comes from", () => {
    const d = { kind: "claude", account: "" };
    const prog = { found: true };
    assert.equal(runRules.runsHelpOf(d, [signedIn], prog, KINDS, null), "It runs Claude Code. Accounts adds another login, key or model server.");
    assert.equal(runRules.runsHelpOf(d, [notSigned], prog, KINDS, null), "It runs Claude Code. Sign it in: claude login. Accounts adds another login, key or model server.");
    assert.equal(runRules.runsHelpOf(d, [{ ...signedIn, found: false }], prog, KINDS, null), "It runs Claude Code. It is not installed on this machine: see Agent programs below. Accounts adds another login, key or model server.");
    // The account this machine does not list, and the program not found: the program's own place is asked.
    assert.equal(runRules.runsHelpOf(d, [], { found: false }, KINDS, null), "It runs Claude Code. It is not installed on this machine: see Agent programs below. Accounts adds another login, key or model server.");
    // Accounts that failed to load: its words alone.
    assert.equal(runRules.runsHelpOf(d, [signedIn], prog, KINDS, "no answer"), "Accounts didn’t load: no answer");
  });
  // The theme's role classes the page's source uses are built into ui.css: a class with no rule draws nothing (a
  // status pill with no fill) and nothing else says so.
  check("every class of a theme role the page uses (bg-wb-s-green-bg and the like) has a rule in the built ui.css", () => {
    const css = readFileSync(fileURLToPath(new URL("../web/ui.css", import.meta.url)), "utf8");
    const used = new Set();
    const walk = (dir) => {
      for (const e of readdirSync(dir, { withFileTypes: true })) {
        const f = join(dir, e.name);
        if (e.isDirectory()) walk(f);
        else if (/\.(tsx|ts)$/.test(e.name)) for (const m of readFileSync(f, "utf8").matchAll(/(?<![\w-])(?:[a-z-]+:)*(?:bg|text|border|ring|fill|stroke|outline)-wb-[a-z-]+(?:\/\d+)?(?![\w-])/g)) used.add(m[0]);
      }
    };
    walk(join(app, "src"));
    const esc = (c) => c.replace(/[:/]/g, (x) => `\\${x}`);
    const missing = [...used].filter((c) => !css.includes(`.${esc(c)}`));
    assert.ok(used.size > 10, `only ${used.size} found`);
    assert.deepEqual(missing, []);
  });
  const wbId = await load("id", {}, "src/components/workbench");
  check("newId returns unique ids even when crypto.randomUUID is absent (plain-HTTP LAN origins)", () => {
    const prev = globalThis.crypto?.randomUUID;
    const desc = Object.getOwnPropertyDescriptor(globalThis.crypto, "randomUUID");
    try {
      Object.defineProperty(globalThis.crypto, "randomUUID", { value: undefined, configurable: true });
      const a = wbId.newId();
      const b = wbId.newId();
      assert.ok(a && b && a !== b, `${a} vs ${b}`);
    } finally {
      if (desc) Object.defineProperty(globalThis.crypto, "randomUUID", desc);
      else if (prev) Object.defineProperty(globalThis.crypto, "randomUUID", { value: prev, configurable: true });
    }
  });
  // The working line: what the agent does now, and since when the step still running began.
  // A reason's line: one short plain sentence; what a program printed is never the line (old records included).
  const plain = await load("plain");
  // The refusal as it was kept on Dec 21: a person's push check naming every commit's address, all in the reason.
  const dump = "the push to origin (https://github.com/acme/widget) for the check was refused or failed: `git push` ended with 1: push-check: refused, nothing was pushed (acme/widget is public). "
    + Array.from({ length: 16 }, (_, i) => `commit ${String(i).padStart(12, "0")} author: [identity] an address that is not on your list (not shown)`).join(" ")
    + " Change the commits (git commit --amend, git rebase) and push again. error: failed to push some refs to 'https://github.com/acme/widget'";
  check("a reason that carries a program's words shows only the words before them, and says there is more", () => {
    const got = plain.plainWhy(dump);
    assert.equal(got.head, "the push to origin (https://github.com/acme/widget) for the check was refused or failed…");
    assert.equal(got.more, true);
  });
  check("no reason's line is longer than the limit or more than one line, whatever it is", () => {
    const many = [dump, "x".repeat(5000), `${"word ".repeat(300)}`, "first line\nsecond line", "a: b; ".repeat(200), `it ended with 101: ${"y".repeat(900)}`];
    for (const text of many) {
      const { head, more } = plain.plainWhy(text);
      assert.ok(head.length <= plain.LINE_MAX + 1 && !head.includes("\n") && more, JSON.stringify(head));
    }
  });
  check("a short reason on one line is shown as it is, with nothing under Details", () => {
    for (const text of ["it ended with 1; 1 test failed: tests/test_calc.py::test_add", "no check of the project's CI started on the pushed commit within 4 minutes"]) {
      assert.deepEqual(plain.plainWhy(text), { head: text, more: false });
    }
    assert.deepEqual(plain.plainWhy(""), { head: "", more: false });
    assert.deepEqual(plain.plainWhy(undefined), { head: "", more: false });
  });
  // A search that goes through one of the person's accounts (lib/searches.ts): what the tool's name says of it, and the
  // words its card is made of. Its name is "web search through the account ID", the id holding no space.
  const finds = await load("searches", { "./figures": 'export * from "./figures.mjs";' });
  const NOT_A_SEARCH = [["an id that never comes", "web search through the account "], ["accounts, not one",
    "web search through the accounts x"], ["a capital W", "Web search through the account x"], ["a tool the person added",
    "mcp__x__web search through the account y"], ["no tool at all", undefined], ["the empty name", ""], ["nothing", null], ["a number", 7]];
  check("a search through an account is told from a search of the web, and from no search at all", () => {
    same(finds.searchOf("WebSearch"), { account: null }, "case 1");
    same(finds.searchOf("web search through the account claude"), { account: "claude" }, "case 2");
    same(finds.searchOf("web search through the account work-2"), { account: "work-2" }, "case 3");
    for (const [what, name] of NOT_A_SEARCH) same(finds.searchOf(name), null, what);
  });
  // Turns and searches counted together (lib/searches.ts): what ran, and what a row does not know. An answer without
  // the fields counts as 0. The cases are numbered, for an assertion's message holds no account's id.
  check("turns and searches are said together, and none of both is 0 turns", () => {
    assert.equal(finds.ran(1, 0), "1 turn", "case 1");
    assert.equal(finds.ran(0, 3), "3 searches", "case 2");
    assert.equal(finds.ran(1, 3), "1 turn and 3 searches", "case 3");
    assert.equal(finds.ran(0, 0), "0 turns", "case 4");
    assert.equal(finds.ran(undefined, undefined), "0 turns", "case 5");
    assert.equal(finds.ran(2, 1), "2 turns and 1 search", "case 6");
    // The counts keep the thousands separator, as the Turns card's does.
    assert.equal(finds.ran(1234, 0), "1,234 turns", "case 7");
    assert.equal(finds.ran(0, 2500), "2,500 searches", "case 8");
    assert.equal(finds.ran(1200, 30), "1,200 turns and 30 searches", "case 9");
  });
  check("what a row does not know is turns and searches together, and a row with either ran", () => {
    same(finds.missingOf({ turns_without_cost: 1, searches_without_cost: 2, turns_without_tokens: 3, searches_without_tokens: 0 }), { cost: 3, tokens: 3 }, "case 1");
    same(finds.missingOf({}), { cost: 0, tokens: 0 }, "case 2");
    // A turn with a cost and a search without one, and the other way round.
    same(finds.missingOf({ turns_without_tokens: 2, searches_without_cost: 1 }), { cost: 1, tokens: 2 }, "case 3");
    assert.ok(finds.somethingRan({ turns: 1 }), "case 4");
    assert.ok(finds.somethingRan({ searches: 1 }), "case 5");
    assert.ok(!finds.somethingRan({ turns: 0, searches: 0 }), "case 6");
    assert.ok(!finds.somethingRan({}), "case 7");
  });
  check("a search's card says it wants to search the web, and an account's names the account it goes through", () => {
    same(finds.searchWords({ account: null }), ["wants to search the web", "search the web"], "case 1");
    // Cases 2 and 3: the words of `searchOf`, as `askTitle` gives them.
    for (const [n, id] of [[2, "claude"], [3, "work-2"]]) {
      same(finds.searchWords(finds.searchOf(`web search through the account ${id}`)),
        ["wants to search the web", `search the web through the account ${id}`], `case ${n}`);
    }
  });
  const convo = await load("conversation", { "../lib/ownTools": 'export * from "./ownTools.mjs";', "../lib/words": 'export * from "./words.mjs";', "../lib/searches": 'export * from "./searches.mjs";', "../lib/figures": "export const cost = () => \"\";", "../lib/plain": 'export * from "./plain.mjs";' }, "src/task");
  check("a search of the web says the same whatever account it goes through", () => {
    // One message of its own for each, naming only the case: `same`, so that the words it fell back on are not printed.
    const said = ["Searched the web for “x”", "searching the web", "web"];
    for (const [n, tool] of [[1, "WebSearch"], [2, "web search through the account work-2"]]) {
      const s = convo.stepWords(tool, { query: "x" });
      same([s.done, s.doing, s.cat], said, `case ${n}`);
    }
  });
  check("a check that could not run says its reason's line, and keeps the whole reason for Details", () => {
    const blocks = convo.buildConversation([{ id: 1, kind: "check", ts: 10, data: { state: "error", by: "workroom", why: dump, command: "make ci", head: "eef0431", duration_ms: 40200 } }], {}, undefined, { task: 19, project: 1 });
    const c = blocks.find((b) => b.t === "check");
    assert.equal(c.words, "✕ The check could not run: the push to origin (https://github.com/acme/widget) for the check was refused or failed… · 40.2 s");
    assert.equal(c.why, dump);
    assert.equal(c.failed, false);
  });
  check("a name that starts with a word in capitals keeps it when it starts a phrase", () => {
    assert.equal(words.lower1("MCP Tool fetch"), "MCP Tool fetch");
    assert.equal(words.lower1("Read file"), "read file");
  });
  check("each of the agent's own checks is one line, though one waits while another goes", () => {
    const ev = (id, data) => ({ id, kind: "note", ts: id, data: { text: "x", ...data } });
    const events = [
      ev(1, { check_try: "running", run: 1, command: "a" }), ev(2, { check_try: "waiting", run: 2, command: "b" }),
      ev(3, { check_try: "waiting", run: 3, command: "c" }), ev(4, { check_try: "passed", run: 1, command: "a", output: "one", duration_ms: 1000 }),
      ev(5, { check_try: "running", run: 2, command: "b" }), ev(6, { check_try: "dropped", run: 3, command: "c" }),
    ];
    const lines = (list) => convo.buildConversation(list, {}, undefined, { task: 7, project: 1 }).filter((b) => b.t === "tried").map((b) => [b.command, b.state, b.output]);
    assert.deepEqual(lines(events), [["a", "passed", "one"], ["b", "running", ""], ["c", "dropped", ""]]);
    // One that waits for the one before it, then for the machine, then goes.
    const room = ["waiting", "room", "running", "passed"].map((s, i) => ev(i + 1, { check_try: s, run: 1, command: "a" }));
    assert.deepEqual([1, 2, 3, 4].map((n) => lines(room.slice(0, n)).map((l) => l[1]).join()), ["waiting", "room", "running", "passed"]);
    // A restart of Workroom ended one that went and one that waited: each line is closed, and the page shows a time for neither.
    const cut = [...events.slice(0, 5), ev(7, { check_try: "cut", run: 2, command: "b", began: true, went_s: 240 }), ev(8, { check_try: "cut", run: 3, command: "c", began: false })];
    assert.deepEqual(convo.buildConversation(cut, {}, undefined, { task: 7, project: 1 }).filter((b) => b.t === "tried").map((b) => [b.command, b.state, b.began, b.secs]),
      [["a", "passed", false, 1], ["b", "cut", true, null], ["c", "cut", false, null]], "and no time is shown for it: when it ended is only about known");
    // Of what was tried in a copy: its line knows it from its start on, also once a restart cut it.
    const thrown = (...list) => convo.buildConversation(list, {}, undefined, { task: 7, project: 1 }).map((b) => [b.t, b.thrown]);
    for (const [kind, t] of [["check_try", "tried"], ["check_quick", "quick"]]) {
      const [waits, runs, ends] = [ev(1, { [kind]: "waiting", run: 1 }), ev(2, { [kind]: "running", run: 1, tried: true }), ev(3, { [kind]: "cut", run: 1, began: true })];
      assert.deepEqual([thrown(waits), thrown(waits, runs), thrown(waits, runs, ends)], [[[t, false]], [[t, true]], [[t, true]]]);
    }
    // As conversations from before runs had a number keep them.
    const old =[ev(1, { check_try: "running", command: "a" }), ev(2, { check_try: "failed", command: "a" }), ev(3, { check_try: "running", command: "b" })];
    assert.deepEqual(lines(old), [["a", "failed", ""], ["b", "running", ""]]);
  });
  check("a check that is not known to have passed is neither a pass nor a failure, and says why", () => {
    const why = "it ended without an error, but only its last part, `tail -5`, decided";
    const build = (e) => convo.buildConversation([{ id: 1, ts: 1, ...e }], {}, undefined, { task: 7, project: 1 })[0];
    const own = build({ kind: "check", data: { state: "unsure", by: "workroom", why, command: "make test | tail -5", head: "abc1234", duration_ms: 1000 } });
    assert.deepEqual([own.passed, own.failed, own.unsure, own.sent], [false, false, true, true], "there is no failure to send");
    assert.match(own.words, /^\? It is not known whether the project's check passed: it ended without an error, but only its last part/);
    const tried = build({ kind: "note", data: { check_try: "unsure", run: 1, command: "x | tail", why } });
    assert.deepEqual([tried.t, tried.state, tried.why], ["tried", "unsure", why]);
    const after = build({ kind: "note", data: { after_finish: "unsure", summary: "It is not known to have gone well.", warn: true } });
    assert.deepEqual([after.t, after.ok, after.unsure], ["afterEnd", false, true]);
    assert.deepEqual(words.CHECK_WORDS.unsure, ["check not sure", "warn"]);
  });
  check("Workroom's run_check reads as a check of the work, as either kind of agent names it", () => {
    // An ACP call titled with the tool's bare name, or with its command, reads as the file or the program.
    assert.equal(convo.stepWords("read", { path: "src/app.py" }, "acp:read").done, "Read src/app.py");
    assert.equal(convo.stepWords("edit", { path: "src/app.py" }, "acp:edit").done, "Edited src/app.py");
    assert.equal(convo.stepWords("python3 -m py_compile a.py", { command: "python3 -m py_compile a.py" }, "acp:execute").done, "Ran python3");
    assert.equal(convo.stepWords("bash", { command: "ls -la" }, "acp:execute").done, "Listed files");
    // The shell's own words are no program's name: a loop is what it runs.
    for (const [command, done] of [["for f in *.docx; do python3 read.py \"$f\"; done", "Ran python3"], ["for f in a b\ndo\n  cat $f\ndone", "Read a file"],
      ["if grep -q a b; then echo c; fi", "Searched the files"], ["# look first\nset -e\ncd in && ls", "Listed files"], ["for f in a; do", "Ran a command"], ["format x", "Ran format x"], ["dotnet build", "Ran dotnet build"]]) {
      assert.equal(convo.stepWords("Bash", { command }, null).done, done, command);
    }
    assert.equal(convo.stepWords("Read hello.txt", { path: "hello.txt" }, "acp:read").done, "Read hello.txt", "a title of the agent's own stays");
    assert.equal(convo.stepWords("Run the tests", { command: "make test" }, "acp:execute").done, "Run the tests");
    // Antigravity CLI's own names, read as a command's only where a command is asked for.
    assert.equal(convo.stepWords("npm test", { CommandLine: "npm test", toolSummary: "Run the tests" }, "acp:execute").done, "Run the tests");
    assert.equal(convo.stepWords("acp:execute", { CommandLine: "npm test" }, "acp:execute").done, "Ran npm test");
    assert.deepEqual(["acp:other", "mcp__x__run", "Bash"].map((tool) => words.commandIn(tool, { CommandLine: "ls" }).line), ["", "", ""]);
    assert.deepEqual([["a", "b"], ["a", 1], {}, ""].map((command) => words.commandIn("acp:execute", { command }).byWords), [true, false, false, false]);
    // By its words only where nothing else stands beside it, as the server reads it.
    const agy = { CommandLine: "npm test", WaitMsBeforeAsync: 5000, toolSummary: "Test", NotificationTimeoutSeconds: 60 };
    for (const [more, byWords] of [[{}, true], [{ Cwd: "/srv" }, false], [{ command: "npm test" }, false], [{ command: null }, false], [{ args: [] }, false],
      [{ WaitMsBeforeAsync: "5000" }, false], [{ toolSummary: 3 }, false], [{ CommandLine: "" }, false], [{ CommandLine: " " }, false], [{ CommandLine: ["ls"] }, false]]) {
      assert.equal(words.commandIn("acp:execute", { ...agy, ...more }).byWords, byWords, JSON.stringify(more));
    }
    for (const [name, kind] of [["MCP Tool run_check", "acp:other"], ["mcp__workroom__run_check", null]]) {
      assert.equal(convo.stepWords(name, {}, kind).doing, "checking its work", name);
    }
  });
  check("a quick check is a block of its own, in words that fit any work, and never a check", () => {
    const note = (id, data) => ({ id, kind: "note", ts: id, data: { command: "sh words.sh", ...data } });
    const started = note(1, { check_quick: "running", output: "letter two.txt:3: a word\n" });
    const runs = convo.buildConversation([started], {}, undefined, { task: 1, project: 1 });
    assert.deepEqual(runs.map((b) => [b.t, b.state, b.output]), [["quick", "running", "letter two.txt:3: a word\n"]], "what it printed so far shows while it runs");
    for (const state of ["nothing", "found", "unsure", "error"]) {
      const blocks = convo.buildConversation([started, note(2, { check_quick: state, duration_ms: 1200, output: "all of it" })], {}, undefined, { task: 1, project: 1 });
      assert.deepEqual(blocks.map((b) => [b.t, b.state, b.output, b.secs]), [["quick", state, "all of it", 1.2]], "its start and its end are one block");
    }
    // One that waits for another is one block too, joined by its number, and the other's end is not its own.
    const steps = [note(1, { check_quick: "running", run: 1 }), note(2, { check_quick: "waiting", run: 2 }), note(3, { check_quick: "found", run: 1 }), note(4, { check_quick: "running", run: 2 })];
    const states = (events) => convo.buildConversation(events, {}, undefined, { task: 1, project: 1 }).map((b) => [b.t, b.run, b.state]);
    assert.deepEqual(states(steps), [["quick", 1, "found"], ["quick", 2, "running"]]);
    assert.deepEqual(states([...steps.slice(0, 2), note(3, { check_quick: "dropped", run: 2 })]), [["quick", 1, "running"], ["quick", 2, "dropped"]]);
    assert.deepEqual(states([...steps.slice(0, 2), note(3, { check_quick: "cut", run: 1 }), note(4, { check_quick: "cut", run: 2 })]), [["quick", 1, "cut"], ["quick", 2, "cut"]], "a restart of Workroom closes both");
    const room = ["waiting", "room", "running", "nothing"].map((s, i) => note(i + 1, { check_quick: s, run: 1 }));
    assert.deepEqual([1, 2, 3, 4].map((n) => states(room.slice(0, n))), ["waiting", "room", "running", "nothing"].map((s) => [["quick", 1, s]]));
    const called = convo.stepWords("mcp__workroom__run_check", { quick: true }, null);
    assert.equal(called.doing, "running the project's quick check");
    assert.ok(!/test/.test(called.doing + called.done));
  });
  check("a quick check Workroom ran after a turn says who has what it found, and offers it only while it is the newest", () => {
    const note = (id, data) => ({ id, kind: "note", ts: id, data });
    const quick = (id, state, run) => note(id, { check_quick: state, run, command: "sh words.sh", after_turn: true });
    const last = (events) => { const b = convo.buildConversation(events, {}, undefined, { task: 7, project: 1 }).filter((x) => x.t === "quick").at(-1); return [b.state, b.sent, b.who]; };
    const found = [quick(1, "running", 1), quick(2, "found", 1)];
    assert.deepEqual(last(found), ["found", false, ""], "what it found can be sent");
    const held = note(3, { quick_held: "busy", send: true, text: "Not sent to the agent: it was working." });
    assert.deepEqual(last([...found, held]), ["found", false, "Not sent to the agent: it was working."]);
    assert.deepEqual(last([...found, note(3, { quick_fix: 1, of: 2, text: "x" })]), ["found", true, "The agent has it: Workroom sent it to put right (1 of 2 in a row)."]);
    // One that was not needed any more says why in its line, and a check that sent the item back is followed by where it went.
    const why = (text) => convo.buildConversation([quick(1, "running", 1), note(2, { check_quick: "dropped", run: 1, after_turn: true, text })], {}, undefined, { task: 7, project: 1 })[0].endedWhy;
    assert.equal(why("The quick check of this work was ended: a person stopped it."), "a person stopped it");
    assert.equal(why("Workroom was restarted before the quick check had ended."), "", "words of another kind are said under it");
    const move = (word) => convo.buildConversation([...found, note(4, { text: "Sandbox ready" }), note(5, { moved: { by: "workflow", word }, text: "Moved" }), note(6, { text: "Agent started" })], {}, undefined, { task: 7, project: 1 }).map((b) => b.t);
    assert.deepEqual([move("found").includes("event"), move("failed").includes("event"), move("approve").includes("event")], [true, true, false]);
    const older = convo.buildConversation([...found, { id: 4, kind: "check", ts: 4, data: { state: "failed", head: "abc", command: "make" } }], {}, undefined, { task: 7, project: 1 });
    assert.deepEqual(older.map((b) => [b.t, b.sent]), [["quick", true], ["check", false]], "a check of all the work takes its place");
    assert.deepEqual(last([quick(1, "nothing", 1)]), ["nothing", true, ""], "nothing found is nothing to send");
    // The agent's own runs are its own to act on, and leave a check's button where it is.
    const own = convo.buildConversation([older[1] && { id: 1, kind: "check", ts: 1, data: { state: "failed", head: "abc", command: "make" } }, note(2, { check_quick: "found", run: 1, command: "x" })], {}, undefined, { task: 7, project: 1 });
    assert.deepEqual(own.map((b) => [b.t, b.sent]), [["check", false], ["quick", true]]);
  });
  check("a new run of the step for all that was finished together leaves the task's own failed step its button, and the other way round", () => {
    const step = (id, state, group) => ({ id, kind: "note", ts: id, data: { after_finish: state, ...(state === "started" ? { text: "Running" } : { summary: "It stopped" }), ...(group ? { group: [7, 8] } : {}) } });
    const over = (...events) => convo.buildConversation(events, {}, undefined, { task: 7, project: 1 }).filter((b) => b.t === "afterEnd").map((b) => [b.group, b.done]);
    assert.deepEqual(over(step(1, "failed"), step(2, "started", true), step(3, "failed", true)), [[false, false], [true, false]]);
    assert.deepEqual(over(step(1, "failed"), step(2, "failed", true), step(3, "started")), [[false, true], [true, false]]);
    assert.deepEqual(over(step(1, "failed", true), step(2, "started", true)), [[true, true]]);
  });
  check("a failed check in CI soon after a failed step after Finish is said in that step's block, with who has it", () => {
    const where = { task: 7, project: 1 };
    const ev = (id, kind, ts, data) => ({ id, kind, ts, data });
    const events = [
      ev(1, "note", 100, { after_finish: "failed", summary: "Finish merged the work here, but the project's step after Finish failed.", output: "x", pulls: [], project: 1 }),
      ev(2, "check", 160, { state: "running", by: "workroom" }),
      ev(3, "check", 400, { state: "failed", by: "workroom", why: "in the project's CI, 1 of 2 checks did not pass (lint)", failing: ["test_a"], command: "make ci", head: "abc1234", duration_ms: 1000 }),
      ev(4, "note", 401, { check_held: "busy", send: true, text: "Not sent to the agent: it was working on your message when the check ended." }),
    ];
    const blocks = convo.buildConversation(events, {}, undefined, where);
    const after = blocks.find((b) => b.t === "afterEnd");
    assert.equal(blocks.filter((b) => b.t === "check").length, 0, JSON.stringify(blocks.map((b) => b.t)));
    assert.ok(!blocks.some((b) => b.t === "event" && /running the project's check/.test(b.text)), "the running line is gone");
    assert.deepEqual(after.check.failing, ["test_a"]);
    assert.match(after.check.who, /^Not sent to the agent: it was working/);
    assert.equal(after.check.sent, false);
    const later = convo.buildConversation([...events, ev(5, "check", 9000, { state: "failed", by: "workroom", why: "in the project's CI, 1 of 2 checks did not pass (lint)", failing: [], command: "make ci", head: "def5678" })], {}, undefined, where);
    assert.equal(later.filter((b) => b.t === "check").length, 1, "a check long after stands alone");
  });
  check("a tool call still running has its own start; once its result came it has none", () => {
    const tool = { kind: "tool", ts: 100, data: { name: "MCP Tool run_check", kind: "acp:other" } };
    assert.equal(convo.nowDoing([{ kind: "prompt", ts: 10, data: {} }, tool]).since, 100);
    const after = convo.nowDoing([tool, { kind: "tool_result", ts: 160, data: {} }]);
    assert.equal(after.since, undefined);
    assert.equal(convo.nowDoing([tool, { kind: "think", ts: 170, data: {} }]).since, undefined);
  });
  check("a turn waiting for the model's first word says so; only a long wait on a long conversation says why it may be long", () => {
    const prompt = { kind: "prompt", ts: 10, data: {} };
    assert.equal(convo.nowDoing([prompt]).words, "getting started", "nothing said yet: the program is starting");
    const kept = { kind: "note", ts: 11, data: { text: "The agent was kept ready from the last turn: it goes on without starting again.", kept_ready: true, waiting: "server" } };
    assert.equal(convo.nowDoing([prompt, kept]).words, "waiting for its model server to answer");
    assert.equal(convo.nowDoing([prompt, kept], 291_000, 24).words, "waiting for its model server to answer", "13 s in is an ordinary wait, cached or not");
    assert.equal(convo.nowDoing([prompt, kept], 113_400, 11 + convo.LONG_WAIT_S).words,
      "waiting for its model server to answer; a 113K conversation it no longer has in its cache takes a while to read");
    assert.equal(convo.nowDoing([prompt, kept], 4_000, 500).words, "waiting for its model server to answer", "a short one is no long read");
    const started = { kind: "note", ts: 11, data: { text: "Agent started: Claude Code 2.1.354, model x, its conversation resumed.", waiting: "model" } };
    assert.equal(convo.nowDoing([prompt, started], 291_000, 20).words, "waiting for the model to answer");
    assert.equal(convo.nowDoing([prompt, started], 291_000, 300).words, "waiting for the model to answer",
      "a hosted model keeps the conversation cached: a long wait there is no re-read");
    const thinks = { kind: "status", ts: 13, data: { thinking: true } };
    assert.equal(convo.nowDoing([prompt, started, thinks], 291_000, 50).words, "thinking", "a model that says it thinks is thinking");
    assert.equal(convo.buildConversation([prompt, started, thinks], {}).length, convo.buildConversation([prompt, started], {}).length,
      "a status is for the line under the conversation, never a row of its own");
    const compact = { ...kept, data: { ...kept.data, waiting: "compact" } };
    assert.equal(convo.nowDoing([prompt, compact], 114_000, 12).words, "summarising the conversation (all 114K of it)");
    assert.equal(convo.nowDoing([prompt, compact]).words, "summarising the conversation");
    assert.equal(convo.nowDoing([prompt, kept, { kind: "think", ts: 200, data: {} }], 113_400, 300).words, "thinking", "the model's first word ends the wait");
  });
  const { splitHead } = await load("frontMatter");
  check("a Markdown file's head is taken off as names and values, and nothing that is not a head is", () => {
    assert.deepEqual(splitHead('---\nname: Release steps\ndescription: "How a release: goes"\n---\n\n# Steps\n'),
      { head: [["name", "Release steps"], ["description", "How a release: goes"]], body: "\n# Steps\n" });
    assert.deepEqual(splitHead("---\r\ntags:\r\n  - one\r\n  - two\r\n---\r\nText"), { head: [["tags", "- one\n- two"]], body: "Text" });
    const values = (h) => splitHead(`---\n${h}\n---\n`).head;
    assert.deepEqual(values('globs: src/**/*.ts, test/**/*.ts\nfiles: "a" and "b"\nat: 10:30\nurl: https://example.com/x'),
      [["globs", "src/**/*.ts, test/**/*.ts"], ["files", '"a" and "b"'], ["at", "10:30"], ["url", "https://example.com/x"]]);
    assert.deepEqual(values("description: >-\n  How a release\n  goes: well\nsteps: |\n  one\n  two"), [["description", "How a release goes: well"], ["steps", "one\ntwo"]]);
    assert.deepEqual(values("\n# who\n\"größe\": 3\nempty:"), [["", "# who"], ["größe", "3"], ["empty", ""]]);
    const long = performance.now();
    for (const odd of [`k:${" ".repeat(16000)}\u2028`, "a ".repeat(8000), "-\n".repeat(8000)]) splitHead(`---\n${odd}\n---\n`);
    assert.ok(performance.now() - long < 200, "a head of 16 KB is read at once");
    for (const plain of ["# Steps\n\n---\nname: x\n---\n", "---\nJust a line between rules\n---\n", "---\n\n---\nText", "---\nname: never closed\n", ""])
      assert.deepEqual(splitHead(plain), { head: [], body: plain }, plain);
  });
  const { writtenBy } = await load("commandWrites");
  check("a card says a command writes a file only when the command shows it", () => {
    const wrote = (line) => { const w = writtenBy(line); return w && `${w.files.join(",")}${w.more ? "+" : ""}`; };
    // Reading, with signs of a write that is none: a program's own `>`, a quoted one, a file for the moment, an error thrown away.
    for (const line of [
      "ls -la > /dev/null 2>&1; cat notes.txt",
      "python3 - <<'EOF'\nimport zipfile\nz = zipfile.ZipFile('brief.docx')\nx = z.read('word/document.xml')\nif len(x) > 3: print('a -> b')\nEOF",
      "python3 -c \"print(open('prices.csv').read())\"",
      "grep -n 'a > b.txt' notes.md | head -3",
      "unzip -p plan.xlsx xl/sharedStrings.xml | sed 's/<[^>]*>/ /g'",
      "python3 read.py > /tmp/out.txt && cat /tmp/out.txt",
      "awk '$3 > 5' costs.csv 2>/dev/null",
      "cat <<< 'x > y.txt'",
      "python3 -c \"import sys; sys.stdout.write(open('a.txt').read())\"",
      "bash -c 'cat notes.txt | head'",
      "grep -rn \"writeFileSync('a.txt'\" src",
    ]) assert.equal(wrote(line), null, line);
    for (const [line, files] of [
      ["echo hi > notes.txt", "notes.txt"],
      ["echo hi >> \"my notes.txt\"", "my notes.txt"],
      ["cat > plan.md <<'EOF'\nsee old.md > new.md\nEOF\nls", "plan.md"],
      ["make 2> errors.log &> all.log", "errors.log,all.log"],
      ["date | tee -a log.txt other.txt", "log.txt,other.txt"],
      ["sed -i 's/a/b/' one.css two.css", "one.css,two.css"],
      ["sed -i -e 's/a/b/' one.css", "one.css"],
      ["python3 - <<EOF\nopen('out.csv', 'w').write('x')\nEOF", "out.csv"],
      ["python3 -c \"from pathlib import Path; Path('a.txt').write_text('x')\"", "a.txt"],
      ["node -e \"fs.writeFileSync('a.json', '{}')\"", "a.json"],
      ["python3 - <<'EOF'\nbook.save(name)\nEOF", "+"],
      ["echo hi > \"$DIR/a.txt\"", "+"],
      ["python3 - <<'EOF'\nf = open(os.path.join(a, b), mode)\nf.write('x')\nEOF", "+"],
      ["bash -lc 'echo hi > a.txt'", "a.txt"],
      ["ts-node -e \"fs.writeFileSync('a.txt', 'x')\"", "a.txt"],
      ["npx tsx -e \"fs.writeFileSync(name, 'x')\"", "+"],
      ["for f in one.css; do sed -i 's/a/b/' two.css; done", "two.css"],
      ["cd out && timeout 60 uv run python3 -c \"open('a.csv', 'w')\"", "a.csv"],
    ]) assert.equal(wrote(line), files, line);
    const long = performance.now();
    for (const odd of ["<<A\n".repeat(20000), "'".repeat(50001), "a > ".repeat(20000), `python3 -c "${"open(".repeat(20000)}"`]) writtenBy(odd);
    assert.ok(performance.now() - long < 1500, "a long command is read at once");
  });
  const cmp = await load("compare");
  check("a document's paragraphs: one added in the middle and one taken out are the only ones marked", () => {
    const got = cmp.lineDiff(["Title", "It rained.", "The end."], ["Title", "It rained.", "Then it snowed.", "Fin."]);
    assert.deepEqual(got.map((l) => `${l.was}:${l.text}`), ["same:Title", "same:It rained.", "del:The end.", "add:Then it snowed.", "add:Fin."]);
    const big = Array.from({ length: 2100 }, (_, i) => `p${i}`);
    const far = cmp.lineDiff(big, [...big.slice(1), "new"]);
    assert.deepEqual([far.filter((l) => l.was === "add").map((l) => l.text), far.filter((l) => l.was === "del").map((l) => l.text)], [["new"], ["p0"]]);
  });
  check("a sheet's rows: a changed cell says what it was, an inserted row does not mark the rows below it", () => {
    const before = [["Item", "Cost"], ["Rent", "1200"], ["Food", "300"]];
    const after = [["Item", "Cost"], ["Rent", "1250"], ["Power", "90"], ["Food", "300"]];
    const rows = cmp.rowDiff(before, after);
    assert.deepEqual(rows.map((r) => `${r.n ?? "-"}:${r.was}`), ["1:same", "2:changed", "3:add", "4:same"]);
    assert.deepEqual(rows[1].cells, [{ text: "Rent" }, { text: "1250", was: "1200" }]);
    assert.deepEqual(cmp.rowDiff([["a"], ["b"]], [["a"]]).map((r) => `${r.n ?? "-"}:${r.was}`), ["1:same", "-:del"]);
    assert.deepEqual(cmp.rowDiff(null, [["a"]]).map((r) => r.was), ["same"]);
    assert.deepEqual([1, 26, 27, 52, 703].map(cmp.columnName), ["A", "Z", "AA", "AZ", "AAA"]);
  });
  // What's new turns each entry's date and time (UTC) into the day it was where the browser is; putAside has that day.
  const inZone = (zone, fn) => { const had = process.env.TZ; process.env.TZ = zone; try { return fn(); } finally { if (had === undefined) delete process.env.TZ; else process.env.TZ = had; } };
  await load("putAside", { "@/components/workbench/log": none("logAction"), "./api": none("act", "api"), "./move": none("moveOf"), "./time": none("dayWords", "restEnds"), "./toast": none("toast") });
  const news = await load("news", { "./putAside": `export { fieldsOf } from "${pathToFileURL(join(out, "putAside.mjs")).href}";` });
  const change = (id, at, kind = "new", more = {}) => ({ id, date: at.slice(0, 10), time: at.slice(11), kind, highlight: false, version: "", ...more });
  check("What's new: an entry merged late, with an older time than the newest version, waits for the next version and is not from before them", () => inZone("UTC", () => {
    const entries = [change("late", "2025-03-04 09:00"), change("b", "2025-03-05 08:00", "new", { version: "0.0.2" }), change("a", "2025-03-02 08:00", "new", { version: "0.0.1" }), change("old", "2025-03-02 07:00")];
    const versions = [["0.0.3", "2025-03-06"], ["0.0.2", "2025-03-05"], ["0.0.1", "2025-03-03"]].map(([version, date]) => ({ version, date, time: "12:00" }));
    const got = news.newsGroups(entries, versions);
    assert.deepEqual(got.map((g) => `${g.key}:${g.entries.map((e) => e.id)}`), ["next-2025-03-04:late", "0.0.2:b", "0.0.1:a", "before-2025-03-02:old"], "a version with nothing in it is left out");
    assert.equal(got.at(-1).head, "Before versions");
    assert.match(got[0].name, /2025/, "a day of another year says which");
    assert.deepEqual(news.newsGroups(entries.slice(0, 1), []).map((g) => g.key), ["next-2025-03-04"]);
  }));
  check("What's new: each entry and version stands under the day it was where the browser is, not the day it was written", () => {
    const e = (id, at, more = {}) => change(id, at, "new", more);
    const keys = (entries, versions = []) => news.newsGroups(entries, versions).map((g) => g.key).join(" ");
    inZone("America/Chicago", () => {
      assert.equal(keys([e("a", "2025-03-05 01:57")]), "next-2025-03-04", "01:57 UTC on March 5 is still March 4 in Chicago");
      assert.equal(inZone("Asia/Tokyo", () => keys([e("a", "2025-03-04 16:30")])), "next-2025-03-05", "16:30 UTC on March 4 is already March 5 in Tokyo");
      assert.equal(keys([e("a", "2025-03-04 12:00")]), "next-2025-03-04", "noon in Chicago stays that day");
      assert.equal(keys([e("a", "2025-03-05 01:57"), e("b", "2025-03-05 15:00")]), "next-2025-03-04 next-2025-03-05", "two entries of one UTC day stand under two days in Chicago");
      assert.equal(inZone("UTC", () => keys([e("a", "2025-03-05 01:57"), e("b", "2025-03-05 15:00")])), "next-2025-03-05", "and under one day in UTC");
      const [v] = news.newsGroups([e("a", "2025-03-01 10:00", { version: "0.0.1" })], [{ version: "0.0.1", date: "2025-04-01", time: "01:00" }]);
      assert.equal(v.date, "Mar 31, 2025", "a version's date is the day it was there too");
      assert.equal(v.head, "March 2025", "and so is the month above it");
      const year = new Date().getFullYear();
      const [g] = news.newsGroups([e("a", `${year}-01-01 03:00`)], []);
      assert.equal(g.key, `next-${year - 1}-12-31`, "January 1 at 03:00 UTC is December 31 in Chicago");
      assert.match(g.name, new RegExp(`December 31, ${year - 1}`), "the day before the year names last year's number");
    });
  });
  check("What's new: the few that show first have two of each kind, or the first six of one", () => {
    const of = (kind, n) => Array.from({ length: n }, (_, i) => change(`${kind}${i}`, "2025-03-04 09:00", kind));
    const ids = (l) => l.map((e) => e.id).join();
    const mixed = news.newsOrder([...of("fixed", 5), ...of("new", 6)]);
    assert.equal(ids(mixed.lead), "new0", "with no highlight, the first change in full");
    assert.equal(ids(mixed.few), "new1,new2,new3,new4,fixed0,fixed1");
    assert.equal(mixed.rest.length, 10);
    assert.equal(ids(news.newsOrder(of("fixed", 12)).few), "fixed1,fixed2,fixed3,fixed4,fixed5,fixed6");
    assert.equal(news.newsOrder(of("fixed", 9)).few.length, 8, "a few more than that all show");
  });
  // `said`: each event as [kind, data, ts]. An event of an odd shape is written to the console, which is caught here.
  const build = (said, where = { project: 3, task: 7 }) => {
    const odd = [], error = console.error;
    console.error = (_, e) => odd.push(e.id);
    try { return { odd, blocks: convo.buildConversation(said.map(([kind, data, ts = 100], i) => ({ id: i + 1, kind, ts, session_id: "s", data })), {}, "Ann", where) }; } finally { console.error = error; }
  };
  const kindsOf = (said, where) => build(said, where).blocks.map((b) => b.t);
  const tool = (id, name = "Bash") => ["tool", { id, name, input: { command: `do-${id}` } }];
  const asks = (id) => ["ask", { permission_id: `p-${id}`, call: id, tool: "Bash" }];
  const answers = (id, decision, by = "person") => ["answer", { permission_id: `p-${id}`, tool: "Bash", decision, by }];
  const blank = (id) => ["tool_result", { id, is_error: true, text: " " }];
  const states = (said) => build(said).blocks.flatMap((b) => (b.items ?? []).flatMap((i) => (i.steps ?? []).map((s) => `${s.id}:${s.state}`))).join(" ");
  check("the conversation: an event of an odd shape is left out, and what stands around it is as it was", () => {
    const bad = { toString: 1, valueOf: 1 };
    for (const odd of [["say", { text: bad }], ["note", { text: bad }], ["note", { check_quick: "running", output: bad }], ["note", { too_big: [null] }], ["note", { get: [null] }], ["note", { cleared: [], set_aside: [null] }], ["result", { num_turns: bad }], ["check", { state: "failed", head: 5 }]]) {
      const { blocks, odd: left } = build([["prompt", { by: "person", text: "go" }], ["say", { text: "one" }], odd, ["say", { text: "two" }]]);
      assert.deepEqual(left, [3], JSON.stringify(odd));
      assert.deepEqual(blocks.map((b) => b.items.map((i) => i.text)), [["go"], ["one", "two"]], JSON.stringify(odd));
    }
    assert.deepEqual(kindsOf([["constructor", {}], ["say", null], ["say"], ["status", { thinking: true }]]), []);
  });
  check("the conversation: a no reaches the calls that failed with nothing to say while it was waited for, and no others", () => {
    assert.equal(states([tool("a"), tool("b"), asks("a"), blank("b"), answers("a", "deny")]), "a:refused b:stopped", "failed before the no was written down");
    assert.equal(states([tool("a"), tool("b"), asks("a"), answers("a", "deny"), blank("b")]), "a:refused b:stopped", "failed after it");
    assert.equal(states([tool("a"), tool("b"), asks("a"), blank("b"), ["result", {}], answers("a", "deny")]), "a:refused b:stopped", "the turn ended before it");
    assert.equal(states([tool("a"), tool("b"), asks("a"), blank("b"), answers("a", "deny", "rules")]), "a:refused b:failed", "a rule's no is not the person's");
    assert.equal(states([tool("a"), tool("b"), asks("a"), blank("b"), answers("a", "allow")]), "a:allowed b:failed");
    assert.equal(states([tool("a"), tool("b"), asks("a"), blank("b"), answers("a", "allow"), tool("c"), asks("c"), answers("c", "deny")]), "a:allowed b:failed c:refused", "a later no is not about it");
    assert.equal(states([tool("a"), asks("a"), answers("a", "deny"), ["result", {}], tool("b"), blank("b")]), "a:refused b:failed", "the next turn starts afresh");
    assert.equal(states([tool("a"), asks("a"), blank("a"), tool("b"), asks("b"), answers("b", "deny")]), "a:failed b:refused", "a call does not wait for its own answer");
  });
  check("the conversation: a note that fits two kinds goes to the upper one, and a warning is one only when no kind takes it", () => {
    const behind = "This project's main is 2 changes behind origin/main.";
    assert.deepEqual(kindsOf([["note", { warn: true, text: behind, base_behind: { project: 3 } }]]), ["behind"]);
    assert.deepEqual(kindsOf([["note", { warn: true, text: behind }]]), ["behind"], "a note from before it carried its project");
    assert.deepEqual(kindsOf([["note", { warn: true, text: behind }]], { project: 0, task: 7 }), ["event"], "in a quick chat it has no button");
    assert.deepEqual(kindsOf([["note", { warn: true, after_finish: "failed", summary: "It stopped" }]]), ["afterEnd"]);
    assert.deepEqual(kindsOf([["note", { warn: true, after_finish: "failed" }]]), ["afterAgain"]);
    assert.deepEqual(kindsOf([["note", { check_quick: "running", check_try: "running" }]]), ["quick"]);
    assert.deepEqual(kindsOf([["note", { get: [], ask_versions: [] }]]), ["askVersions"]);
    assert.deepEqual(kindsOf([["note", { get: [], made: "wrote" }]]), ["versions"]);
    assert.deepEqual(kindsOf([["note", { warn: true, made: "failed" }], ["note", { made: "failed" }]]), ["event", "setup"]);
  });
  check("the conversation: what a person wrote to a step stands as their own message, between the groups before and after it", () => {
    const said = [["note", { text: "The agent asks." }], ["note", { text: "You wrote: Shorter", comment: true, by: "person" }, 200], ["note", { text: "The agent goes on." }, 300]];
    const { blocks } = build(said);
    assert.deepEqual(blocks.map((b) => b.t), ["setup", "msg", "setup"], "the message stands between two groups by itself");
    assert.equal(blocks[1].items[0].text, "Shorter", "the message is their own, without the lead");
    const [marked] = build([["note", { text: "You wrote: Shorter", comment: true, marks: [{ at: { start: 0, end: 3 }, words: "Short", remark: "r" }], by: "person" }]]).blocks;
    assert.deepEqual(marked.items[0].marks, [{ at: { start: 0, end: 3 }, words: "Short", remark: "r" }], "a comment with marks is as today");
  });
  check("the conversation: what a person wrote with a choice or a move stands as their own message", () => {
    const first = ["note", { text: "one" }];
    const moved = { text: "Moved from Waiting to Drafting by a person (changes): Shorter: by half", moved: { from: "ok", to: "draft", word: "changes", by: "person", message: "Shorter: by half" } };
    const last = ["note", { text: "The agent goes on." }, 300];
    const { blocks } = build([first, ["note", moved, 200], last]);
    assert.deepEqual(blocks.map((b) => b.t), ["setup", "msg", "setup"], "the message stands between two groups by itself");
    assert.equal(blocks[1].items[0].text, "Shorter: by half");
    assert.equal(blocks[1].ts, 200);
    assert.equal(blocks[2].rows[0].text, "Moved from Waiting to Drafting by a person (changes).", "Workroom's line does not say the words again");
    // The message's own key begins with "w"; its one item keeps the event's number, as any item of a message does.
    const keys = blocks.flatMap((b) => [b.key, ...b.rows?.map((r) => r.key) ?? []]);
    assert.equal(new Set(keys).size, keys.length, `no two blocks and their rows have one key: ${keys}`);
    assert.equal(blocks[1].key, `w2`, "the message's block begins with w, where the group after it is `b` with the number");
    const hand = build([first, ["note", { text: "Moved from Waiting to Drafting by a person: Shorter", moved: { by: "person", message: "Shorter" } }, 200]]).blocks;
    assert.equal(hand[1].items[0].text, "Shorter", "a move by hand has no word");
    assert.equal(hand[2].rows[0].text, "Moved from Waiting to Drafting by a person.");
    const none = build([first, ["note", { text: "Moved from Waiting to Drafting by a person.", moved: { by: "person", message: "" } }, 200]]).blocks;
    assert.deepEqual(none.map((b) => b.t), ["setup"], "with nothing written, as today");
    assert.equal(none[0].rows.length, 2);
    const after = (third) => build([["note", { error: true, workflow: { waiting: "flagged" }, text: "The workflow stopped." }, 100], ["note", moved, 200], third]).blocks;
    assert.equal(after(last)[0].bad, false, "a move with words undoes the stop, in its own group");
    // Words Workroom's own line adds a full stop after (what was written before goes on with the next agent).
    const kept = build([first, ["note", { text: "Moved from Waiting to Drafting by a person: Shorter. What you wrote before goes to the agent that starts next.", moved: { by: "person", message: "Shorter" } }, 200]]).blocks;
    assert.equal(kept[2].rows[0].text, "Moved from Waiting to Drafting by a person. What you wrote before goes to the agent that starts next.", "one full stop, not two");
    const three = build([first, ["note", { text: "two" }, 200], ["note", { text: "three" }, 300]]).blocks;
    assert.deepEqual(three[0].rows.map((r) => r.ts), [100, 200, 300], "each row keeps its own time");
  });
  check("the conversation: a group of Workroom's notes shows the time of the note its line shows", () => {
    const group = (third) => build([["note", { text: "one" }, 100], ["note", { text: "two" }, 200], third]).blocks[0];
    assert.equal(group(["note", { text: "three" }, 300]).ts, 300);
    assert.equal(group(["note", { text: "three", error: true }, 300]).ts, 300, "an error note shows at its own time");
    const stop = ["note", { error: true, workflow: { waiting: "flagged" }, text: "The workflow stopped: it waits." }, 100];
    const kept = build([stop, ["note", { text: "The agent goes on." }, 300]]).blocks;
    assert.equal(kept.length, 1, "the ordinary note folds into the stop's group");
    assert.equal(kept[0].sum, "The workflow stopped: it waits.");
    assert.equal(kept[0].ts, 100, "while the stop stays the line, its time stays too");
    assert.equal(kept[0].bad, true);
    const after = (third) => build([stop, ["note", { text: "You wrote: Shorter", comment: true, by: "person" }, 200], third]).blocks;
    const cleared = after(["note", { moved: { by: "person" }, text: "Moved from a to b by a person." }, 300])[0];
    assert.equal(cleared.bad, false, "the move undoes the stop even in an earlier group");
    assert.equal(cleared.sum, "The workflow stopped: it waits.", "its words stay");
    assert.equal(after(["note", { text: "The agent goes on." }, 300])[0].bad, true, "without the move it still is");
  });
  check("the conversation: several questions of one card are all there, with the answers in their order", () => {
    const ask = (...q) => ["ask", { question: true, permission_id: "p", input: { questions: q.map((question) => ({ question })) } }];
    const answered = (answers) => ["answer", { permission_id: "p", tool: "AskUserQuestion", decision: "allow", by: "person", answers }];
    const items = (...events) => build(events).blocks.flatMap((x) => x.items ?? []);
    const [asked, said] = items(ask("Which tone?", "Which places?", "A price?"), answered({ "A price?": "$14", "Which places?": "Email, Shop", "Which tone?": "Warm" }));
    assert.deepEqual(asked.questions, ["Which tone?", "Which places?", "A price?"]);
    assert.equal(said.text, "1. Warm\n2. Email, Shop\n3. $14");
    assert.equal(items(ask("Which tone?"), answered({ "Which tone?": "Warm" }))[1].text, "Warm", "one alone is not numbered");
    assert.equal(items(answered({ "A price?": "$14", "Which tone?": "Warm" }))[0].text, "A price? $14\nWhich tone? Warm", "the questions are not loaded");
    assert.equal(items(ask("Which tone?", "A price?"), answered({ "Which tone?": "Warm", "Price": "$14" }))[1].text, "1. Warm\n2. no answer\nPrice $14", "nothing said is lost");
  });
  check("the conversation: what came of the agent's files is said in plain words, with the whole note under it", () => {
    const line = (text) => { const [b] = build([["note", { text, lines: ["wrote a.txt"] }]]).blocks; assert.equal(b.rows[0].text, text); return b.sum; };
    assert.equal(line("Out of the sandbox: 0 files written, 0 removed, 1 left out."), "The agent's work: 1 file not taken over");
    const own = build([["note", { text: "Out of the sandbox: 0 files written, 0 removed, 1 left out.", lines: ["left out .git: git metadata"] }]]).blocks[0].sum;
    assert.equal(own, "The agent's work: no file saved or removed", "the folder's own .git is no lost work");
    assert.equal(line("Out of the sandbox: 12 files written, 1 removed, 0 left out."), "The agent's work: 12 files saved, 1 file removed");
    assert.equal(line("Sandbox ready (process fence (bubblewrap)). 3 files handed in. Network: none."), "Workroom set up the sandbox");
    assert.equal(line("No sandbox, as you chose for this project: the agent runs as you, on this computer. 3 files handed in. Network: open."), "The agent runs with no sandbox");
    assert.equal(line("Anything else stays as it is."), "Anything else stays as it is.");
  });
  check("the conversation: a failure in the project's CI joins the step after Finish that failed up to 20 minutes before it", () => {
    const step = ["note", { after_finish: "failed", summary: "It stopped" }, 1000];
    const ci = (ts, more = {}) => ["check", { state: "failed", why: "in the project's CI: a test failed", ...more }, ts];
    assert.deepEqual(kindsOf([step, ci(2200)]), ["afterEnd"]);
    assert.deepEqual(kindsOf([step, ci(2201)]), ["afterEnd", "check"]);
    assert.deepEqual(kindsOf([step, ci(1100), ci(1200)]), ["afterEnd", "check"], "only the first one");
    assert.deepEqual(kindsOf([step, ci(1100, { why: "it ended with 1" }), ci(1200)]), ["afterEnd", "check", "check"], "not past another check");
    assert.deepEqual(kindsOf([["note", { after_finish: "done", summary: "Done" }, 1000], ci(1100)]), ["afterEnd", "check"]);
    const { blocks } = build([step, ci(1100), ["note", { check_fix: 1, of: 2 }]]);
    assert.equal(blocks[0].check.sent, true);
    assert.equal(blocks[0].check.who, "The agent has it: Workroom sent it to fix (1 of 2 in a row).");
  });
  check("the conversation: a run of a check from before its note carried the command has it from the note's words", () => {
    const { blocks } = build([["note", { check_try: "running", text: "The agent runs `make a` in the check's sandbox." }], ["note", { check_try: "passed" }]]);
    assert.deepEqual(blocks.map((b) => `${b.command}:${b.state}`), ["make a:passed"]);
  });
  await load("runsAs");
  const rules = await load("replyRules", {}, "src/chat");
  // The reply box's rules: what "@" and "/" find, the headings over what "@" found, the order of the models, and the
  // input's formatter.
  check("the reply box: @ with nothing after it shows the newest tasks of every project, then the files", () => {
    const tasks = [9, 8, 7, 6, 5, 4, 3].map((n) => ({ id: n, title: `Task ${n}`, project: "Letters", task: null }));
    const files = [{ path: "a.md", changed: true }, { path: "src/" }];
    const rows = (q) => rules.atFound(q, files, tasks, false).items.map((it) => [it.id, it.type, it.label, it.description ?? null]);
    const want = [["9", "task", "Task 9", "Letters"], ["8", "task", "Task 8", "Letters"], ["7", "task", "Task 7", "Letters"],
      ["6", "task", "Task 6", "Letters"], ["5", "task", "Task 5", "Letters"], ["a.md", "file", "a.md", "changed in this task"], ["src/", "file", "src/", null]];
    assert.deepEqual(rows(""), want);
    assert.deepEqual(rows(" "), want, "one blank after the @ is the same");
    assert.deepEqual(rules.atFound("", files, tasks, false).tasks.map((t) => t.id), [9, 8, 7, 6, 5], "the tasks the rows draw");
  });
  check("the reply box: words after the @ look through the tasks, and the files come as the server sifted them", () => {
    const tasks = [9, 8, 7, 6, 5, 4, 3].map((n) => ({ id: n, title: `Task ${n}`, project: "Letters", task: null }));
    const found = rules.atFound("Task", [{ path: "a.md" }, { path: "src/" }], tasks, false).items;
    assert.deepEqual(found.map((it) => it.id), ["9", "8", "7", "6", "5", "4", "3", "a.md", "src/"]);
  });
  check("the reply box: a message that takes no attachment now shows the files alone", () => {
    const tasks = [9, 8, 7, 6, 5, 4, 3].map((n) => ({ id: n, title: `Task ${n}`, project: "Letters", task: null }));
    const found = rules.atFound("", [{ path: "a.md" }, { path: "src/" }], tasks, true).items;
    assert.deepEqual(found.map((it) => [it.id, it.type]), [["a.md", "file"], ["src/", "file"]]);
  });
  check("the reply box: / shows Workroom's usable commands first, then the agent's, by the words typed", () => {
    const slash = { ours: [{ name: "review", desc: "" }, { name: "merge", desc: "" }, { name: "rename", desc: "" }],
      theirs: [{ name: "pre-review", desc: "" }, { name: "Review-all", desc: "" }, { name: "reset", desc: "" }, { name: "core", desc: "" }], theirsHead: "" };
    const usable = (name) => name !== "merge";
    const names = (q) => rules.slashFound(slash, q, usable).map((c) => c.id);
    assert.deepEqual(names(""), ["review", "rename", "pre-review", "Review-all", "reset", "core"]);
    assert.deepEqual(names("re"), ["review", "rename", "Review-all", "reset", "pre-review", "core"]);
    assert.deepEqual(names("RE"), ["review", "rename", "Review-all", "reset", "pre-review", "core"]);
    assert.deepEqual(names("rev"), ["review", "Review-all", "pre-review"]);
    assert.deepEqual(names("m"), []);
    const many = { ...slash, theirs: Array.from({ length: 45 }, (_, i) => ({ name: `cmd${i}`, desc: "" })) };
    assert.equal(rules.slashFound(many, "", usable).filter((c) => c.type === "command").length, 40, "of 45 commands of the agent, 40 are shown");
  });
  check("the reply box: the models list has the default first, then the starred, then the rest as the agent gave", () => {
    const items = [{ value: "", name: "default" }, { value: "a", name: "a" }, { value: "b", name: "b" }, { value: "c", name: "c" }];
    const values = (favs) => rules.orderedModels(items, favs).map((c) => c.value);
    assert.deepEqual(values([]), ["", "a", "b", "c"]);
    assert.deepEqual(values(["c", "b"]), ["", "b", "c", "a"], "each in the order the agent gave");
    assert.deepEqual(values(["gone"]), ["", "a", "b", "c"], "a star for a model that is not there changes nothing");
    assert.deepEqual(rules.orderedModels([], []), []);
  });
  check("the reply box: the headings over what @ found follow the words typed and the words the files were asked for", () => {
    assert.equal(rules.tasksHead(""), "Recent tasks");
    assert.equal(rules.tasksHead("ab"), "Tasks");
    assert.equal(rules.filesHead(""), "Files in the work copy");
    assert.equal(rules.filesHead("ab"), "Files in the work copy · “ab”");
    assert.equal(rules.filesHead("a"), "Files in the work copy · “a”", "the files of an earlier look");
    assert.equal(rules.filesHead("ab", "The server said why"), "The server said why", "its words alone stand over the files");
  });
  check("the reply box: the input reads /review, @files and @task:7 out of the words, and puts them back", () => {
    const { formatter } = rules;
    assert.deepEqual(formatter.parse("/review now"), [{ kind: "mention", type: "command", label: "/review", id: "review" }, { kind: "text", text: " now" }]);
    assert.deepEqual(formatter.parse("see @src/a.ts and a@b.c"), [{ kind: "text", text: "see " }, { kind: "mention", type: "file", label: "@src/a.ts", id: "src/a.ts" }, { kind: "text", text: " and a@b.c" }]);
    assert.deepEqual(formatter.parse("no /review here"), [{ kind: "text", text: "no /review here" }]);
    assert.deepEqual(formatter.parse(""), []);
    const chip = (type, id) => formatter.serialize({ id, type, label: "" });
    assert.deepEqual([chip("file", "a.md"), chip("task", "7"), chip("command", "review")], ["@a.md", "@task:7", "/review"]);
  });
  const reply = await load("chatView", { "../chat/attach": "export const MAX_ATTACH = 6; export const attachWords = String;", "../lib/chats": "export const placeName = () => '';",
    "../lib/runsAs": 'export * from "./runsAs.mjs";', "../lib/words": 'export * from "./words.mjs";' }, "src/task");
  // The reply box of a task: what is said of it here, on a project whose rules for edits are `edits`.
  const box = ({ report, edits, ...task } = {}, view = {}) => reply.chatView({ projects: [{ id: 1, agent: { rules: { edits } } }] },
    { turns: [{ id: 1 }], ...view, task: { id: 7, project_id: 1, state: "idle", mode: "ask", speaker: "Ann", agent_report: report ? JSON.stringify(report) : "", ...task } }, null, null);
  const claude = { protocol: "claude" }, brokeDown = { state: "failed", outcome: "it broke" };
  check("the reply box: a task that has not started says what it waits for, the person's part first", () => {
    const says = (workflow) => box({ state: "new" }, { workflow }).placeholder;
    const own = { step: { starts: true } };
    assert.equal(says(undefined), "Start the agent first");
    assert.equal(says({ ...own, builtin: true }), "Start the agent first");
    assert.equal(says(own), "Its agent has not started: see above");
    assert.equal(says({}), "This step starts no agent by itself: see above");
    assert.equal(says({ ...own, needs_person: "asked" }), "Run the step again, or move it, first");
    assert.equal(says({ builtin: true, held: true, needs_person: "asked" }), "Let it in first");
  });
  check("the reply box: only a task discarded before it ever ran is shut", () => {
    const ran = box({ state: "discarded" }), never = box({ state: "discarded", report: { context: { used: 10, size: 100 } } }, { turns: [] });
    assert.deepEqual([ran.closed, ran.disabled, ran.placeholder], [false, false, "Discarded. A message brings it back, with its work"]);
    assert.deepEqual([never.closed, never.disabled, never.placeholder, never.ctx], [true, true, "This task was discarded before it started", null]);
    assert.equal(box({ state: "merged" }, { project: { base_branch: "trunk" } }).placeholder, "Its work is in the project. Write to keep going from trunk");
    assert.equal(box({ state: "merged" }, { project: { history: true, base_branch: "trunk" } }).placeholder, "Its work is in your folder. Write to keep going from there");
    assert.equal(box({ state: "merged", also: [{ id: 2 }] }, { project: { history: true, base_branch: "trunk" } }).placeholder, "Its work is in its projects. Write to keep going from trunk");
  });
  check("the reply box: a reply names the step's agent, else the task's own, and says when it only reads", () => {
    const to = (reply_to) => box({}, { workflow: { reply_to } }).placeholder;
    assert.equal(to(undefined), "Reply to Ann, / for commands, @ for files");
    assert.equal(to({ name: "Critic", access: "read" }), "Reply to Critic (it only reads in this step), / for commands, @ for files");
    assert.equal(to({ access: "read" }), "Reply to Ann (it only reads in this step), / for commands, @ for files");
  });
  check("the reply box: where a workflow handles the message, nobody is named and a sure move is said", () => {
    const wf = (moves, task = {}) => box(task, { workflow: { reply_to: { of: "workflow", name: null, moves } } });
    const named = { step: "draft", name: "Drafting", starts: true, agent: "Drafter" };
    assert.deepEqual([wf(named).placeholder, wf(named).sends], ["Write a message, / for commands, @ for files", "What you write sends it to Drafting, where Drafter works on it."]);
    assert.equal(wf({ step: "draft", name: "Drafting", starts: true, agent: null }).sends, "What you write sends it to Drafting, where its agent works on it.");
    assert.equal(wf({ step: "wait", name: "Waiting", starts: false, agent: null }).sends, "What you write sends it to Waiting.");
    assert.deepEqual([wf(null).placeholder, wf(null).sends], ["Write a message, / for commands, @ for files", null]);
    assert.equal(wf(named, { state: "working" }).sends, null);
    assert.equal(wf(named, { state: "merged" }).sends, null);
  });
  check("an item whose step's agent spoke last: a reply names the item's own agent, and its model is said beside the step's", () => {
    const own = { of: "item", name: "", account: "Claude Code" }, on = { agent_on: { agent: "reader", name: "Reader" }, speaker: "Reader" };
    const to = (task) => box(task, { workflow: { reply_to: own } }).placeholder;
    assert.equal(to(on), "Reply to Claude Code, / for commands, @ for files");
    assert.equal(box(on, { workflow: { reply_to: { ...own, account: null } } }).placeholder, "Reply to the item's agent, / for commands, @ for files", "its account is not offered any more");
    assert.equal(to({}), "Reply to Ann, / for commands, @ for files", "nobody else worked on it: its own agent is who speaks");
    assert.equal(reply.modelOfItem({ ...on, model: "", own_agent: JSON.stringify({ model: "small" }) }), "small (Reader: agent's default)");
    assert.equal(reply.modelOfItem({ ...on, model: "big", own_agent: "" }), "agent's default (Reader: big)");
    // What is chosen here is kept for the item's own agent: its choices show, with the models of its program.
    const models = { models: [{ value: "small", name: "Small" }, { value: "big", name: "Big" }], model_now: "big" };
    const kept = (program) => box({ ...on, report: models, runs_program: "claude", model: "big", mode: "ask",
      own_agent: JSON.stringify({ kind: "", runs_program: program, model: "small", effort: "", mode: "plan" }) });
    const same = kept("claude"), items = same.modelMenu.items.map((m) => [m.value, m.on, !!m.inUse]);
    assert.deepEqual([same.model.main, same.mode.words, items], ["Small", "Plan first", [["", false, false], ["small", true, false], ["big", false, false]]]);
    assert.match(same.modelMenu.foot[0], /the item's own agent\. Reader keeps/);
    assert.match(same.modeMenu.head, /the item's own agent/);
    assert.equal(same.when, "for the item's own agent, from its next turn");
    // Where the step's agent takes the next message, the buttons say what that one works with, and the menus still the item's.
    const step = box({ ...on, report: models, runs_program: "claude", model: "big", mode: "accept-edits", own_agent: JSON.stringify({ runs_program: "claude", model: "small", mode: "ask" }) },
      { workflow: { reply_to: { of: "step", name: "Reader", agent: "reader", model: "big", effort: "", mode: "accept-edits" } } });
    assert.deepEqual([step.model.main, step.mode.words, step.modeMenu.items.find((m) => m.on).value, step.modelMenu.items.find((m) => m.on).value], ["Big", "Edits go ahead", "ask", "small"]);
    assert.match(step.mode.title, /Reader works with in this step, by its own page/);
    // Shown at once where the server keeps it.
    assert.deepEqual(JSON.parse(reply.withChoice({ ...on, model: "big", own_agent: '{"model":"small","mode":"ask"}' }, { model: "x" }).own_agent), { model: "x", mode: "ask" });
    assert.equal(reply.withChoice({ model: "big" }, { model: "x" }).model, "x");
    // Its own agent on it, with the mode a step's page gave the turn that ran: its own shows, which the next turn takes.
    assert.equal(box({ mode: "ask", own_agent: '{"mode":"accept-edits"}' }).mode.words, "Edits go ahead");
    assert.equal(kept("codex").modelMenu.items.length, 1, "the models of the step's agent, another program, are not offered for it");
    const alone = box({ report: models, model: "big" });
    assert.deepEqual([alone.model.main, alone.modelMenu.foot.length, alone.modelMenu.items[2].inUse], ["Big", 1, true]);
    assert.deepEqual([reply.modelOfItem({ model: "small" }), reply.modelOfItem({ model: "" })], ["small", "agent's default"]);
  });
  check("the reply box: the first waiting message says what it waits for, those behind it their place", () => {
    const three = { queued: [{ id: 1, text: "a" }, { id: 2, text: "b", attachments: [{}] }, { id: 3, text: "c", now: true }] };
    const when = (task) => box(task, three).queue.items.map((q) => q.when).join(", ");
    assert.equal(when({ state: "working", report: claude }), "goes in after this step, goes in second, goes now");
    assert.equal(when({ state: "working" }), "goes when this turn ends, goes second, goes now");
    assert.equal(when({ last_turn: brokeDown }), "held: the last turn failed, goes second, goes now");
    assert.equal(when({ last_turn: brokeDown, resumes_at: 100, waits: { for: "limit", words: "w", why: "y", at: 100 } }), "waits, goes second, goes now", "a turn its account's limit cut did not fail");
    assert.equal(when({ last_turn: { state: "stopped" }, report: claude }), "waits, goes second, goes now", "nothing goes in while no turn runs");
    assert.equal(box({}, three).queue.items[1].label, "“b” + 1 attachment");
  });
  check("the reply box: the rules for edits win over the mode, but not over Plan first", () => {
    const mode = (edits, task) => { const { ico, words, short, cls } = box({ edits, mode: task }).mode; return [ico, words, short, cls].join("|"); };
    assert.equal(mode("ask", "accept-edits"), "●|Edits go ahead|Edits go|edits");
    assert.equal(mode("deny", "accept-edits"), "⊘|No edits||");
    assert.equal(mode("allow", "ask"), "●|Edits go ahead|Edits go|edits");
    for (const edits of ["ask", "allow", "deny"]) assert.equal(mode(edits, "plan"), "◇|Plan first|Plan|plan");
    const { items } = box({ edits: "deny", mode: "accept-edits" }).modeMenu;
    assert.deepEqual(items.map((m) => [m.value, m.on, m.disabled]), [["ask", false, false], ["accept-edits", true, true], ["plan", false, false]]);
  });
  check("the reply box: how full the conversation is, by what the agent said of it", () => {
    const ring = (context) => { const c = box({ report: { context } }).ctx; return c && [c.words, c.pct, c.bar, c.level].join("|"); };
    assert.equal(ring(undefined), null);
    assert.equal(ring({ used: 594, size: 1000 }), "594 / 1K|59%|59|");
    assert.equal(ring({ used: 595, size: 1000 }), "595 / 1K|60%|60|warn");
    assert.equal(ring({ used: 795, size: 1000 }), "795 / 1K|80%|80|full");
    assert.equal(ring({ used: 0, size: 1000 }), "0 / 1K|0%|0|");
    assert.equal(ring({ used: 795, size: 0 }), "795 tokens|||", "no size said: a count, with no share of it");
    assert.equal(ring({ summarised: true, size: 1000 }), "summarised / 1K||0|");
    assert.equal(ring({ summarised: true, used: 5, size: 1000 }), "5 / 1K|1%|1|", "a new count is shown again");
  });
  check("the reply box: a thinking level has a menu of its own only when the agent said which levels there are", () => {
    const thinks = (report) => { const { model, effort, modelMenu } = box({ effort: "high", report }); return [model.sub, effort?.main, modelMenu.efforts.length].join("|"); };
    assert.equal(thinks({ efforts: [{ value: "high", name: "Hard" }] }), "|Thinking: Hard|2");
    assert.equal(thinks({ efforts: [{ value: "low" }] }), "|Thinking: High|2", "a level the agent no longer lists keeps its name");
    assert.equal(thinks({ efforts: [] }), "· high||0");
    assert.equal(thinks(undefined), "· high||0");
    assert.equal(thinks({ efforts: [], effort_why: "None." }), "· high|Thinking|1", "with a reason, the menu says it and lets the level go");
  });
  check("a quick check in own words: that it is tried is said only while it is, and else what is waited for", () => {
    const state = (task, shown = null, asks = 0) => ownWordsWaits({ sentences: [], asked: 1, task: 1, yes: "", shown }, { id: 1, state: "idle", ...task }, asks)?.state;
    assert.equal(state({ own_words_tries: true }), "tries");
    assert.equal(state({}), "stands", "at rest, with nothing to show and nothing under way");
    for (const why of ["limit", "restart", "consent", "refused"]) assert.equal(state({ waits: { for: why, why } }), "rests", why);
    assert.equal(state({ waits: { for: "limit", why: "" } }, { state: "not_ready", round: 1 }), "rests", "a round of mending that waits");
    assert.equal(state({ line: { words: "" } }), "line");
    assert.equal(state({ state: "working" }), "writes");
    assert.equal(state({ state: "working" }, { round: 2 }), "mends");
    assert.equal(state({ state: "working" }, null, 1), "asks");
    assert.equal(state({}, { state: "ready" }), undefined, "the card itself");
  });
  // A stop of Workroom in the middle of an answer: the status of a good one, and half its text.
  const { changePassword, newPasswordWithCode } = await load("signin", { react: "export const useSyncExternalStore = () => null;" });
  globalThis.fetch = async () => new Response('{"signed_in":true,"co', { status: 200 });
  const brokeOff = [await changePassword("a", "b"), await newPasswordWithCode("a", "b")];
  globalThis.fetch = async () => new Response("", { status: 429 });
  const turnedDown = [await changePassword("a", "b"), await newPasswordWithCode("a", "b")];
  check("a new page password whose answer broke off is not said to be set: a new backup code may have been lost with it", () => {
    for (const r of brokeOff) assert.ok(!r.ok && /^No answer came from Workroom/.test(r.error), JSON.stringify(r));
    assert.deepEqual(turnedDown.map((r) => [r.ok, r.error, r.field]), [[false, "failed (429)", "now"], [false, "failed (429)", "code"]]);
  });
  // The same rule as for the program (long_functions.rs says why), with a list of its own: `long_components.txt`. The kit's
  // parts (components/) are copies from the design source, and are taken apart there. Lines: a component's and a named function's.
  const LONGEST = 100, TO_SPARE = 30;
  const longOnes = new Map();
  for (const file of readdirSync(join(app, "src"), { recursive: true }).map((f) => f.replaceAll("\\", "/")).filter((f) => /\.tsx?$/.test(f) && !f.startsWith("components/")).sort()) {
    const kind = file.endsWith("x") ? ts.ScriptKind.TSX : ts.ScriptKind.TS;
    const source = ts.createSourceFile(file, readFileSync(join(app, "src", file), "utf8"), ts.ScriptTarget.ES2022, true, kind);
    const line = (at) => source.getLineAndCharacterOfPosition(at).line;
    const look = (node) => {
      const name = ts.isFunctionLike(node) && node.body && (node.name ?? (ts.isVariableDeclaration(node.parent) ? node.parent.name : null))?.getText(source);
      const lines = line(node.end) - line(node.getStart(source)) + 1;
      if (name && lines > LONGEST) longOnes.set(`${file} ${name}`, Math.max(lines, longOnes.get(`${file} ${name}`) ?? 0));
      ts.forEachChild(node, look);
    };
    look(source);
  }
  check("no part of the page grows past what is read in one sitting", () => {
    const list = readFileSync(new URL("long_components.txt", import.meta.url), "utf8").trim().split("\n");
    const known = new Map(list.map((l) => [l.slice(0, l.lastIndexOf(" ")), Number(l.slice(l.lastIndexOf(" ") + 1))]));
    assert.deepEqual(list, [...list].sort(), "long_components.txt is sorted");
    const wrong = [];
    for (const [name, lines] of longOnes) {
      const most = known.get(name);
      if (most === undefined) wrong.push(`${name} has ${lines} lines, more than ${LONGEST}: give its parts components or functions of their own, each named for what it does or shows. Don't add it to long_components.txt; one that was only moved or renamed takes its line there along, with the same number.`);
      else if (lines > most) wrong.push(`${name} has ${lines} lines, and ${most} is the most it may have: what you add gets a component or a function of its own. Don't raise the number.`);
      else if (lines + TO_SPARE <= most) wrong.push(`${name} has ${lines} lines now: write ${Math.ceil(lines / 10) * 10} in place of ${most} in long_components.txt, so that it stays so short.`);
    }
    for (const name of known.keys()) if (!longOnes.has(name)) wrong.push(`${name} is no longer than ${LONGEST} lines now, or is gone: delete its line in long_components.txt.`);
    assert.equal(wrong.join("\n"), "");
  });
} finally {
  rmSync(out, { recursive: true, force: true });
}
console.log(`web-lib: ${checks - failed.length} of ${checks} checks held${failed.length ? `; FAILED: ${failed.join("; ")}` : ""}`);
process.exit(failed.length ? 1 : 0);
