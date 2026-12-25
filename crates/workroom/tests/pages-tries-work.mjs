// seconds: 30
// fits: crates/workroom/web-app/src/pages/Attempts.tsx crates/workroom/web-app/src/task/AttemptCard.tsx crates/workroom/web-app/src/task/keepAttempt.tsx crates/workroom/src/engine/attempts_view.rs
// The page of one task given to three agents: each attempt beside the others with the same parts in the same order. One
// asks and is answered there, one works, and one is done with a long answer and forty changed files, one press from the
// change itself. "Keep this one", pressed while another still works, says so and asks once; the kept one's page opens and
// it is finished as any other task. Before that an attempt's own page takes no message and offers nothing the server would
// refuse. Pictures at four widths, light and dark, where nothing runs off the side.
//   node pages-tries-work.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-tries-work");
const { b, ok, get, post, fits } = w;
const pid = w.project.id;
const literal = (text) => JSON.stringify(text).replace(/[<>\/\u2028\u2029]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const has = (css) => b.evaluate(`!!document.querySelector(${literal(css)})`);
const seen = (css) => b.evaluate(`!!document.querySelector(${literal(css)})?.offsetParent`);
const at = (n, css = "") => `#attempts-cards [data-attempt='${n}'] ${css}`;
const says = (n, word, ms = 30000) => b.until(`document.querySelector(${literal(at(n).trim())})?.dataset.says === ${literal(word)}`, `attempt ${n} to be ${word}`, ms);
const TITLE = "Write the letter to the neighbours about the garden, the hedge and the shared path behind the houses";
const LONG = Array.from({ length: 40 }, (_, i) => `Paragraph ${i + 1} of what it did, with a_very_long_word_that_has_no_place_to_break_${"x".repeat(60)}.`).join("\\n\\n");

try {
  const files = "bash for i in $(seq -w 1 39); do echo \"line $i\" > a-rather-long-file-name-for-a-part-of-the-letter-$i.txt; done";
  const prompt = `ask Which colour?|Red|Blue\nwaitfor go\nwritenow letter.txt Dear all\n${files}\nmd ${LONG}`;
  const made = await post(`/api/projects/${pid}/tries`, { title: TITLE, prompt, mode: "accept-edits", attempts: [{ kind: "claude" }, { kind: "claude", model: "haiku" }, { kind: "claude" }] });
  const t = made.attempts.map((a) => a.task);
  const view = (id) => get(`/api/tasks/${id}`);
  await post(`/api/projects/${pid}/check-command`, { command: "echo looked" });
  // What agents may do without asking changed, so "Before you start" is accepted again.
  await post(`/api/projects/${pid}/settings`, { key: "rules.commands", value: "allow" });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });

  // --------------------------------------------------------------------------------- not begun, and then asking
  await b.viewport(1700, 1000, false);
  await b.goto(`${w.url}#attempts/${pid}/${made.id}`);
  await b.wait(at(3), 20000);
  ok([1, 2, 3].every(Boolean) && (await b.text("#attempts-start")) === "Start 3 attempts" && !(await has("[data-act=keep]")), "made and not begun, the page starts all of them and keeps none yet");
  await b.click("#attempts-start");
  for (const n of [1, 2, 3]) await says(n, "asks you");
  ok(/Which colour\?/.test(await b.text(at(3, "[data-part=asks]"))), "each question stands in the card of the attempt that asks");
  const parts = await b.evaluate("[...document.querySelectorAll('#attempts-cards [data-attempt]')].map((c) => [...c.querySelectorAll('[data-part]')].map((e) => [e.dataset.part, Math.round(e.getBoundingClientRect().top)]))");
  ok(new Set(parts.map((p) => JSON.stringify(p))).size === 1 && parts[0].map(([p]) => p).join() === "stands,asks,said,changes,check,used,actions", "the parts of the three are the same, in one order and at one height", JSON.stringify(parts));

  // Answered from the page of the work: the first two go on.
  for (const n of [1, 2]) {
    await b.evaluate(`[...document.querySelectorAll(${literal(at(n, "[data-part=asks] button, " + at(n, "[data-part=asks] [role=radio]")))})].find((e) => e.innerText.trim().startsWith('Red')).click()`);
    await b.settle();
    if (await b.evaluate(`document.querySelector(${literal(at(n).trim())}).dataset.says === 'asks you'`)) {
      const send = `[...document.querySelectorAll(${literal(at(n, "[data-part=asks] button"))})].find((e) => /^(Answer|Send)/.test(e.innerText.trim()) && !e.disabled)`;
      await b.evaluate(`${send}?.click()`);
    }
    await says(n, "working");
  }
  ok((await view(t[0])).permissions.length === 0 && (await view(t[1])).permissions.length === 0, "answered on the page of the work, the two go on");
  w.go(t[0]);
  await says(1, "done", 60000);
  await b.until(`/check passed/.test(document.querySelector(${literal(at(1, "[data-part=check]"))})?.innerText ?? '')`, "the check of the first", 60000);

  // -------------------------------------------------------------------------- one asks, one works, one is done
  ok(/1 asks you, 1 working, 1 done/.test(await b.text("#attempts-stand")), "the head says how all stand", await b.text("#attempts-stand"));
  const first = at(1, "[data-part=changes]");
  ok(/40 files/.test(await b.text(first)) && (await b.evaluate(`document.querySelectorAll(${literal(`${first} [data-file]`)}).length`)) === 8 && /Show all 40/.test(await b.text(first)), "forty files are said, eight are shown, and the rest is one press away", await b.text(first));
  await b.evaluate(`[...document.querySelectorAll(${literal(`${first} button`)})].find((e) => e.innerText.startsWith('Show all')).click()`); await b.settle();
  await b.click(`${first} [data-file='letter.txt']`);
  ok(/\+Dear all/.test(await b.text(`${first} #at-1-change`)), "one press on a file shows the change itself", await b.text(`${first} #at-1-change`));
  ok(/Show all/.test(await b.text(at(1, "[data-part=said]"))) && /\$|tokens/.test(await b.text(at(1, "[data-slot=used]"))) && /Nothing yet/.test(await b.text(at(2, "[data-part=changes]"))) && /has not run yet/.test(await b.text(at(2, "[data-part=check]"))),
    "a long answer is folded, what it used is said, and what is not there yet says so", await b.text(at(2)));
  ok(!/\b(best|winner|score|rank)/i.test(await b.text("#attempts")), "nothing is marked as the best");
  const names = await b.evaluate("[...document.querySelectorAll('#attempts-cards [data-part=actions] button')].map((e) => e.getAttribute('aria-label'))");
  ok(names.length === 6 && names.every((n) => /attempt [123]$/.test(n)), "a screen reader hears which attempt a button is for", JSON.stringify(names));

  for (const theme of ["light", "dark"]) {
    await b.evaluate(`localStorage.setItem('workroom.theme', ${literal(theme)})`);
    await b.reload(); await b.wait(at(3), 20000);
    for (const [width, height] of [[2300, 1200], [950, 900], [710, 900], [390, 844]]) {
      await b.viewport(width, height, width < 641); await b.settle();
      const shown = await b.evaluate("[...document.querySelectorAll('#attempts-cards [data-attempt]')].filter((e) => e.offsetParent).map((e) => e.dataset.attempt).join()");
      const out = await b.evaluate("[...document.querySelectorAll('#attempts, #attempts-cards, #attempts-cards [data-attempt], #attempts-cards [data-part], #attempts-cards [data-file]')].filter((e) => e.offsetParent && e.scrollWidth > e.clientWidth + 1).map((e) => e.dataset.part ?? e.dataset.file ?? e.id)");
      ok((await fits()) && !out.length && shown === (width === 2300 ? "1,2,3" : "3") && (await seen("[data-name=attempt]")) === (width !== 2300), `${width} px ${theme}: ${width === 2300 ? "the three stand beside each other" : "one at a time, the one that asks first"}, and nothing runs off`, JSON.stringify([shown, out]));
      await w.shot(`tries-work-${width}-${theme}.png`);
    }
    // One at a time: the switch says how each stands, and the address keeps which is looked at.
    if (theme === "light") {
      ok(/Attempt 1: done\s*Attempt 2: working\s*Attempt 3: asks you/.test(await b.text("[role=radiogroup][aria-label='Which attempt is shown']")), "the switch says how each stands", await b.text("[role=radiogroup]"));
      await b.click("[data-name=attempt][data-value='1']");
      ok(await seen(at(1)) && !(await seen(at(3))) && /\?attempt=1$/.test(await b.evaluate("location.hash")), "a press shows another one");
      await b.reload(); await b.wait(at(1), 20000);
      ok(await seen(at(1)), "which is the one shown after a load");
      const same = await b.evaluate(`[...document.querySelectorAll(${literal(at(1, "[data-part]"))})].map((e) => e.dataset.part).join()`);
      ok(same === "stands,asks,said,changes,check,used,actions", "no part is dropped on a phone", same);
      await b.evaluate(`history.replaceState(null, '', ${literal(`#attempts/${pid}/${made.id}`)})`);
    }
    await b.viewport(1700, 1000, false);
  }

  // ------------------------------------------------------------------------------------ an attempt's own page
  await b.click(at(1, "[data-act=open]"));
  await b.wait(`#t-key[data-id="${t[0]}"]`, 20000); await b.wait("#once-kept", 10000);
  ok(/You can write to it once you have kept it/.test(await b.text("#composer")) && !(await has("#composer [contenteditable=true], #composer textarea")), "in the reply box's place one line says that it can be written to once it is kept");
  const offered = await b.evaluate("[...document.querySelectorAll('#details button, #t-next')].filter((e) => e.offsetParent).map((e) => e.id)");
  ok(offered.includes("act-keep") && !offered.some((x) => ["act-merge", "act-update", "act-retry", "act-done", "act-combine", "link-add"].includes(x)), "Keep this one stands where Finish does, and nothing is offered that would be refused", JSON.stringify(offered));
  ok(((await b.text("#task, #view-task").catch(() => "")) + (await b.text("#t-attempts"))).match(/you can choose now/gi) === null && (await b.text("#t-choose")) === "See them beside each other", "the way to the work's page is one link", await b.text("#t-attempts"));
  await b.click("#t-choose");
  await b.wait(at(2), 20000);

  // --------------------------------------------------------------------- kept while another still works, and finished
  await b.click(at(1, "[data-act=keep]"));
  await b.wait("[data-slot=alert-dialog-content]", 5000);
  const asks = await b.text("[data-slot=alert-dialog-content]");
  ok(/Keep attempt 1\?/.test(asks) && /still work/.test(asks) && /2 and 3 are discarded/.test(asks) && /can still look/.test(asks) && /can't be taken back/.test(asks), "Keep this one asks once, and says that others still work and what becomes of them", asks);
  await w.answer("Not now");
  ok((await get(`/api/projects/${pid}/tries/${made.id}`)).state === "open", "not now changes nothing");
  await b.click(at(1, "[data-act=keep]"));
  await w.answer("Keep this one");
  await b.wait(`#t-key[data-id="${t[0]}"]`, 20000);
  await b.until("!!document.querySelector('#act-merge') && !document.querySelector('#act-merge').hidden", "Finish to be offered", 20000);
  ok(!(await has("#t-attempts")) && !(await has("#once-kept")) && await has("#composer [contenteditable=true], #composer textarea"), "the kept one's page opens, a task like any other");
  await waitFor(async () => (await view(t[1])).task.state === "discarded" && (await view(t[2])).task.state === "discarded", "the others to be discarded");
  await b.click("#act-merge");
  await w.press("Finish", "[data-slot=alert-dialog-content] button").catch(async () => b.evaluate("[...document.querySelectorAll('[data-slot=alert-dialog-content] button')].at(-1).click()"));
  await waitFor(async () => (await view(t[0])).task.state === "merged", "it to be finished");
  ok(true, "and it is finished into the project");
  await b.goto(`${w.url}#attempts/${pid}/${made.id}`);
  await b.wait("#attempts-kept", 20000);
  ok(/Attempt 1 was kept/.test(await b.text("#attempts-stand")) && !(await has("[data-act=keep]")) && !(await has("#attempts-none")) && await has(at(2, "[data-act=open]")), "the work's page says what was decided, and the others can still be looked at", await b.text("#attempts-stand"));
  for (const [width, height] of [[2300, 1200], [390, 844]]) { await b.viewport(width, height, width < 641); await b.settle(); ok(await fits(), `${width} px: after the choice nothing runs off`); await w.shot(`tries-kept-${width}.png`); }
} catch (e) { await w.done(e); }
await w.done();
