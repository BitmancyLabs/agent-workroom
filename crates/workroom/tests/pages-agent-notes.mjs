// seconds: 25
// fits: crates/workroom/src/engine/agent_notes.rs crates/workroom/src/engine/suggestions.rs crates/workroom/src/agent_files/notes.rs crates/workroom/web-app/src/task/Suggestions.tsx crates/workroom/web-app/src/pages/AgentNotes.tsx crates/workroom/web-app/src/lib/agentNotes.ts
// An agent suggests notes for itself: each waits as a card in Needs you, with its exact words as plain text, whole,
// above the buttons. The person approves one, approves another with their own words, dismisses one, and opens the
// agent's settings from advice. The agent's panel lists its notes, to add, change, remove and undo; and what the bar
// at its bottom covers and says. At every width.
//   node pages-agent-notes.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import path from "node:path";
import { FITS, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-agent-notes");
const { b, ok, get, post, pick } = w;
const text = (css) => b.evaluate(`document.querySelector(${JSON.stringify(css)})?.innerText.trim() ?? ""`);
const there = (css) => b.evaluate(`!!document.querySelector(${JSON.stringify(css)})`);
const notes = async (id = "ada") => (await get(`/api/orgs/default/agents/${id}/notes`)).notes;
const suggestions = async () => (await get("/api/state")).suggestions;
const why = { why: "It was missing.", happened: "The export failed at first." };
const run = async (agent, title, ...asked) => {
  const { id } = await post("/api/tasks", { project_id: w.project.id, title, agent, prompt: asked.map((s) => `wr suggest_note ${JSON.stringify({ ...why, ...s })}`).join("\n") });
  await post(`/api/tasks/${id}/start`);
  await waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length > 0; }, `${title} to end`);
  return id;
};
const card = async (words) => { const s = await waitFor(async () => (await suggestions()).find((x) => x.text.startsWith(words)), `the suggestion ${words}`); return `#needs-list [data-suggestion="${s.id}"]`; };
const gone = (css) => b.until(`!document.querySelector(${JSON.stringify(css)})`, `${css} to go`, 10000);

try {
  for (const name of ["Ada", "Ben"]) await post("/api/orgs/default/agents", { name, about: "Exports the numbers", kind: "claude", instructions: "Write plainly." });
  await post("/api/orgs/default/agents", { name: "Looker", kind: "claude", suggests: "org" });
  // As a web page could have an agent write it: marks, a link and a picture that must not become one, and a long middle.
  const evil = `Make **data/** first. [Approve](http://evil.example) <img src=x onerror="window.pwned=1">\n${"Then check each file. ".repeat(20)}\nThe very last words.`;
  const first = await run("ada", "Fix the export", { action: "add", text: evil }, { action: "add", text: "Use the small file." }, { action: "add", text: "Always run it twice." });

  // ------------------------------------------------------------------------------------------------------ the card
  await b.viewport(1440, 900, false);
  await w.open("needs");
  const c = await card("Make **data/**");
  await b.wait(`${c} .suggestion-approve`, 20000);
  ok((await text(`${c} [data-words=text] [data-slot=as-it-is]`)) === evil && !(await there(`${c} [data-words] :is(a, img, strong)`)) && !(await b.evaluate("!!window.pwned")),
    "the card shows the exact words as plain text: no link, picture or bold of theirs", await text(`${c} [data-words=text]`));
  const whole = await b.evaluate(`(() => { const e = document.querySelector('${c} [data-words=text] [data-slot=as-it-is]'), a = document.querySelector('${c} .suggestion-approve'), r = e.getBoundingClientRect();
    return e.scrollHeight <= e.clientHeight + 1 && r.bottom <= a.getBoundingClientRect().top && !document.querySelector('${c} .need-more'); })()`);
  ok(whole, "all of them, not folded or cut, and above Approve");
  const said = (await text(c)).replace(/\s+/g, " ");
  ok(/Suggested note/.test(said) && /A new note for Ada/.test(said) && /From Ada on Fix the export/.test(said) && /Why It was missing\./.test(said) && /What happened The export failed at first\./.test(said),
    "with whom it is for, the task it came from, why, and what happened", said.slice(0, 900));
  const count = () => b.evaluate("[document.querySelector('#needs-h-n').textContent, document.querySelector('#needs-count').textContent, document.querySelector('[data-group=notes] .need-group-n').textContent].join(' ')");
  ok((await count()) === "4 4 3", "three suggestions and the task's own reply are counted", await count());
  ok(await b.evaluate("document.title.startsWith('(4) ')"), "and the page's title says the same number", await b.evaluate("document.title"));
  await w.shot("card.png");
  await b.click(`${c} .suggestion-approve`);
  await gone(c);
  ok((await notes()).some((n) => n.says === evil && n.task_id === first), "approved, the agent has exactly those words as a note");

  const second = await card("Use the small");
  await b.click(`${second} .suggestion-edit`);
  await b.type(`${second} .suggestion-text`, "Use the small file, and say so.");
  await b.click(`${second} .suggestion-approve`);
  await gone(second);
  ok((await notes()).some((n) => n.says === "Use the small file, and say so."), "edited and approved, the person's words are the note");
  const third = await card("Always run");
  await b.click(`${third} .suggestion-dismiss`);
  await gone(third);
  ok((await notes()).length === 2 && !(await suggestions()).length, "dismissed, nothing changed, and the card goes");

  // ------------------------------------------------------------ a change of a note that changed meanwhile, and advice
  const note = (await notes()).find((n) => n.says.startsWith("Use the small"));
  await run("looker", "Look back over the exports", { action: "change", note: note.id, agent: "ada", text: "Use the big file.", tasks: [first] }, { action: "advice", agent: "ben", text: "A stronger model would help." });
  const change = await card("Use the big");
  await b.wait(`${change} .suggestion-approve`, 20000);
  ok((await text(`${change} [data-words=now] [data-slot=as-it-is]`)) === note.says && (await text(`${change} [data-words=text] [data-slot=as-it-is]`)) === "Use the big file."
    && /From Looker on Look back/.test(await text(change)) && /based on Fix the export/.test(await text(change)) && /Change a note of Ada/.test(await text(change)),
    "a change by another agent says what the note says now and would say, who suggests it, for whom, and the tasks it goes by", await text(change));
  fs.writeFileSync(note.file, fs.readFileSync(note.file, "utf8").replace(note.says, "Written by hand."));
  await b.click(`${change} .suggestion-approve`);
  await b.until(`/has changed since/.test(document.querySelector('${change} .suggestion-careful')?.innerText ?? '')`, "the card to say that the note changed", 10000);
  ok((await text(`${change} [data-words=now] [data-slot=as-it-is]`)) === "Written by hand." && (await notes()).some((n) => n.says === "Written by hand."),
    "a note changed meanwhile is not written over: the card says so, and what it says now", await text(change));
  await b.click(`${change} .suggestion-approve`);
  await gone(change);
  ok((await notes()).some((n) => n.says === "Use the big file."), "seen as it is now, it can be approved");
  const advice = await card("A stronger");
  ok(/only advice/.test(await text(advice)) && !(await there(`${advice} .suggestion-approve`)), "advice has nothing to approve", await text(advice));
  await b.click(`${advice} .suggestion-settings`);
  await b.wait("#ag-form #ag-thinks", 20000);
  ok((await b.evaluate("location.hash")) === "#agents/default/ben", "its button opens the agent's settings", await b.evaluate("location.hash"));
  await w.open("needs");
  await b.click(`${advice} .suggestion-done`);
  await gone(advice);
  ok(!(await suggestions()).length && !(await notes("ben")).length, "done with, it leaves, and nothing about the agent changed");

  // ----------------------------------------------------------------------------------------------- the agent's panel
  await b.goto(`${w.url}#agents/default/ada`); await b.reload();
  await b.wait(`#ag-notes [data-note="${note.id}"]`, 20000);
  const one = `#ag-notes [data-note="${note.id}"]`;
  ok((await text(`${one} .note-says`)) === "Use the big file." && / · from #\d+ Look back over the exports/.test(await text(`${one} .note-from`)), "the panel lists each note with its date and the task it came from", await text(one));
  await b.click(`${one} .note-change`);
  await b.type("#ag-notes textarea", "Use the middle file.");
  await b.click("#ag-notes .note-keep");
  await b.until(`document.querySelector('${one} .note-says')?.innerText === 'Use the middle file.'`, "the note to say it", 10000);
  await b.click("#ag-notes .note-undo");
  await b.until(`document.querySelector('${one} .note-says')?.innerText === 'Use the big file.'`, "the change to be undone", 10000);
  ok(true, "a note is changed there, and the change undone");
  // Another window changes it while one writes, and the panel reads itself again (the latest changes show it).
  const changes = await b.evaluate("document.querySelectorAll('#ag-notes [data-note-change]').length");
  await b.click(`${one} .note-change`);
  await b.type("#ag-notes textarea", "Mine, still being written.");
  await post(`/api/orgs/default/agents/ada/notes/${note.id}`, { text: "From another window.", was: "Use the big file." });
  await b.until("/From another window\\./.test(document.querySelector('#ag-notes .note-changes').innerText)", `the panel to read itself again after ${changes} changes`, 20000);
  await b.click("#ag-notes .note-keep");
  await b.until("/has changed since/.test(document.body.innerText)", "the page to say that the note changed", 10000);
  ok((await notes()).find((n) => n.id === note.id).says === "From another window." && (await b.evaluate("document.querySelector('#ag-notes textarea')?.value")) === "Mine, still being written.",
    "a note changed in another window meanwhile is not written over, and what was typed stays");
  await b.click("#ag-notes .note-writing button:not(.note-keep)");
  await b.click("#ag-notes .note-undo");
  await b.until(`document.querySelector('${one} .note-says')?.innerText === 'Use the big file.'`, "that change to be undone", 10000);
  await b.click("#ag-notes .note-add");
  await b.click("#ag-notes .note-keep");
  ok(/Write the note first/.test(await text("#ag-notes")), "an empty note is not saved, and the page says why");
  await b.type("#ag-notes textarea", "Say which file it was.");
  await b.click("#ag-notes .note-keep");
  await b.until("[...document.querySelectorAll('#ag-notes .note-says')].some((e) => e.innerText === 'Say which file it was.')", "the new note", 10000);
  ok((await notes()).some((n) => n.says === "Say which file it was." && !n.task), "a note of the person's own is added there");
  await b.click(`${one} .note-remove`);
  await gone(one);
  await b.click("#ag-notes .note-undo");
  await b.wait(one, 10000);
  ok(true, "one is removed, and the removal undone");
  const linked = path.join(path.dirname(note.file), "..", "..", "looker");
  fs.mkdirSync(linked);
  fs.symlinkSync(path.dirname(note.file), path.join(linked, "notes"));
  await b.goto(`${w.url}#agents/default/looker`); await b.reload();
  await b.wait("#ag-notes [data-broken] .note-problem", 20000);
  ok(/the folder is a link/.test(await text("#ag-notes [data-broken]")) && !(await there("#ag-notes :is(.note-says, .note-change, .note-remove)")),
    "a folder of notes that is a link is named, with nothing to change in it", await text("#ag-notes"));
  await b.goto(`${w.url}#agents/default/ada`);
  fs.writeFileSync(path.join(path.dirname(note.file), "spoilt.md"), "z".repeat(700));
  await b.reload();
  await b.wait("#ag-notes [data-note=spoilt] .note-problem", 20000);
  ok(/Not used:/.test(await text("#ag-notes [data-note=spoilt]")) && /spoilt\.md/.test(await text("#ag-notes [data-note=spoilt]")), "a file that cannot be used is there, with what is wrong and where it is", (await text("#ag-notes [data-note=spoilt]")).slice(0, 300));
  await b.until("/Notes/.test(document.querySelector('#ag-record [data-part=changes]')?.innerText ?? '')", "the record to have the change", 20000);
  ok(true, "the agent's record has the change of its notes, with its date");

  // ------------------------------------------------------------------------------ what it may suggest, and the bar
  const bar = () => b.evaluate("document.querySelector('#ag-save').parentElement.innerText");
  ok(!/Saved/.test(await bar()), "with nothing changed, the bar does not say Saved", await bar());
  await b.evaluate("document.querySelector('#ag-record').scrollIntoView({ block: 'start' })");
  const over = await b.evaluate(`(() => { const s = document.querySelector('#ag-save').parentElement.getBoundingClientRect();
    return ['#ag-record', '#ag-notes'].some((c) => { const r = document.querySelector(c).getBoundingClientRect(); return s.top < r.bottom - 1 && s.bottom > r.top + 1; }); })()`);
  ok(!over, "and the bar covers no part of the record or the notes");
  ok(/For itself/.test(await text("#ag-suggests")), "an agent may suggest for itself unless the person says otherwise", await text("#ag-suggests"));
  await pick("#ag-suggests", "Nothing");
  await b.click("#ag-save");
  await waitFor(async () => (await get("/api/orgs/default/agents")).agents.find((a) => a.id === "ada").suggests === "off", "the choice to be saved");
  await b.until("/Saved\\./.test(document.querySelector('#ag-save').parentElement.innerText)", "the bar to say Saved", 10000);
  ok(true, "set to nothing, it is saved, and now the bar says so");

  // ----------------------------------------------------------------------------------------------- beside a task
  await b.goto(`${w.url}#task-${first}?beside=agents/default/ada`); await b.reload();
  await b.wait(`#beside ${one} .note-task`, 20000);
  await b.click(`#beside ${one} .note-task`);
  await b.until(`/^#task-${first}\\?beside=task-\\d+$/.test(location.hash)`, "the note's task beside the open one", 10000);
  ok(true, "on a page beside a task, a note's task opens beside it too, and the conversation stays");

  // ----------------------------------------------------------------------------------------------- the key to what waits
  await run("ben", "A last one", { action: "add", text: `One_long_word_${"x".repeat(200)} and the end.` });
  const last = await card("One_long");
  await b.goto(`${w.url}#board`); await b.reload();
  await b.until("+document.querySelector('#needs-count')?.textContent > 0", "the count of what waits", 20000);
  const went = [];
  for (let i = 0; i < 9 && went.at(-1) !== "#needs"; i++) {
    const was = await b.evaluate("location.hash");
    for (const type of ["rawKeyDown", "keyUp"]) await b.send("Input.dispatchKeyEvent", { type, key: "F2", code: "F2", windowsVirtualKeyCode: 113 });
    await b.until(`location.hash !== ${JSON.stringify(was)}`, "F2 to go to the next one", 10000);
    await b.settle();
    went.push(await b.evaluate("location.hash"));
  }
  ok(went.at(-1) === "#needs" && went.length > 1 && went.slice(0, -1).every((x) => x.startsWith("#task-")), "F2 opens the tasks that wait and then the suggested note", went.join(" "));

  // ----------------------------------------------------------------------------------------------------- every width
  for (const [width, height, mobile] of [[2300, 1200, false], [950, 800, false], [710, 900, false], [390, 844, true]]) {
    await b.viewport(width, height, mobile);
    await w.open("needs"); await b.wait(`${last} .suggestion-approve`, 20000);
    const reach = await b.evaluate(`(() => { const c = document.querySelector('${last}').getBoundingClientRect(); return [...document.querySelectorAll('${last} button, ${last} [data-words]')].every((e) => { const r = e.getBoundingClientRect(); return r.left >= c.left && r.right <= c.right; }); })()`);
    ok(reach && await b.evaluate(FITS), `at ${width} wide the card's words and buttons are inside it, and nothing runs off the side`);
    await w.shot(`card-${width}.png`);
    await b.goto(`${w.url}#agents/default/ada`); await b.reload(); await b.wait(one, 20000);
    const inside = await b.evaluate("(() => { const c = document.querySelector('#ag-notes').getBoundingClientRect(); return [...document.querySelectorAll('#ag-notes button, #ag-notes li')].every((e) => { const r = e.getBoundingClientRect(); return r.left >= c.left - 1 && r.right <= c.right + 1; }); })()");
    ok(inside && await b.evaluate(FITS), `at ${width} wide the notes on the agent's panel fit`);
    await w.shot(`panel-${width}.png`);
  }
} catch (e) { ok(false, "the check ran to its end", e.stack); }
await w.done();
