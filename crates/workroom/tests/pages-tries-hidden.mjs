// seconds: 45
// fits: crates/workroom/web-app/src/views/SeveralAgents.tsx crates/workroom/web-app/src/pages/Attempts.tsx crates/workroom/web-app/src/task/AttemptCard.tsx crates/workroom/web-app/src/task/TaskOrAsk.tsx crates/workroom/web-app/src/task/ranAs.ts crates/workroom/web-app/src/lib/attempts.ts crates/workroom/src/engine/attempts_hidden.rs
// Hidden who did what until the choice. The form for several agents has one switch for it, off by default. Turned on, the
// page of the work, the lists, Needs you and the bell name no agent, account, model or use of an attempt; a question is
// answered there; an attempt's own page asks before it opens, from every way that leads to it; and the choice names them
// all. "Show who did what" shows them before the choice, and offers no way back. Pictures at four widths, light and dark.
//   node pages-tries-hidden.mjs WORKROOM [PICTURE-FOLDER]
import { join } from "node:path";
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-tries-hidden");
const { b, ok, get, post, fits, pick } = w;
const pid = w.project.id;
const literal = (text) => JSON.stringify(text).replace(/[<>\/\u2028\u2029]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const has = (css) => b.evaluate(`!!document.querySelector(${literal(css)})`);
const card = (n, css = "") => `#attempts-cards [data-attempt='${n}'] ${css}`.trim();
const says = (n, word) => b.until(`document.querySelector(${literal(card(n))})?.dataset.says === ${literal(word)}`, `attempt ${n} to be ${word}`, 60000).catch(async (e) => {
  const [, project, id] = (await b.evaluate("location.hash")).split("?")[0].split("/");
  const held = (await get(`/api/projects/${project}/tries/${id}`)).attempts.map((a) => [a.place, a.says, a.waits, a.note, a.asks.length]);
  throw new Error(`${e.message}; the server says ${JSON.stringify(held)}, the page ${JSON.stringify(await b.text("#attempts"))}`);
});
const openForm = async () => { await b.click("#task-new"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 5000); };
// What the page says to the eye and to a screen reader, and what it holds unseen.
const NAMES = /Copywriter|Haiku|haiku|Opus|opus|Claude Code|\$|tokens/;
const whole = () => b.evaluate("document.body.innerText + [...document.querySelectorAll('[aria-label], [title]')].map((e) => ` ${e.getAttribute('aria-label') ?? ''} ${e.title}`).join('')");
const named = async (css) => (await b.text(css)).match(NAMES)?.[0] ?? "";
const TITLE = "Write the letter to the neighbours about the garden, the hedge and the shared path";
const pictures = async (name, css, open) => {
  for (const theme of ["light", "dark"]) {
    await b.evaluate(`localStorage.setItem('workroom.theme', ${literal(theme)})`);
    await b.reload(); await open?.(); await b.wait(css, 20000);
    for (const [width, height] of [[2300, 1200], [950, 900], [710, 900], [390, 844]]) {
      await b.viewport(width, height, width < 641); await b.settle();
      const out = await b.evaluate("[...document.querySelectorAll('#task-form, #task-attempts, #attempts, #attempts-hidden, #attempts-cards [data-part], #t-hidden')].filter((e) => e.offsetParent && e.scrollWidth > e.clientWidth + 1).map((e) => e.dataset.part ?? e.id)");
      ok((await fits()) && !out.length, `${name} at ${width} px, ${theme}: nothing runs off`, JSON.stringify(out));
      await w.shot(`tries-${name}-${width}-${theme}.png`);
    }
    await b.viewport(1700, 1000, false);
  }
};

try {
  await post("/api/orgs/default/agents", { name: "Copywriter", kind: "claude", model: "opus", mode: "accept-edits", instructions: "Write short sentences." });
  await b.viewport(1700, 1000, false);
  await w.open("overview");

  // ------------------------------------------------------------------------------------------------- the form
  await openForm();
  ok(!(await has("#task-hide")), "the form for one agent has nothing to hide");
  await b.type("#task-title", TITLE);
  await b.type("#task-prompt", "ask Which colour?|Red|Blue\nwaitfor go\ncost 7.25\nwritenow letter.txt Dear all");
  await b.click("#task-several");
  await b.wait("#try-1-named", 10000);
  await pick("#try-1-named", "Copywriter");
  await pick("#try-2-model", "Haiku");
  const on = () => b.evaluate("document.querySelector('[role=switch][aria-labelledby=task-hide-label]')?.getAttribute('aria-checked')");
  ok((await on()) === "false" && (await b.text("#task-hide-label")) === "Hide who did what until I choose" && (await b.text("#task-hide-help")) === "The page mixes their order and names them once you have chosen.",
    "with more than one agent there is one switch, off, and one line that says what it does", await b.text("#task-attempts"));
  await b.click("#task-hide-label");
  ok((await on()) === "true", "its words turn it on too");
  await pictures("hide-form", "#task-attempts", openForm);
  await openForm(); await b.wait("#task-attempts", 5000);
  ok((await on()) === "true", "after a load of the page it is still on");
  await b.click("#task-start");
  await b.wait(card(2), 30000);

  // ------------------------------------------------------------------------------------- hidden, while both ask
  for (const n of [1, 2]) await says(n, "asks you");
  const at = (await b.evaluate("location.hash")).split("?")[0], id = Number(at.split("/").pop());
  const work = () => get(`/api/projects/${pid}/tries/${id}`);
  const t = (await work()).attempts.map((a) => a.task);
  // Which of them the form named first: only the full tasks say so.
  const copywriter = (await Promise.all(t.map((x) => get(`/api/tasks/${x}`)))).findIndex((v) => v.task.named_agent) + 1;
  ok(copywriter > 0 && (await work()).hidden === true, "the server hides it, and the attempts are the ones of the form");
  ok((await named("#attempts")) === "" && (await b.text(card(1, "[data-slot=who]"))) === "Shown after you choose" && (await b.text(card(2, "[data-slot=used]"))) === "Shown after you choose" && !/Shown after/.test(await b.text(card(1, "[data-slot=worked]")).catch(() => "")),
    "the page says when who did it and what it used is shown, and names nobody", await b.text(card(1)));
  ok((await b.text("#attempts-hidden")) === "Who did what is hidden until you choose. Show who did what", "the line at the top says so once, with the way to show it", await b.text("#attempts-hidden"));
  ok(/Which colour\?/.test(await b.text(card(1, "[data-part=asks]"))), "the question of an attempt stands on the page");
  await pictures("hidden", card(1));

  // The lists, Needs you and the bell.
  await w.open("needs");
  await b.until("/attempt 1 of 2/i.test(document.querySelector('#needs-list')?.innerText ?? '') && /attempt 2 of 2/i.test(document.querySelector('#needs-list').innerText)", "both questions in Needs you", 20000);
  ok((await named("#needs-list")) === "", "Needs you names nobody", await b.text("#needs-list"));
  for (const view of ["overview", "board"]) {
    await w.open(view);
    await b.until(`document.body.innerText.includes(${literal(TITLE)})`, `the work on ${view}`, 20000); await b.settle();
    const found = (await whole()).split("\n").filter((line) => /Copywriter|Haiku|opus/i.test(line));
    ok(!found.length, `${view} names nobody`, found.join(" | "));
  }
  await b.click("#bell");
  await b.wait("#notices", 10000);
  await b.until("/attempt [12] of 2/.test(document.querySelector('#notices')?.innerText ?? '')", "the questions in the bell", 20000);
  ok((await named("#notices")) === "", "the bell names nobody", await b.text("#notices"));
  // From the bell to the work's page, where the question is answered.
  await b.evaluate("[...document.querySelectorAll('#notices button, #notices a')].find((e) => e.innerText.includes('attempt 1 of 2')).click()");
  await b.wait(card(1), 20000);
  ok(!(await has("#t-key")), "what the bell tells of opens the page of the work");
  for (const n of [1, 2]) {
    await b.evaluate(`[...document.querySelectorAll(${literal(card(n, "[data-part=asks] button"))}), ...document.querySelectorAll(${literal(card(n, "[data-part=asks] [role=radio]"))})].find((e) => e.innerText.trim().startsWith('Red')).click()`);
    await b.settle();
    if ((await b.evaluate(`document.querySelector(${literal(card(n))}).dataset.says`)) === "asks you") {
      await b.evaluate(`[...document.querySelectorAll(${literal(card(n, "[data-part=asks] button"))})].find((e) => e.innerText.trim().startsWith('Answer') || e.innerText.trim().startsWith('Send'))?.click()`);
    }
    await says(n, "working");
  }
  ok((await named("#attempts")) === "", "answered on the page of the work, they go on, and nobody is named");

  // ------------------------------------------------------------------------------ an attempt's own page asks first
  await b.click(card(2, "[data-act=open]"));
  await b.wait("#t-hidden", 20000);
  const gate = await b.text("#t-hidden");
  ok(/This attempt’s own page says which agent did it/.test(gate) && /Open it anyway/.test(gate) && /Cancel/.test(gate) && !NAMES.test(gate) && !(await has("#t-key")), "Open it asks first", gate);
  await w.shot("tries-hidden-ask.png");
  await b.click("#t-hidden-cancel");
  await b.wait(card(2), 20000);
  ok(true, "Cancel goes back to the page of the work");
  await b.goto(`${w.url}#task-${t[1]}`);
  await b.wait("#t-hidden", 20000);
  ok(!(await has("#t-key")), "its address asks too");
  await b.click("#t-hidden-open");
  await b.wait(`#t-key[data-id="${t[1]}"]`, 20000);
  ok(true, "Open it anyway opens it");

  // ----------------------------------------------------------------------------------------------- the choice
  for (const x of t) w.go(x);
  await b.goto(`${w.url}#${at.slice(1)}`); await b.wait(card(2), 20000);
  await waitFor(async () => (await work()).try?.choose, "both to end");
  await b.until("/you can choose now/.test(document.querySelector('#attempts-stand')?.innerText ?? '')", "the choice to be offered", 20000);
  ok((await named("#attempts")) === "", "with both done nobody is named yet, and no use is said", await named("#attempts"));
  await b.click(card(copywriter, "[data-act=keep]")); await b.wait("[data-slot=alert-dialog-content]", 5000);
  const asks = await b.text("[data-slot=alert-dialog-content]");
  ok(asks.includes(`Keep attempt ${copywriter}?`) && !NAMES.test(asks), "Keep asks as ever, without a name", asks);
  await w.answer("Keep this one");
  await b.until("document.querySelector('#attempts')?.dataset.state === 'kept'", "the choice to show", 20000);
  const stand = await b.text("#attempts-stand");
  ok(stand.startsWith(`Attempt ${copywriter} was kept: Copywriter, Opus.`), "the page says at the top who it was", stand);
  await b.until(`/7\\.25|tokens/.test(document.querySelector(${literal(card(3 - copywriter, "[data-slot=used]"))})?.innerText ?? '')`, "what the other one used", 20000);
  ok(/Haiku/.test(await b.text(card(3 - copywriter, "[data-slot=who]"))) && /Copywriter/.test(await b.text(card(copywriter))) && !(await has("#attempts-hidden")), "and everything is shown", await b.text("#attempts-cards"));
  await pictures("hidden-chosen", card(1));

  // ------------------------------------------------------------------------------------- shown before the choice
  const made = await post(`/api/projects/${pid}/tries`, { title: "Name the shop", prompt: "say Quince", hide: true, attempts: [{ kind: "claude", model: "haiku" }, { kind: "claude", model: "opus" }] });
  await b.goto(`${w.url}#attempts/${pid}/${made.id}`); await b.wait("#attempts-show", 20000);
  await b.click("#attempts-show");
  await b.gone("#attempts-hidden", 20000);
  await b.until(`/Haiku|Opus/.test(document.querySelector(${literal(card(1, "[data-slot=who]"))})?.innerText ?? '')`, "who does each", 20000);
  ok((await get(`/api/projects/${pid}/tries/${made.id}`)).hidden === false, "Show who did what shows it before the choice");
  await b.reload(); await b.wait(card(2), 20000);
  ok(!(await has("#attempts-hidden")) && /Haiku|Opus/.test(await b.text(card(2, "[data-slot=who]"))), "for good, with no way to hide it again");
  await b.click(card(2, "[data-act=open]"));
  await b.wait(`#t-key[data-id="${made.attempts[1].task}"]`, 20000);
  ok(!(await has("#t-hidden")), "and an attempt's own page opens at once");

  // --------------------------------------------- a question that comes while the page reads the work for the first time
  const late = await post(`/api/projects/${pid}/tries`, { title: "Paint the door", prompt: "waitfor go\nask Which colour?|Red|Blue", hide: true, attempts: [{ kind: "claude" }, { kind: "claude" }] });
  const path = `/api/projects/${pid}/tries/${late.id}`;
  await post(`${path}/start`);
  await waitFor(async () => (await get(path)).attempts.every((a) => a.says === "working"), "both to work");
  const off = await b.onLoad(`{ const f = window.fetch, go = new Promise((r) => { window.__go = r; }); let first = true;
    window.fetch = async (...a) => { const said = await f(...a); if (first && String(a[0]?.url ?? a[0]).endsWith(${literal(path)})) { first = false; window.__held = true; await go; } return said; }; }`);
  await b.evaluate(`location.hash = ${literal(`#attempts/${pid}/${late.id}`)}`);
  await b.reload();
  await b.until("window.__held && !!document.querySelector('#live.on')", "the first answer to be held back, and the page to be live", 20000);
  for (const a of late.attempts) w.go(a.task);
  await waitFor(async () => (await get(path)).attempts.every((a) => a.asks.length), "both to ask");
  await b.evaluate("window.__go()");
  await b.wait(card(2), 20000);
  for (const n of [1, 2]) await says(n, "asks you");
  ok(true, "a question that came while the page read the work for the first time is there too");
  await off();

  // ------------------------- one that was discarded by itself is hidden too, and a budget says nothing of what one used
  const three = await post(`/api/projects/${pid}/tries`, { title: "Mend the gate", prompt: "say Oak", hide: true, attempts: [{ agent: "copywriter" }, { agent: "copywriter" }, { agent: "copywriter" }] });
  const gone = three.attempts[0].task;
  await post(`/api/projects/${pid}/tries/${three.id}/start`);
  await waitFor(async () => (await get(`/api/projects/${pid}/tries/${three.id}`)).attempts[0].says === "done", "the first to end");
  await post(`/api/tasks/${gone}/discard`, {});
  await waitFor(async () => (await get(`/api/tasks/${gone}`)).task.state === "discarded", "the first to be discarded");
  // Two entries more in what the page reads of the record: of a budget for each item, and of the whole organization's.
  const more = [["item", 72.5], ["org:default", 12]].map(([scope, percent], i) => ({ seq: 900001 + i, ts: Math.floor(Date.now() / 1000), actor: "agent:claude", action: "budget.warn", subject: `task/${gone}`, detail: { budget: "lantern", scope, percent } }));
  const added = await b.onLoad(`{ const f = window.fetch; window.fetch = async (...a) => { const said = await f(...a); if (!String(a[0]?.url ?? a[0]).includes("/api/record?")) return said;
    const all = await said.json(); return new Response(JSON.stringify({ ...all, entries: [...all.entries, ...${literal(more)}] }), { status: 200, headers: { "content-type": "application/json" } }); }; }`);
  await w.open("overview"); await b.reload();
  await b.until("/lantern is 12% used/.test(document.querySelector('#happened')?.innerText ?? '')", "what happened to be there", 20000); await b.settle();
  const told = await b.text("#happened");
  ok(!/Copywriter|Claude|72/.test(told), "what happened names nobody for a discarded attempt either, nor how much of a budget it used", told);
  await added();
  await b.goto(`${w.url}#task-${gone}`);
  await b.wait("#t-hidden, #t-key", 20000);
  ok(await has("#t-hidden"), "the page of a discarded attempt asks before it opens, while the choice is open");
  await b.click("#t-hidden-cancel");
  await b.wait(card(1), 20000);
  ok((await b.evaluate("location.hash")).startsWith(`#attempts/${pid}/${three.id}`), "and Cancel goes to the page of its work");

  // ---------------------- a command that asks in Needs you says that it reaches the network, and not where or who asks
  await post("/api/accounts", { id: "marigold", label: "Marigold plan", kind: "acp", program: join(import.meta.dirname, "fake_acp.py"), args: "acp", egress: "", offer: true });
  await post(`/api/projects/${pid}/settings`, { key: "agent.commands_egress", value: "pypi.org:443" });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  // What Claude Code runs reaches nothing; what another program runs reaches the place that was opened.
  const two = await post(`/api/projects/${pid}/tries`, { title: "Count the seeds", prompt: "bash touch seeds.txt", mode: "ask", hide: true, attempts: [{ kind: "claude" }, { kind: "marigold" }] });
  await post(`/api/projects/${pid}/tries/${two.id}/start`);
  const asking = async () => (await get(`/api/projects/${pid}/tries/${two.id}`)).attempts;
  await waitFor(async () => (await asking()).every((a) => a.asks.length), "both to ask for their command");
  await w.open("needs");
  for (const a of await asking()) {
    const reaches = (await get(`/api/tasks/${a.task}`)).task.kind === "marigold", css = `#needs-list [data-perm='${a.asks[0].id}']`;
    await b.until(`/It runs in the sandbox/.test(document.querySelector(${literal(css)})?.innerText ?? '')`, "the card to say where the command runs", 20000);
    const text = await b.text(css);
    ok(text.includes(`It runs in the sandbox, on this task's own copy of the project, ${reaches ? "and can reach some places on the network: the page of the work names them." : "with no network."}`),
      reaches ? "a command that can reach the network says so in Needs you" : "one that reaches nothing says that there is no network", text);
    ok(!/pypi|Marigold|marigold|Claude/.test(text), "and names neither a place nor who asks", text);
  }
} catch (e) { await w.done(e); }
await w.done();
