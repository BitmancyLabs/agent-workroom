// seconds: 25
// fits: crates/workroom/web-app/src/lib/soon.ts crates/workroom/web-app/src/lib/appState.ts
// A busy computer: every answer to /api/state takes 2 s while agents talk without end. The page asks for it once at a
// time, so a small request of its own is answered at once, and what happened last is still read.
//   node pages-slow-state.mjs WORKROOM [PICTURE-FOLDER]
import http from "node:http";
import { sleep, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-slow-state"), { b, ok } = w;
const SLOW = 2000, to = new URL(w.url), reads = [];
let stream = null, slow = false, error;
// Between the browser and Workroom: it holds each answer to /api/state back, and puts events into the live stream.
const between = http.createServer((req, res) => {
  const held = slow && req.url.split("?")[0] === "/api/state";
  if (held) reads.push(Date.now());
  const on = http.request({ host: to.hostname, port: to.port, path: req.url, method: req.method, agent: false, headers: { ...req.headers, host: to.host } }, async (answer) => {
    if (held) await sleep(SLOW);
    res.writeHead(answer.statusCode, answer.headers).flushHeaders();
    answer.pipe(res);
    if (req.url.startsWith("/api/events")) stream = res;
  });
  on.on("error", () => res.destroy());
  res.on("close", () => on.destroy());
  req.pipe(on);
});
try {
  await new Promise((go) => between.listen(0, "127.0.0.1", go));
  await b.goto(`http://127.0.0.1:${between.address().port}/#needs`);
  await waitFor(async () => stream, "the live stream");
  await b.settle();
  slow = true;
  let small, last, from = Date.now();
  for (let i = 0; i < 50; i++) {
    last = Date.now();
    stream.write(`data: ${JSON.stringify({ kind: "say", task_id: 1, data: { text: "at work" } })}\n\n`);
    if (i === 25) small = b.evaluate("(async () => { const t = performance.now(); await (await fetch('/api/notices')).text(); return performance.now() - t; })()");
    await sleep(200);
  }
  await sleep(from + 20000 - Date.now());
  const begun = reads.map((t) => t - from).join();
  console.log(`note   50 events in 10 s: ${reads.length} reads of the state in 20 s (${begun}), a small request took ${Math.round(await small)} ms`);
  ok(reads.at(-1) > last, "what happened last is read after it", begun);
  ok(reads.length <= 5 && reads.every((t, i) => !i || t - reads[i - 1] >= SLOW), "50 events are a few reads, none begun before the last one's answer", begun);
  ok(await small < 1000, "a small request in the middle does not wait behind them", String(await small));
} catch (e) { error = e; }
between.close(); between.closeAllConnections();
await w.done(error);
