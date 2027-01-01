// Sending a message feels instant (thread "Make Workroom's page feel instant"): the person's message shows in the
// conversation within six frames of Enter (100 ms where nothing else keeps the computer busy), marked as being sent, however
// long Workroom takes to start the turn (here the send is held back until the message was looked at, as making a sandbox
// after a restart holds its answer back on a real machine); then it is
// the server's own message in the same place, once, with no copy left over. A refused message leaves the conversation
// and comes back into the box. One sent while a turn runs shows at once in the line of waiting messages. The page
// follows a task by reading only its new events, gzipped, and hears a sandbox being made as a passing event that the
// server does not keep.
//   node pages-send.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, sleep, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-send");
const { b, ok, get, post } = w;
const pid = w.project.id;
const ED = "#followup [contenteditable]";
// The person's messages in the conversation, as the server sent them (not the pending one).
const sent = `[...document.querySelectorAll("#stream .msg.you:not(.pending) [data-kind=prompt] .say")].map((e) => e.innerText.trim())`;

// Holds every send of task `t` back until `goOn`, before the browser sends it on, or answers it with `refuse` (a status
// and the server's words) instead. `stop` ends it.
async function holdSends(t, refuse) {
  const held = [];
  let goes = false;
  const pass = (requestId) => refuse
    ? b.send("Fetch.fulfillRequest", { requestId, responseCode: refuse.status, responseHeaders: [{ name: "content-type", value: "application/json" }],
      body: Buffer.from(JSON.stringify({ error: refuse.error })).toString("base64") })
    : b.send("Fetch.continueRequest", { requestId });
  await b.send("Fetch.enable", { patterns: [{ urlPattern: `*/api/tasks/${t}/prompt`, requestStage: "Request" }] });
  const off = b.listen((msg) => {
    if (msg.method !== "Fetch.requestPaused") return;
    if (goes) void pass(msg.params.requestId); else held.push(msg.params.requestId);
  });
  return {
    goOn: async () => { goes = true; for (const id of held.splice(0)) await pass(id); },
    stop: async () => { off(); await b.send("Fetch.disable"); },
  };
}

// Enter, as a keyboard sends it, without waiting for the page to settle (b.key waits for the send's answer).
async function enter() {
  await b.send("Input.dispatchKeyEvent", { type: "keyDown", key: "Enter", code: "Enter", windowsVirtualKeyCode: 13, text: "\r" });
  await b.send("Input.dispatchKeyEvent", { type: "keyUp", key: "Enter", code: "Enter", windowsVirtualKeyCode: 13 });
}

// Counts the frames the page draws from the Enter that sends until the message stands there as being sent: in the
// conversation (`#stream [data-pending]`) or in the line of waiting messages (`.qi.sending`). Frames and not only
// milliseconds: a busy computer makes both late, while a page that waits for a clock or for an answer lets frames pass.
// A page that computes in one go draws none meanwhile, so the time has a limit too, wide enough for a busy computer.
const soon = (x) => x.frames !== null && x.frames <= 6 && x.ms <= 2000;
const timeIt = (where) => b.evaluate(`(() => {
  window.__shown = null; window.__enter = null; window.__frames = 0;
  const frame = () => { if (window.__shown === null) { window.__frames++; requestAnimationFrame(frame); } };
  addEventListener("keydown", (e) => { if (e.key === "Enter" && window.__enter === null) { window.__enter = performance.now(); requestAnimationFrame(frame); } }, { capture: true, once: true });
  const look = () => { if (window.__enter !== null && window.__shown === null && document.querySelector(${JSON.stringify(where)})) window.__shown = performance.now(); };
  new MutationObserver(look).observe(document.body, { childList: true, subtree: true, characterData: true });
})()`);
const shownIn = () => b.evaluate("({ frames: window.__shown === null ? null : window.__frames, ms: window.__shown === null ? null : Math.round(window.__shown - window.__enter) })");

try {
  // Every read of a task the page makes, by its address; and every live event, with the number the browser keeps.
  await b.onLoad(`(() => {
    window.__reads = [];
    const f = window.fetch;
    window.fetch = (u, o) => { if (/\\/api\\/tasks\\/\\d+(\\?|$)/.test(String(u))) window.__reads.push(String(u)); return f(u, o); };
    window.__live = [];
    const ES = window.EventSource;
    window.EventSource = class extends ES {
      set onmessage(h) { super.onmessage = (m) => { try { window.__live.push({ e: JSON.parse(m.data), last: m.lastEventId }); } catch { /* not ours */ } h(m); }; }
      get onmessage() { return super.onmessage; }
    };
  })()`);
  const t = (await post("/api/tasks", { project_id: pid, title: "Talks back", prompt: "say Ready." })).id;
  await b.evaluate(`location.hash = "task-${t}"`);
  await b.reload();
  await b.wait("#stream", 20000);
  await b.click("#act-start");
  await b.until(`document.querySelector('#t-state')?.textContent === 'answer ready to read'`, "the first turn", 40000);

  // A sandbox being made is said to the page while it lasts, as a passing event: no number of its own (the browser's
  // place in the stream stays where it was), and nothing the server keeps.
  const passing = await b.evaluate(`window.__live.filter((x) => x.e.kind === "preparing" && x.e.task_id === ${t}).map((x) => ({ id: x.e.id, last: x.last, text: x.e.data?.text }))`);
  const kept = (await get(`/api/tasks/${t}`)).events.filter((e) => e.kind === "preparing");
  ok(passing.length >= 1 && passing.every((x) => x.id === 0 && x.last !== "0" && /sandbox/.test(x.text)) && kept.length === 0,
    "making the sandbox is said live as a passing event, with no number, and is not kept", JSON.stringify({ passing, kept: kept.length }));

  // The message shows at once, as being sent, while its send is held back.
  let sends = await holdSends(t);
  await b.write(ED, "say Got it.");
  await timeIt("#stream [data-pending]");
  await enter();
  await b.until("window.__shown !== null", "the message to show", 20000).catch(() => {});
  const first = await shownIn();
  const bubble = await b.evaluate(`(() => { const m = document.querySelector("#stream [data-pending]"); return m ? m.innerText : ""; })()`);
  ok(soon(first) && /Sending/.test(bubble) && /say Got it\./.test(bubble),
    "the message shows in the conversation within six frames of Enter, marked as being sent", `${JSON.stringify(first)} · ${JSON.stringify(bubble)}`);
  ok(await b.evaluate(`(document.querySelector(${JSON.stringify(ED)})?.innerText ?? "").trim() === ""`), "the box is empty again at once");
  await w.shot("send-pending.png");
  await sends.goOn();
  await b.until(`/Got it/.test([...document.querySelectorAll("#stream [data-kind=say]")].map((e) => e.innerText).join(" "))`, "the answer", 40000);
  await b.until(`document.querySelector('#t-state')?.textContent === 'answer ready to read'`, "the turn to end", 40000);
  await sends.stop();
  const after = await b.evaluate(`({ pending: document.querySelectorAll("#stream [data-pending]").length, sent: ${sent} })`);
  ok(after.pending === 0 && after.sent.filter((x) => x === "say Got it.").length === 1,
    "once Workroom has it, the message is the server's own, shown once, with no pending copy left", JSON.stringify(after));

  // A refused message leaves the conversation and comes back into the box, to be fixed and sent again.
  sends = await holdSends(t, { status: 409, error: "made-up refusal for the test" });
  await b.write(ED, "say Refused words.");
  await enter();
  await b.until(`!!document.querySelector("#stream [data-pending]")`, "the pending message", 20000).catch(() => {});
  const wasShown = await b.evaluate(`!!document.querySelector("#stream [data-pending]")`);
  await sends.goOn();
  await b.until(`!document.querySelector("#stream [data-pending]") && /Refused words/.test(document.querySelector(${JSON.stringify(ED)})?.innerText ?? "")`, "the refused message back in the box", 20000).catch(() => {});
  const refused = await b.evaluate(`({ pending: document.querySelectorAll("#stream [data-pending]").length, box: document.querySelector(${JSON.stringify(ED)})?.innerText ?? "", sent: ${sent}, toast: document.querySelector("#toast")?.innerText ?? "" })`);
  ok(wasShown && refused.pending === 0 && /say Refused words\./.test(refused.box) && !refused.sent.some((x) => /Refused words/.test(x)) && /made-up refusal/.test(refused.toast),
    "a refused message shows while it is sent, then leaves the conversation and is back in the box, with the refusal said", JSON.stringify(refused));
  await sends.stop();
  await b.write(ED, "");

  // Sent while a turn runs: it shows at once in the line of waiting messages, then is Workroom's own there, once.
  await post(`/api/tasks/${t}/prompt`, { text: "waitfor go\nsay Slept." });
  await b.until(`document.querySelector('#t-state')?.textContent !== 'answer ready to read'`, "the turn to run", 20000);
  sends = await holdSends(t);
  await b.write(ED, "say After the nap.");
  await timeIt(".qi.sending");
  await enter();
  await b.until("window.__shown !== null", "the waiting message to show", 20000).catch(() => {});
  const waiting = await shownIn();
  ok(soon(waiting) && /After the nap/.test(await b.text(".qi.sending")) && !(await b.evaluate(`!!document.querySelector("#stream [data-pending]")`)),
    "a message sent while a turn runs shows in the line of waiting messages within six frames of Enter, not in the conversation", JSON.stringify(waiting));
  await sends.goOn();
  await b.until(`!document.querySelector(".qi.sending") && /After the nap/.test(document.querySelector("#queue")?.textContent ?? "")`, "the message to wait in Workroom's line", 20000).catch(() => {});
  const line = await b.evaluate(`[...document.querySelectorAll("#queue .qi")].map((e) => e.dataset.queued + ":" + e.innerText.split("\\n")[0])`);
  ok(line.length === 1 && !line[0].startsWith("sending"), "then it waits in Workroom's own line, once", JSON.stringify(line));
  await sends.stop();
  await w.go(t);
  // The turn is over when the server has written its last event. The page's own word is late at both ends: the message
  // and its answer can be in the conversation while the page still says the task is ready from the turn before.
  await waitFor(async () => {
    const { events } = await get(`/api/tasks/${t}`);
    const last = events.at(-1);
    return last.kind === "state" && last.data.state === "idle" && events.some((e) => e.kind === "prompt" && /After the nap/.test(e.data.text));
  }, "the waiting message's turn to end", 60000);
  await b.until(`/After the nap/.test((${sent}).join(" ")) && document.querySelector('#t-state')?.textContent === 'answer ready to read'`, "the page to show it", 20000);

  // Following the task read only its new events after the first read, gzipped; the conversation still has it all.
  const reads = await b.evaluate("window.__reads");
  ok(reads.some((u) => new RegExp(`/api/tasks/${t}\\?after=\\d+$`).test(u)), "the page reads a task it follows by its new events only", JSON.stringify(reads.slice(-6)));
  const sizes = await b.evaluate(`(async () => {
    const whole = await fetch("/api/tasks/${t}"); const v = await whole.json();
    const last = v.events.at(-1).id;
    const some = await (await fetch("/api/tasks/${t}?after=" + (last - 2))).json();
    const none = await (await fetch("/api/tasks/${t}?after=" + last)).json();
    return { gz: whole.headers.get("content-encoding"), all: v.events.length, some: some.events.map((e) => e.id), none: none.events.length, after: none.events_after, last };
  })()`);
  ok(sizes.gz === "gzip" && sizes.some.join() === `${sizes.last - 1},${sizes.last}` && sizes.none === 0 && sizes.after === sizes.last,
    "a task's view goes gzipped, and ?after=N holds only its events after N", JSON.stringify(sizes));
  const v = await get(`/api/tasks/${t}`);
  const all = v.events.filter((e) => e.kind === "prompt" && e.data.by === "person").map((e) => e.data.text);
  const shown = await b.evaluate(sent);
  ok(all.join("|") === shown.join("|"), "the conversation shows every message the server has, in order, each once", JSON.stringify({ all, shown }));
  await waitFor(async () => (await get(`/api/tasks/${t}`)).task.state !== "working", "the task to rest", 20000).catch(() => {});
  await sleep(10);
  await w.done();
} catch (e) {
  await w.done(e);
}
