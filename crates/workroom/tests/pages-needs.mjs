// seconds: 16
// What waits on the person, as the Overview and Needs you show it: a card says what the agent said in plain words, with
// no Markdown marks and no count of bytes; a task the person archives leaves both lists and their counts, as they have
// put it away, and comes back when its agent asks for something or a turn of it ends after that.
//   node pages-needs.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-needs");
const { b, ok, get, post } = w;
const pid = w.project.id;
const start = async (title, prompt) => {
  const { id } = await post("/api/tasks", { project_id: pid, title, prompt });
  await post(`/api/tasks/${id}/start`);
  return id;
};
const ended = (id) => waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length > 0; }, `task ${id}'s turn to end`);
// The task's own card: the card of a task it proposed names it too, and is there while its turn still runs.
const card = (id, list = "#needs-cards") => `${list} .need[data-task="${id}"]:not([data-proposal])`;
const shows = (sel) => b.evaluate(`!!document.querySelector(${JSON.stringify(sel)})`);
const counts = () => b.evaluate(`[document.querySelector('#needs-n').textContent, document.querySelector('#needs-count').textContent, /(\\d+) needs? you/.exec(document.querySelector('#overview-sum').textContent)?.[1]].join(" ")`);

try {
  // It wrote a file, so what to do with that is the person's move; the others here only answer.
  const long = await start("Usage numbers", "writenow usage.txt 1\nmd The work is finished and `committed`, but **press \"Update from main\" before you press Finish.** Finish would stop right now, because `main` has changed since this task started. "
    + "A trial merge in a throwaway copy hit conflicts in two files, and both of them are files that a build writes again from the sources, so nothing is lost.");
  const old = await start("An old test run", "md ## Results\\n\\nBoth passed.");
  await ended(long); await ended(old);

  await w.open("overview");
  await b.wait(card(long), 20000); await b.wait(card(old), 20000);
  const said = await b.text(`${card(long)} .what`);
  ok(/^The work is finished and committed, but press "Update from main" before you press Finish\. Finish would stop right now, because main has changed/.test(said) && !/[*`]/.test(said),
    "a card says what the agent said in plain words, with no Markdown marks", said);
  ok(/\w…$/.test(said) && !/bytes/.test(said), "a long one ends at a word with …, and counts no bytes", said);
  ok((await b.text(`${card(old)} .what`)) === "Both passed.", "a heading is passed over for the line that says something", await b.text(`${card(old)} .what`));
  ok((await counts()) === "2 2 2", "the list, the side column and the line under the title count the same", await counts());
  await w.shot("needs-plain.png");

  // -------------------------------------------------------------------------------------------------- put away
  const bell = async (id) => (await get("/api/notices")).notices.filter((n) => n.task_id === id && !n.read).length;
  // The bell tells of a turn's end once all that follows it (the check, a waiting message) has run: after the task is idle.
  const rings = (id) => waitFor(async () => (await bell(id)) > 0, `the bell to tell of task ${id}`, 20000).catch(() => {});
  await rings(old); await rings(long);
  ok((await bell(old)) === 1, "the bell has the task's unread notice", String(await bell(old)));
  await b.click(`#projects .tarchive[data-task='${old}']`);
  await b.until(`!document.querySelector(${JSON.stringify(card(old))})`, "the archived task to leave the Overview", 10000).catch(() => {});
  ok(!(await shows(card(old))) && await shows(card(long)), "a task the person archives leaves Needs you on the Overview, and the others stay");
  await b.until("document.querySelector('#needs-count').textContent === '1'", "the count to follow", 5000).catch(() => {});
  ok((await counts()) === "1 1 1", "and every count of what waits drops with it", await counts());
  ok((await bell(old)) === 0 && (await bell(long)) === 1, "its notice is read, and the other task's is not", `${await bell(old)} ${await bell(long)}`);
  await w.open("needs");
  await b.wait(card(long, "#needs-list"), 10000);
  ok(!(await shows(card(old, "#needs-list"))), "the Needs you page leaves it out too");
  await b.goto(`${w.url}#task-${old}`); await b.wait("#task:not([hidden])", 20000);
  await b.until(`document.querySelector('#t-key')?.dataset.id === '${old}' && !!document.querySelector('#t-state')`, "the archived task's page", 10000);
  ok((await b.text("#t-state")) === "at rest" && !/ready|your turn/i.test(await b.text("#d-now .d-label + b")), "nor does its own page say that it is ready for the person", await b.text("#d-now"));
  await w.open("needs");
  await b.wait(card(long, "#needs-list"), 10000);

  // ------------------------------------------------------------------- what comes after the archive shows again
  const asks = await start("Asks after it is archived", "waitfor go\nwrite a.txt hello");
  const ends = await start("Ends after it is archived", "waitfor go\nsay slept");
  for (const id of [asks, ends]) await post(`/api/tasks/${id}/archive`, {});
  // Workroom tells before from after by whole seconds: what ends in the second of the archive counts as before it.
  const put = Math.max(...(await get("/api/state")).tasks.filter((t) => [asks, ends].includes(t.id)).map((t) => t.archived_ts));
  await waitFor(async () => Math.floor(Date.now() / 1000) > put, "the second of the archive to pass");
  for (const id of [asks, ends]) await w.go(id);
  await b.wait(`${card(asks, "#needs-list")} .need-allow`, 20000).catch(() => {});
  ok(await shows(`${card(asks, "#needs-list")} .need-allow`), "an archived task whose agent asks for something shows, with its Allow");
  await ended(ends);
  await b.wait(card(ends, "#needs-list"), 10000).catch(() => {});
  ok(await shows(card(ends, "#needs-list")), "and so does one whose turn ended after it was archived");
  ok((await get("/api/state")).tasks.filter((t) => [asks, ends].includes(t.id)).every((t) => t.archived_ts > 0), "both are still archived");
  await rings(ends);
  ok((await bell(ends)) === 1, "the bell tells of the turn that ended after the archive", String(await bell(ends)));

  // ------------------------------------------------------------------- the page at every width, and long text
  // Tool calls to Workroom's own server go ahead by themselves; a long command and a short one ask.
  const command = `touch ${Array.from({ length: 60 }, (_, i) => `part-${i}`).join(" ")} the-very-end`;
  const longAsk = await start("A long command", `bash ${command}`);
  const shortAsk = await start("A short command", "bash cargo test");
  const code = `cargo test ${"--one-more-flag ".repeat(20)}`.trim();
  const prompt = `Do **this** first.\n\n## The steps\n\n1. one\n2. two\n3. three\n\n\`\`\`sh\n${code}\n\`\`\`\n\n| a | b |\n|---|---|\n| ${"wide".repeat(30)} | ${"cell".repeat(30)} |\n\nThe last line.`;
  const from = await start("Where ideas come from", [{ title: "A long idea", prompt }, { title: "A short idea", prompt: "Write a note." }].map((p) => `wr propose_task ${JSON.stringify(p)}`).join("\n"));
  await waitFor(async () => (await get("/api/state")).proposals.length === 2, "the proposals");
  await ended(from);
  const proposals = (await get("/api/state")).proposals;
  const idea = (title) => `#needs-list .proposal[data-proposal="${proposals.find((p) => p.title === title).id}"]`;
  await w.open("needs");
  for (const sel of [`${card(longAsk, "#needs-list")} .need-allow`, `${card(shortAsk, "#needs-list")} .need-allow`, idea("A long idea"), card(from, "#needs-list")]) await b.wait(sel, 20000);

  // What the page shows: each card with its place and buttons, what runs past the page's side, and what scrolls.
  const look = () => b.evaluate(`(() => {
    const main = document.querySelector("#main"), view = document.querySelector("#view-needs"), edge = main.getBoundingClientRect().left + main.clientWidth;
    const cards = [...view.querySelectorAll(".need")];
    const box = (e) => { const r = e.getBoundingClientRect(); return { left: Math.round(r.left), right: Math.round(r.right), top: Math.round(r.top) }; };
    const name = (c) => (c.dataset.proposal ? "p" + c.dataset.proposal : "t" + c.dataset.task);
    return {
      edge, boxes: cards.map(box), fits: main.scrollWidth <= main.clientWidth,
      cards: cards.map((c) => name(c) + ": " + [...c.querySelectorAll(".need-actions button")].map((x) => x.innerText.trim()).join(", ")).join(" | "),
      groups: [...view.querySelectorAll("[data-group]")].map((g) => g.dataset.group + " " + g.querySelector(".need-group-n").innerText + "/" + g.querySelectorAll(".need").length).join(", "),
      over: [...view.querySelectorAll("*")].filter((e) => e.getClientRects().length && e.getBoundingClientRect().right > edge + 1 && !e.closest("[aria-hidden=true]")).length,
      running: box(view.querySelector("aside")),
      scrolls: cards.flatMap((c) => [c, ...c.querySelectorAll("*")]).filter((e) => { const s = getComputedStyle(e); return !e.matches("input")
        && ((/auto|scroll|hidden/.test(s.overflowY) && e.scrollHeight > e.clientHeight + 1 && !e.closest("[data-slot=select-trigger]")) || (/auto|scroll/.test(s.overflowX) && e.scrollWidth > e.clientWidth + 1)); }).map((e) => e.className),
      ages: cards.every((c) => /ago$/.test(c.querySelector(".age")?.innerText ?? "")),
    };
  })()`);
  const lefts = (l) => new Set(l.boxes.map((x) => x.left)).size;
  await b.viewport(2300, 1300, false);
  const wide = await look();
  ok(wide.groups === "answer 3/3, turn 1/1, suggested 2/2, read 2/2", "the cards are in four groups, in order, each with its count", wide.groups);
  ok(await shows(`#needs-list [data-group="turn"] .need[data-task="${long}"]`), "the one whose agent changed a file is what waits for the person's next move");
  ok(lefts(wide) >= 3 && wide.running.left > Math.max(...wide.boxes.map((x) => x.right)) && wide.edge - wide.running.right < 60 && wide.running.left - Math.max(...wide.boxes.map((x) => x.right)) < 60,
    "at 2300 px the cards fill the page in columns, with Running now at the right", JSON.stringify(wide));
  await w.shot("needs-2300.png");
  for (const width of [950, 390]) {
    await b.viewport(width, 900, width < 641);
    const at = await look();
    ok(at.fits && at.over === 0, `at ${width} px nothing runs off the side`, JSON.stringify(at));
    ok(at.cards === wide.cards && at.groups === wide.groups && at.ages, `at ${width} px the same cards and buttons are there, each with how long ago`, `${at.cards} <> ${wide.cards}`);
    ok(at.running.top > Math.max(...at.boxes.map((x) => x.top)), `at ${width} px Running now is under the groups`, JSON.stringify(at.running));
    ok(at.scrolls.length === 0, `at ${width} px nothing inside a card scrolls`, JSON.stringify(at.scrolls));
    await w.shot(`needs-${width}.png`);
  }

  // Long text is folded and says so; Show all shows the rest, here at 390 px, and Show less folds it again.
  // The bottom of the text and of the box that shows it: the text is cut when it goes further down.
  const cutBy = (sel) => b.evaluate(`(() => { const words = document.querySelector(${JSON.stringify(sel)}).parentElement, box = words.parentElement; return Math.round(words.getBoundingClientRect().bottom - box.getBoundingClientRect().bottom); })()`);
  for (const [what, at, words, end] of [["a long command", card(longAsk, "#needs-list"), "[data-slot=exactly]", /the-very-end$/], ["a long proposal", idea("A long idea"), ".md", /The last line\.$/]]) {
    ok((await b.text(`${at} .need-more`)) === "Show all" && (await cutBy(`${at} ${words}`)) > 20, `${what} shows its first lines, with Show all`, String(await cutBy(`${at} ${words}`)));
    await b.click(`${at} .need-more`);
    ok((await b.text(`${at} .need-more`)) === "Show less" && (await cutBy(`${at} ${words}`)) <= 0 && end.test((await b.text(`${at} ${words}`)).trim()), `Show all shows the rest of ${what}`, await b.text(at));
    const opened = await look();
    ok(opened.scrolls.length === 0 && opened.over === 0, `with all of ${what} shown, nothing scrolls or runs off the side`, JSON.stringify(opened.scrolls));
    await b.click(`${at} .need-more`);
    ok((await cutBy(`${at} ${words}`)) > 20, `Show less folds ${what} again`);
  }
  ok(!(await shows(`${card(shortAsk, "#needs-list")} .need-more`)) && !(await shows(`${idea("A short idea")} .need-more`)), "short text has no Show all");
  ok(await b.evaluate(`document.querySelector(${JSON.stringify(`${idea("A long idea")} .md strong`)})?.innerText === "this"`), "a proposal's text is drawn as Markdown");
  const drawn = await b.evaluate(`(() => { const c = document.querySelector(${JSON.stringify(idea("A long idea"))}), s = (q) => getComputedStyle(c.querySelector(q));
    return { heading: s(".md h2").color, words: s(".md p").color, title: s("h3").color, code: s(".md-pre").overflowX, table: s(".md-table").overflowX }; })()`);
  ok(drawn.heading === drawn.title && drawn.heading !== drawn.words, "a heading in a proposal is as dark as the card's title, not grey as its text", JSON.stringify(drawn));
  ok(drawn.code === "visible" && drawn.table === "visible", "code and tables in a proposal have no scroll box of their own", JSON.stringify(drawn));
  ok(/^in\s/.test(await b.text(`${idea("A long idea")} .proposal-in`)), "the project menu of a proposal says it is where the task starts", await b.text(`${idea("A long idea")} .proposal-in`));

  // Filled means a decision: Allow and Start are, and Open on a card whose agent only replied is not.
  const fill = (sel) => b.evaluate(`getComputedStyle(document.querySelector(${JSON.stringify(sel)})).backgroundColor`);
  const [allow, begin, reply] = [await fill(`${card(shortAsk, "#needs-list")} .need-allow`), await fill(`${idea("A long idea")} .proposal-start`), await fill(`${card(from, "#needs-list")} .need-open`)];
  ok(allow === begin && reply !== allow, "Allow and Start are filled, and Open on a card whose agent only replied is not", JSON.stringify([allow, begin, reply]));

  // The name of the task a proposal came from opens that task.
  await b.click(`${idea("A short idea")} a.proposal-open`);
  await b.until(`location.hash === "#task-${from}"`, "the task it came from to open", 10000);
  ok(true, "the task's name on a proposal opens that task");
  // The same card on a plain wide window, one wait alone: it does not stretch past 48rem.
  for (const p of proposals.slice(1)) await post(`/api/proposals/${p.id}/dismiss`);
  await w.open("needs"); await b.viewport(2300, 1300, false);
  await b.until(`document.querySelectorAll("#needs-list .proposal").length === 1`, "one proposal to be left", 10000);
  const alone = await b.evaluate(`document.querySelector("#needs-list .proposal").getBoundingClientRect().width`);
  ok(alone <= 768.5, "a group's only card is at most 48rem wide", String(alone));
} catch (e) { await w.done(e); }
await w.done();
