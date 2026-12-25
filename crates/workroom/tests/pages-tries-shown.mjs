// seconds: 30
// fits: crates/workroom/src/engine/attempts_row.rs crates/workroom/web-app/src/lib/attempts.ts crates/workroom/web-app/src/task/AttemptLine.tsx
// One task given to three agents, on the page: one row or card for all three in the side column, on the Overview, in Needs
// you, in the task list and on the board, with how they stand in words. It opens the page of the work, and from there each
// attempt's own, which has the others one press away. The question is answered and the row moves on; with nothing under way any more the
// page says that the person can choose. After the choice the kept one is a task like any other, and another says what
// became of it. A search says which attempt said a word. Then pictures at four widths, light and dark, where nothing runs
// off the side.
//   node pages-tries-shown.mjs WORKROOM [PICTURE-FOLDER]
import { drawn, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-tries-shown");
const { b, ok, get, post, fits } = w;
const pid = w.project.id;
// Text as a string literal of the code the browser runs, with nothing in it that could end a script or a line.
const literal = (text) => JSON.stringify(text).replace(/[<>\/\u2028\u2029]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const TITLE = "Write the letter to the neighbours about the garden";
const view = (id) => get(`/api/tasks/${id}`);
const rest = (id) => waitFor(async () => (await view(id)).task.state === "idle", `task ${id} to rest`);
const answer = async (id, colour) => {
  const [asked] = await waitFor(async () => { const { permissions } = await view(id); return permissions.length && permissions; }, `task ${id}'s question`);
  await post(`/api/permissions/${asked.id}/answer`, { decision: "allow", answers: { "Which colour?": colour } });
};
// Where a list has rows for these tasks: the place's address, and what one of its rows is.
const PLACES = {
  "the side column": ["overview", ".tnav[data-task]"], "the Overview's cards": ["overview", "#needs-cards .need[data-task]"], "the Overview's board": ["overview", ".bcard[data-task]"],
  "Needs you": ["needs", "#needs-list .need[data-task]"], "the task list": ["tasks", "#task-table tr[data-task]"], "the board": ["board", "[data-card]"],
};
const go = async (name) => { await b.evaluate(`location.hash = ${literal(name)}`); await b.wait(name.startsWith("task-") ? `#t-key[data-id="${name.slice(5)}"]` : drawn(name), 20000); await b.settle(); };
// The rows a place has for these attempts: the task of each, and its words.
const rows = (css, tasks) => b.evaluate(`[...document.querySelectorAll(${literal(css)})].map((e) => ({ task: Number(e.dataset.task ?? e.dataset.card), words: e.innerText.replace(/\\s+/g, ' ') })).filter((r) => ${literal(tasks)}.includes(r.task))`);
// Each of `places` has one row for them, that of `lead`, with these words.
async function oneRow(places, tasks, lead, words, what) {
  for (const place of places) {
    const [at, css] = PLACES[place];
    if ((await b.evaluate("location.hash")) !== `#${at}`) await go(at);
    let got;
    await waitFor(async () => { got = await rows(css, tasks); return got.length === 1 && got[0].task === lead && got[0].words.includes(words); }, place, 15000).catch(() => {});
    ok(got?.length === 1 && got[0].task === lead && got[0].words.includes(words) && got[0].words.includes(TITLE), `${place} has one row for the three: ${what}`, JSON.stringify(got));
  }
}
const links = () => b.evaluate("[...document.querySelectorAll('#t-attempts [data-attempt]')].map((e) => e.innerText.trim())");
const counts = () => b.evaluate(`[document.querySelector('#needs-count').textContent, Number(/^\\((\\d+)\\) /.exec(document.title)?.[1] ?? 0)].map(Number).join()`);

try {
  const made = await post(`/api/projects/${pid}/tries`, { title: TITLE, prompt: "ask Which colour?|Red|Blue\nwaitfor go\nwritenow letter.txt Dear all", mode: "accept-edits", attempts: [{ kind: "claude" }, { kind: "claude" }, { kind: "claude" }] });
  const t = made.attempts.map((a) => a.task);
  await post(`/api/projects/${pid}/tries/${made.id}/start`);
  await answer(t[0], "vermilion"); await answer(t[1], "turquoise");
  w.go(t[0]); await rest(t[0]);
  await waitFor(async () => (await view(t[2])).permissions.length, "the third to ask");

  // ------------------------------------------------------------------------------ one asks, one works, one is done
  await w.open("overview");
  const asks = "3 attempts: 1 asks you, 1 working, 1 done";
  await oneRow(["the side column", "the Overview's board", "the task list", "the board"], t, t[2], asks, "the one that asks, and how all stand");
  await go("needs");
  await b.wait(`#needs-list .need[data-task="${t[2]}"]`, 15000);
  const card = await rows(PLACES["Needs you"][1], t);
  ok(card.length === 1 && card[0].words.includes("Attempt 3 of 3") && /Which colour\?/.test(card[0].words) && (await counts()) === "1,1", "Needs you has its question once, with which attempt asks, and the counts say one", JSON.stringify([card, await counts()]));

  // One of them works, though the row is that of the one that asks: every place that says what runs says so.
  const runs = [await b.text("#needs-running-n"), await b.text("#needs-running"), await b.evaluate("document.title")];
  await go("overview");
  runs.push(await b.text("#running-n"), await b.text("#running"), await b.text("#overview-sum"));
  ok(runs[0] === "1" && runs[1].includes(TITLE) && /1 running/.test(runs[2]) && runs[3] === "1" && runs[4].includes(TITLE) && /· 1 running ·/.test(runs[5]),
    "Needs you, the Overview and the page's title say that one is running", JSON.stringify(runs));

  // The row opens the page of the work, where each attempt's own is one press away; from there the others are too.
  await go("tasks");
  await b.click(`#task-table tr[data-task="${t[2]}"]`);
  await b.wait(`#attempts-cards [data-task="${t[2]}"]`, 20000);
  ok((await b.evaluate("location.hash")) === `#attempts/${pid}/${made.id}` && await b.evaluate(`document.querySelector(${literal(`.tnav[data-task="${t[2]}"]`)}).classList.contains('open')`), "the row opens the page of the work, and is the open one there");
  await b.click(`#attempts-cards [data-task="${t[2]}"] [data-act="open"]`);
  await b.wait(`#t-key[data-id="${t[2]}"]`, 20000);
  await b.wait("#t-attempts [data-attempt]", 10000);
  ok(/Attempt 3 of 3/.test(await b.text("#t-attempts")) && (await links()).join() === "Attempt 1: done,Attempt 2: working", "opened, the attempt that asks says which it is, and names the others by number and state", await b.text("#t-attempts"));
  ok(await b.evaluate(`document.querySelector(${literal(`.tnav[data-task="${t[2]}"]`)}).classList.contains('open')`), "and the row in the side column is the open one");
  await w.shot("tries-asks.png");
  await b.click("#t-attempts [data-attempt='1']");
  await b.wait(`#t-key[data-id="${t[0]}"]`, 20000);
  await b.until("/Attempt 1 of 3/.test(document.querySelector('#t-attempts')?.innerText ?? '')", "the first attempt's own line", 10000);
  ok(await b.evaluate(`document.querySelector(${literal(`.tnav[data-task="${t[2]}"]`)}).classList.contains('open') && document.querySelector('#act-merge').hidden`),
    "one press leads to another attempt, whose row stays the open one, and which is not finished before the choice");

  // ---------------------------------------------------------------------------- answered, it moves on by itself
  await answer(t[2], "chartreuse");
  await oneRow(["the side column", "the Overview's board", "the task list", "the board"], t, t[1], "3 attempts: 2 working, 1 done", "answered, the first at work");
  ok((await counts()) === "0,0", "and nothing needs the person", await counts());
  w.go(t[1]); await rest(t[1]);
  await post(`/api/tasks/${t[2]}/stop`);
  await oneRow(["the side column", "the Overview's cards", "the Overview's board", "Needs you", "the task list", "the board"], t, t[0], "3 attempts: 2 done, 1 stopped", "the first that is done");
  await go("needs");
  const choice = await b.text(`#needs-list .need[data-task="${t[0]}"]`);
  ok(choice.match(/you can choose now/gi)?.length === 1 && (await counts()) === "1,1", "with nothing under way, Needs you says once that the person can choose now, and it counts once", JSON.stringify([choice, await counts()]));

  // -------------------------------------------------------------------------------------- a search, and pictures
  await b.type("#jump", "chartreuse");
  await b.until("document.querySelector('#jump-menu [data-found]')?.dataset.found === 'found'", "the conversations to be searched", 10000);
  const hits = await b.evaluate("[...document.querySelectorAll('#jump-menu [data-said]')].map((e) => e.innerText)");
  ok(hits.length > 0 && hits.every((h) => h.includes("(attempt 3 of 3)")), "a word only the third said is found, and the place says which attempt", JSON.stringify(hits));
  await b.type("#jump", "");
  await b.key("Escape");
  for (const theme of ["light", "dark"]) {
    await b.evaluate(`localStorage.setItem('workroom.theme', ${literal(theme)})`);
    await b.reload();
    for (const [width, height] of [[2300, 1200], [950, 900], [710, 900], [390, 844]]) {
      await b.viewport(width, height, width < 641);
      for (const at of ["overview", "needs", "tasks", "board", `task-${t[0]}`]) {
        await go(at);
        await b.wait(at.startsWith("task-") ? "#t-attempts" : at === "board" ? "[data-card]" : `[data-task="${t[0]}"]`, 20000);
        await b.settle();
        // Each line of an attempts' words stands inside what it is in.
        const out = await b.evaluate(`[...document.querySelectorAll('[data-attempts], #t-attempts, #t-attempts > *, .need, .bcard')].filter((e) => e.offsetParent && e.scrollWidth > e.clientWidth + 1 && getComputedStyle(e).display !== 'inline').map((e) => e.className)`);
        ok((await fits()) && !out.length, `${width} px ${theme}, ${at.replace(/-.*/, "")}: nothing runs off the side`, JSON.stringify(out));
        await w.shot(`tries-${at.replace(/-.*/, "")}-${width}-${theme}.png`);
      }
    }
  }
  await b.viewport();

  // ------------------------------------------------------------------------------------------------ one is kept
  await post(`/api/projects/${pid}/tries/${made.id}/keep`, { task: t[1] });
  await waitFor(async () => (await view(t[0])).task.state === "discarded" && (await view(t[2])).task.state === "discarded", "the others to be discarded");
  await go("tasks");
  await b.until(`!!document.querySelector(${literal(`#task-table tr[data-task="${t[1]}"]`)})`, "the kept one's row", 15000);
  const kept = await rows(PLACES["the task list"][1], t);
  ok(kept.length === 1 && kept[0].task === t[1] && !/attempt/i.test(kept[0].words), "the kept one is a task like any other", JSON.stringify(kept));
  await go("board");
  const said = await rows("[data-card]", t);
  const of = (id) => said.find((r) => r.task === id)?.words ?? "";
  ok([t[0], t[2]].every((id) => of(id).includes(`Attempt 2 was kept, task ${t[1]}`)) && !/attempt/i.test(of(t[1])), "the board shows the others with the discarded ones, each with which was kept", JSON.stringify(said));
  await go(`task-${t[0]}`);
  await b.click("#t-attempts [data-task]");
  await b.wait(`#t-key[data-id="${t[1]}"]`, 20000);
  ok(await b.evaluate("!document.querySelector('#t-attempts') && !document.querySelector('#act-merge').hidden"), "a discarded one leads to the kept one, which can be finished");
} catch (e) { await w.done(e); }
await w.done();
