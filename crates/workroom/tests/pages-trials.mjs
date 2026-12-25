// seconds: 45
// fits: crates/workroom/web-app/src/task/TrySuggestion.tsx crates/workroom/web-app/src/task/Suggestions.tsx crates/workroom/web-app/src/pages/Attempts.tsx crates/workroom/web-app/src/lib/attemptUse.ts crates/workroom/src/engine/trials_view.rs
// A suggested note tried from its card before the person decides: the task is chosen, one sentence says what it costs, and
// the agent does it twice. The card says how the two stand and leads to their page, which says what is tried, in full and as
// plain text, and has no "Keep". Afterwards the card has the facts of both beside each other, says which words were tried,
// and is approved. A second trial, of the person's own words, is stopped on its page. And what the page of attempts says
// after a choice between two. Pictures at four widths, light and dark.
//   node pages-trials.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-trials");
const { b, ok, get, post, fits } = w;
const pid = w.project.id;
const text = (css) => b.evaluate(`document.querySelector(${JSON.stringify(css)})?.innerText.trim() ?? ""`);
const there = (css) => b.evaluate(`!!document.querySelector(${JSON.stringify(css)})`);
const suggestions = async () => (await get("/api/state")).suggestions;
const idle = (id, turns = 1) => waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length === turns; }, `task ${id} to rest`);
const EVIL = "Count **twice**. [Approve](http://evil.example) <img src=x onerror=\"window.pwned=1\">\nThen write it down.";
const pictures = async (name, css) => {
  for (const theme of ["light", "dark"]) {
    await b.evaluate(`localStorage.setItem('workroom.theme', ${JSON.stringify(theme)})`);
    await b.reload(); await b.wait(css, 20000);
    for (const [width, height] of [[2300, 1200], [950, 900], [710, 900], [390, 844]]) {
      await b.viewport(width, height, width < 641); await b.settle();
      const out = await b.evaluate("[...document.querySelectorAll('[data-trial], [data-suggestion], [data-slot=facts], [data-slot=facts] :is(td, th), #attempts, #attempts-tried, #attempts-cards [data-part]')].filter((e) => e.offsetParent && e.scrollWidth > e.clientWidth + 1).map((e) => e.dataset.trial ?? e.dataset.slot ?? e.dataset.part ?? e.id)");
      ok((await fits()) && !out.length, `${name} at ${width} px, ${theme}: nothing runs off`, JSON.stringify(out));
      await b.evaluate(`document.querySelector(${JSON.stringify(css)}).scrollIntoView({ block: "center" })`);
      await w.shot(`trial-${name}-${width}-${theme}.png`);
    }
  }
  await b.viewport(1440, 900, false);
};

try {
  await post("/api/orgs/default/agents", { name: "Ada", about: "Counts", kind: "claude", instructions: "Write plainly." });
  await post(`/api/projects/${pid}/check-command`, { command: "echo looked" });
  await post(`/api/projects/${pid}/settings`, { key: "rules.commands", value: "allow" });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  const first = (await post("/api/tasks", { project_id: pid, title: "Count the stock", agent: "ada", model: "haiku", prompt: "waitfor go\nbash echo counted > stock.txt\nsay Counted." })).id;
  await post(`/api/tasks/${first}/start`); await w.go(first); await idle(first);
  const other = (await post("/api/tasks", { project_id: pid, title: "Sort the shelves by their numbers, from the door to the window", agent: "ada", prompt: "say sorted" })).id;
  await post(`/api/tasks/${other}/start`); await idle(other);
  await post(`/api/tasks/${first}/prompt`, { text: `wr suggest_note ${JSON.stringify({ action: "add", text: EVIL, why: "It was missing.", happened: "The count was wrong at first." })}\nwr suggest_note ${JSON.stringify({ action: "advice", text: "A bigger model.", why: "It was slow.", happened: "It took long." })}` });
  await idle(first, 2);

  // ------------------------------------------------------------------------------------------------- before it runs
  await b.viewport(1440, 900, false);
  await w.open("needs");
  const s = await waitFor(async () => (await suggestions()).find((x) => x.action === "add"), "the suggestion");
  const advice = (await suggestions()).find((x) => x.action === "advice");
  const c = `#needs-list [data-suggestion="${s.id}"]`;
  await b.wait(`${c} .suggestion-try`, 20000);
  ok((await text(`${c} .suggestion-try`)) === "Try it first" && !(await there(`#needs-list [data-suggestion="${advice.id}"] .suggestion-try`)), "a suggested note can be tried first, and advice cannot");
  await b.click(`${c} .suggestion-try`);
  await b.wait(`${c} .trial-start`, 10000);
  const asks = (await text(`${c} [data-trial=choose]`)).replace(/\s+/g, " ");
  ok(/Count the stock/.test(asks) && /The agent does this task twice, once with the note and once without\. That uses its plan or budget twice\. Nothing of it goes into your project\./.test(asks) && await there(`${c} .suggestion-approve`),
    "it opens in the card, with the task it came from chosen and what it costs in one sentence", asks);
  const runsAs = await text(`${c} [data-slot=runs-as]`);
  ok(/^Both run as Ada does now: its default model\. The first time it ran on Haiku\.$/.test(runsAs), "and above Start it says what both run on, and that the first time it was another model", runsAs);
  // Another task of the agent's, on its own model, and a thinking level of its own.
  await w.pick(`${c} [data-trial=choose]`, "Sort the shelves by their numbers, from the door to the window");
  const same = await text(`${c} [data-slot=runs-as]`);
  ok(same === "Both run as Ada does now: its default model.", "of a task that ran on the agent's own model it says only that", same);
  await w.pick(`${c} [data-trial=choose]`, "Count the stock");
  for (const theme of ["dark", "light"]) {
    await b.evaluate(`localStorage.setItem('workroom.theme', ${JSON.stringify(theme)})`);
    await b.reload(); await b.wait(`${c} .suggestion-try`, 20000);
    await b.click(`${c} .suggestion-try`); await b.wait(`${c} [data-slot=runs-as]`, 10000);
    await b.evaluate(`document.querySelector(${JSON.stringify(c)}).scrollIntoView({ block: "center" })`);
    for (const [width, height] of [[2300, 1200], [950, 900], [710, 900], [390, 844]]) {
      await b.viewport(width, height, width < 641); await b.settle();
      ok((await fits()) && (await text(`${c} [data-slot=runs-as]`)) === runsAs, `the choice of the task fits at ${width} px, ${theme}, with what both run on`);
      await w.shot(`trial-before-${width}-${theme}.png`);
    }
    await b.viewport(1440, 900, false); await b.settle();
  }
  await b.click(`${c} .trial-start`);

  // --------------------------------------------------------------------------------------------------- while it runs
  await b.until(`/Without the note: working · With the note: working/.test(document.querySelector(${JSON.stringify(`${c} [data-trial=runs]`)})?.innerText ?? "")`, "the card to say how the two stand", 30000);
  ok(await there(`${c} .suggestion-approve`) && await there(`${c} .suggestion-dismiss`) && !(await there(`${c} .suggestion-try`)), "the card stays, and can be decided");
  const trial = (await suggestions()).find((x) => x.id === s.id).trial;
  const tries = async (n) => (await get(`/api/projects/${pid}/tries/${n}`));
  const t = (await tries(trial.try)).attempts.map((a) => a.task);
  await pictures("runs", `${c} [data-trial=runs]`);
  await b.click(`${c} .trial-page`);
  await b.wait("#attempts-tried", 20000);
  const page = await text("#attempts");
  ok((await text("#attempts-tried [data-words=text] [data-slot=as-it-is]")) === EVIL && !(await there("#attempts-tried [data-words] :is(a, img, strong)")) && !(await b.evaluate("!!window.pwned")), "their page says what is tried, whole and as plain text", page.slice(0, 600));
  const heads = await b.evaluate("[...document.querySelectorAll('#attempts-cards [data-attempt] h2')].map((e) => e.innerText).join()");
  ok(heads === "Without the note,With the note" && !/Keep/.test(page) && (await text("#attempts-none")) === "Stop the trial" && await there("#attempts-back"), "the two are called what they are, and there is no Keep", heads);
  await b.wait("#attempts-cards [data-act=open]", 10000);
  await b.click("#attempts-cards [data-attempt='2'] [data-act=open]");
  await b.wait("#once-kept", 20000);
  const own = `${await text("#t-attempts")} ${await text("#composer")}`;
  ok(/Trial of a note: with the note\./.test(own) && /takes no messages/.test(own) && !(await there("#act-keep:not([hidden])")), "an attempt's own page says what it is and offers no Keep", own);
  for (const x of t) await w.go(x);
  for (const x of t) await idle(x);
  await waitFor(async () => (await tries(trial.try)).attempts.every((a) => a.check?.state === "passed"), "the checks of both");

  // ----------------------------------------------------------------------------------------------------- afterwards
  await b.goto(`${w.url}#attempts/${pid}/${trial.try}`);
  await b.until("/With the note: done/.test(document.querySelector('#attempts-stand')?.innerText ?? '')", "both to be done", 20000);
  ok(!/choose/.test(await text("#attempts-stand")), "nothing says that there is a choice", await text("#attempts-stand"));
  await pictures("page", "#attempts-cards [data-act=open]");
  await b.click("#attempts-back");
  await b.wait(`${c} [data-slot=facts]`, 20000);
  const row = (fact) => b.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${c} [data-fact=${fact}] td`)})].map((e) => e.innerText.trim())`);
  const facts = Object.fromEntries(await Promise.all(["ended", "check", "worked", "used", "changed"].map(async (f) => [f, await row(f)])));
  const unit = (x) => (/tokens/.test(x) ? "tokens" : /\$/.test(x) ? "dollars" : "none");
  ok(facts.ended.join() === "Done,Done" && facts.check.every((x) => /^Check passed/.test(x)) && facts.worked.every((x) => /\d+s/.test(x)) && facts.changed.every((x) => x === "1 file, 1 line added, 0 taken out") && unit(facts.used[0]) === unit(facts.used[1]) && unit(facts.used[0]) !== "none",
    "the card has the facts of both beside each other, in one unit", JSON.stringify(facts));
  const after = await text(`${c} [data-trial=over]`);
  const above = await b.evaluate(`document.querySelector(${JSON.stringify(`${c} [data-trial=over]`)}).getBoundingClientRect().bottom <= document.querySelector(${JSON.stringify(`${c} .suggestion-approve`)}).getBoundingClientRect().top`);
  const colours = await b.evaluate(`document.querySelectorAll(${JSON.stringify(`${c} [data-trial=over] [class*="wb-s-"]`)}).length`);
  ok(/Tried on Count the stock/.test(after) && /the ones on this card/.test(after) && /One try is one try: a second could come out another way\./.test(after) && above && colours === 0 && !/better|worse|score/i.test(after),
    "above its buttons, with the task and the words, and no word or colour that says which is better", after);
  await pictures("after", `${c} [data-slot=facts]`);

  // ------------------------------------------------------------------- the person's own words, stopped on their page
  await b.click(`${c} .suggestion-edit`);
  await b.type(`${c} .suggestion-text`, "Count twice, and say so.");
  await b.until(`/not the ones that were tried/.test(document.querySelector(${JSON.stringify(`${c} [data-trial=over]`)})?.innerText ?? "")`, "the card to say that its words differ now", 10000);
  ok((await text(`${c} [data-trial=over] [data-slot=as-it-is]`)) === EVIL, "and then it says which were tried");
  await b.type(`${c} .suggestion-text`, `${EVIL}  `);
  await b.until(`/the ones on this card/.test(document.querySelector(${JSON.stringify(`${c} [data-trial=over]`)})?.innerText ?? "")`, "the card to take the same words with spaces after them as the ones tried", 10000);
  await b.type(`${c} .suggestion-text`, "Count twice, and say so.");
  await b.click(`${c} .suggestion-try`);
  await b.wait(`${c} .trial-start`, 10000);
  await b.click(`${c} .trial-start`);
  await b.wait(`${c} [data-trial=runs]`, 30000);
  const again = (await suggestions()).find((x) => x.id === s.id).trial;
  ok(again.text === "Count twice, and say so." && again.try !== trial.try, "a second trial takes the place of the first, with the person's own words");
  await b.click(`${c} .trial-page`);
  await b.wait("#attempts-none", 20000);
  await b.click("#attempts-none");
  await w.answer("Stop the trial");
  await b.until("/The trial is over/.test(document.querySelector('#attempts-stand')?.innerText ?? '')", "the trial to be over", 20000);
  ok((await suggestions()).some((x) => x.id === s.id) && (await tries(again.try)).state === "none", "stopped on its page, the suggestion still waits");
  await b.click("#attempts-back");
  await b.wait(`${c} .suggestion-approve`, 20000);
  await b.click(`${c} .suggestion-approve`);
  await b.until(`!document.querySelector(${JSON.stringify(c)})`, "the card to go", 10000);
  const notes = (await get("/api/orgs/default/agents/ada/notes")).notes.map((n) => n.says);
  ok(notes.length === 1 && [EVIL, "Count twice, and say so."].includes(notes[0]), "and is approved as before", JSON.stringify(notes));

  // --------------------------------------------------------------------- what the page says after a choice between two
  const made = await post(`/api/projects/${pid}/tries`, { title: "The letter", prompt: "say hello", attempts: [{ kind: "claude" }, { kind: "claude" }] });
  await post(`/api/projects/${pid}/tries/${made.id}/start`);
  const [one, two] = made.attempts.map((a) => a.task);
  for (const x of [one, two]) await idle(x);
  await post(`/api/projects/${pid}/tries/${made.id}/keep`, { task: one });
  await waitFor(async () => (await get(`/api/tasks/${two}`)).task.state === "discarded", "the other to be discarded");
  await b.goto(`${w.url}#attempts/${pid}/${made.id}`);
  await b.until("/was kept/.test(document.querySelector('#attempts-stand')?.innerText ?? '')", "the choice to be said", 20000);
  ok(/^Attempt 1 was kept\. The other one was discarded, and can still be looked at\.(?! Attempt)/.test(await text("#attempts-stand")), "with one other, the page speaks of one", await text("#attempts-stand"));
  await post(`/api/tasks/${one}/discard`);
  await b.until("/Attempt 1 was discarded since\\./.test(document.querySelector('#attempts-stand')?.innerText ?? '')", "the page to say that the kept one was discarded since", 20000);
  ok(true, "and says when the kept one was discarded since");
} catch (e) { await w.done(e); }
await w.done();
