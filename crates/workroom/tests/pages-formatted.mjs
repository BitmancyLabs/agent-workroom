// seconds: 14
// fits: crates/workroom/web-app/src/lib/Markdown.tsx crates/workroom/web-app/src/lib/frontMatter.ts crates/workroom/web-app/src/components/app/markdown-area.tsx crates/workroom/web-app/src/pages/ProjectMemory.tsx
// Text that is Markdown shows formatted wherever a person reads it, not as its marks: a note of the project's memory
// (its head as a list of names and values, a link to another note opening that one), the project's instructions beside
// its tasks, what an agent thought, the question it asks, why it asks for a folder. What a person writes for agents is
// written as plain text and shown formatted on a press.
//   node pages-formatted.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-formatted");
const { b, ok, get, post } = w;
const pid = w.project.id;
const view = (id) => get(`/api/tasks/${id}`);
const marks = /\*\*|^#|`|^- |\]\(/m;
const openPage = async () => { await b.goto(`${w.url}#project/${pid}`); await b.wait("#pp-memory", 15000); };

const NOTE = `---
name: Release steps
description: How a **release** goes, step by step
---
# Release steps

Back up **first**, then run \`deploy\`.

- Never twice
  - not even *once more*
- Ask before a Friday

1. Build
2. Ship

| Where | When |
|---|---|
| Shop | Monday |

See [the pitfalls](./pitfalls.md#friday), [a note that is not there](gone.md) and [the site](https://example.com/x).
`;

// As agents write notes: lines kept to a width, in a list too, beside short lines that are meant as lines.
const WRAPPED = `The shop closes at six on weekdays, and whoever is **last in
the building** sets the alarm and tells the others.

- An order that is late by more than two days is called in with
  the supplier before anyone writes to the customer.
- Questions about money go to office@example.com, and those about
  the building go to the landlord, who answers within a day.

Monday: closed
Tuesday: ten to six
Sunday: closed
`;

try {
  await post(`/api/projects/${pid}/memory`, { name: "MEMORY.md", text: "# Memory\n\n- **[Release steps](release-steps.md)**: how a release goes\n- [Pitfalls](pitfalls.md)\n" });
  await post(`/api/projects/${pid}/memory`, { name: "release-steps.md", text: NOTE });
  await post(`/api/projects/${pid}/memory`, { name: "pitfalls.md", text: "- **Never** deploy on a `Friday`\n" });
  await openPage();

  // ---------------------------------------------------------------------------------------------- the memory
  await b.wait('#pp-memory [data-memory="pitfalls.md"]', 10000);
  const list = await b.text("#pp-memory");
  ok(/How a release goes, step by step/.test(list) && /Never deploy on a Friday/.test(list) && !marks.test(list), "each note's line in the list is plain words", list);
  await b.click('#pp-memory [data-memory="release-steps.md"]');
  await b.wait("#pp-memory-read .md", 10000);
  const read = await b.evaluate(`(() => { const all = document.querySelector('#pp-memory-read'), m = all.querySelector('.md-head ~ .md'), q = (s) => m.querySelector(s); return {
    head: [...all.querySelectorAll('.md-head > div')].map((d) => [d.querySelector('dt').textContent, d.querySelector('dd').innerText.trim()]), h1: q('h1')?.textContent, h2: q('h2')?.textContent ?? '',
    strong: q('strong')?.textContent, code: q('p code')?.textContent, nested: q('ul ul em')?.textContent, bullets: getComputedStyle(q('ul')).listStyleType, numbers: getComputedStyle(q('ol')).listStyleType,
    cell: q('td')?.textContent, beside: [...m.querySelectorAll('.md-beside')].map((x) => x.textContent), out: [...m.querySelectorAll('a')].map((x) => [x.textContent, x.target]), text: m.innerText,
    box: !!document.querySelector('#pp-memory-text') }; })()`);
  ok(JSON.stringify(read.head) === JSON.stringify([["name", "Release steps"], ["description", "How a **release** goes, step by step"]]) && read.h1 === "Release steps" && !read.h2,
    "a note's head shows as names and values, not as a heading of its own", JSON.stringify(read));
  ok(read.strong === "first" && read.code === "deploy" && read.nested === "once more" && read.cell === "Shop" && read.bullets === "disc" && read.numbers === "decimal" && !marks.test(read.text) && !read.box,
    "a note opens to be read, formatted: bold, code, lists with their bullets and numbers, a table", JSON.stringify(read));
  ok(JSON.stringify(read.beside) === '["the pitfalls"]' && JSON.stringify(read.out) === '[["the site","_blank"]]' && /a note that is not there/.test(read.text),
    "a link to another note can be pressed, one to a note that is not there is words", JSON.stringify(read));
  await w.shot("formatted-note.png");
  await b.evaluate("document.documentElement.dataset.theme = 'dark'; document.documentElement.classList.add('dark')"); await w.shot("formatted-note-dark.png");
  await b.viewport(390, 844); await w.shot("formatted-note-phone.png");
  ok(await b.evaluate("(() => { const m = document.querySelector('#pp-memory-read'); return m.scrollWidth <= m.clientWidth + 1; })()"), "on a phone the note does not scroll sideways");
  await b.viewport(); await b.evaluate("document.documentElement.dataset.theme = 'light'; document.documentElement.classList.remove('dark')");
  await b.click("#pp-memory-read .md-beside");
  await b.until("/deploy on a Friday/.test(document.querySelector('#pp-memory-read')?.innerText ?? '')", "the other note to open", 10000);
  ok(await b.evaluate("document.activeElement?.id === 'pp-memory-read'"), "pressing the link opens the other note, and the keyboard goes on in it");
  // A slow answer does not take away what the person has begun meanwhile.
  await b.evaluate(`(() => { const real = window.fetch; window.fetch = async (...a) => { const r = await real(...a); if (String(a[0]?.url ?? a[0]).endsWith('/memory/release-steps.md')) { await new Promise((go) => setTimeout(go, 900)); window.cameLate = true; } return r; }; })()`);
  await b.click("#pp-memory-dialog [data-slot=dialog-footer] button:not([type=submit]):not(#pp-memory-remove)");
  await b.gone("#pp-memory-read", 5000);
  await b.click('#pp-memory [data-memory="MEMORY.md"]');
  await b.wait("#pp-memory-read .md-beside", 10000);
  await b.click("#pp-memory-read .md-beside");
  await b.click("#pp-memory-edit"); await b.type("#pp-memory-text", "typed meanwhile");
  await b.until("window.cameLate === true", "the slow answer", 10000); await b.settle();
  ok(await b.evaluate("document.querySelector('#pp-memory-text')?.value === 'typed meanwhile'"), "another note that is read slowly does not replace what is being written");
  await b.evaluate("[...document.querySelectorAll('#pp-memory-dialog button')].find((x) => x.innerText.trim() === 'Cancel').click()");
  await b.gone("#pp-memory-text", 5000);
  await b.click('#pp-memory [data-memory="pitfalls.md"]');
  await b.wait("#pp-memory-read .md", 10000);
  // Edit, a look at how it reads, and Save.
  await b.evaluate("document.querySelector('#pp-memory-edit').click(); setTimeout(() => document.querySelector('#pp-memory-dialog [type=submit]').click(), 80)");
  await b.wait("#pp-memory-text", 10000); await new Promise((go) => setTimeout(go, 200));
  ok(await b.evaluate("document.activeElement?.id === 'pp-memory-text' && document.querySelector('#pp-memory-text').value.startsWith('- **Never**')"), "Edit opens the text as written, with the cursor in it, and a double press does not save and close");
  await b.type("#pp-memory-text", WRAPPED);
  await b.click("[data-look=pp-memory-text]");
  const flow = await b.evaluate("[...document.querySelectorAll('[data-shown=pp-memory-text] :is(p, li)')].map((x) => [x.querySelectorAll('br').length, x.textContent.replaceAll('\\n', '|')])");
  ok(JSON.stringify(flow) === JSON.stringify([
    [0, "The shop closes at six on weekdays, and whoever is last in the building sets the alarm and tells the others."],
    [0, "An order that is late by more than two days is called in with the supplier before anyone writes to the customer."],
    [0, "Questions about money go to office@example.com, and those about the building go to the landlord, who answers within a day."],
    [2, "Monday: closed|Tuesday: ten to six|Sunday: closed"]]), "in a note, a sentence kept to a width runs on, and short lines stay lines of their own", JSON.stringify(flow));
  await b.click("[data-look=pp-memory-text]");
  await b.type("#pp-memory-text", "## Fridays\n\n- **Never** deploy\n");
  await b.click("[data-look=pp-memory-text]");
  ok(await b.evaluate("document.querySelector('[data-shown=pp-memory-text] h2')?.textContent === 'Fridays' && document.querySelector('#pp-memory-text').hidden"), "See it formatted shows what was typed, formatted");
  await b.click("[data-look=pp-memory-text]");
  ok(await b.evaluate("!document.querySelector('[data-shown=pp-memory-text]') && !document.querySelector('#pp-memory-text').hidden && /Fridays/.test(document.querySelector('#pp-memory-text').value)"), "Back to writing brings the text back as typed");
  await w.shot("formatted-edit.png");
  await b.click("#pp-memory-dialog-save");
  await waitFor(async () => /Fridays/.test((await get(`/api/projects/${pid}/memory/pitfalls.md`)).text), "the change to be saved", 10000);
  ok(true, "Save saves the note");

  // ---------------------------------------------------------------------------------------------- the instructions
  await post(`/api/projects/${pid}/instructions`, { text: `## Style\n\n- Keep pages **fast**\n- Ask before changing prices\n${"\nOne more line about how things are done here.\n".repeat(12)}` });
  await openPage();
  await b.wait("#pp-instructions-text li", 10000);
  ok(await b.evaluate("document.querySelector('#pp-instructions-text h2')?.textContent === 'Style' && document.querySelector('#pp-instructions-text strong')?.textContent === 'fast'")
    && !marks.test(await b.text("#pp-instructions-text")), "the project's instructions show formatted beside its tasks", await b.text("#pp-instructions-text"));
  await b.wait("#pp-instructions .need-more", 5000);
  await w.shot("formatted-instructions.png");
  await b.click("#pp-instructions .need-more");
  ok(await b.evaluate("!document.querySelector('#pp-instructions [data-folded]')"), "Show all opens long instructions whole");
  await b.click("#pp-instructions .pp-edit");
  await b.wait("#project-settings:not([hidden]) [data-look=ps-instructions-text]", 10000);
  await b.click("[data-look=ps-instructions-text]");
  ok(await b.evaluate("document.querySelector('[data-shown=ps-instructions-text] h2')?.textContent === 'Style'"), "in the settings the instructions can be seen formatted too");
  await w.shot("formatted-settings.png");
  await post(`/api/projects/${pid}/instructions`, { text: "" });
  await b.until("document.querySelector('#ps-instructions-text')?.value === '' && !document.querySelector('#ps-instructions-text').hidden", "the box to be back, empty", 10000);
  await b.type("#ps-instructions-text", "a"); await b.settle();
  ok(await b.evaluate("!document.querySelector('#ps-instructions-text').hidden"), "text emptied elsewhere brings the box back, and it stays while the person writes");
  await b.click("#ps-close");

  // ---------------------------------------------------------------------------------------------- a task's page
  const t = (await post("/api/tasks", { project_id: pid, title: "Pick the days",
    prompt: 'thinkmd **Weighing the days**\\n\\n- Monday is `quiet`\nwr ask_for_folder {"what": "the calendar", "why": "To read **last year** in `days.csv`, see [the plan](http://example.com/plan \\"soon\\").\\n\\n[n]: # (and to copy it)\\n\\n[^1]: a note nobody points to\\n\\n```sh and send it\\nls\\n```\\n\\n| a |\\n|---|\\n| 1 | past the end |"}\nask Which **day** suits `deploy`?|Monday|Friday\nsay done' })).id;
  await post(`/api/tasks/${t}/start`);
  await waitFor(async () => (await view(t)).permissions?.length, "the question");
  await b.goto(`${w.url}#task-${t}`);
  await b.wait(".question .q-text .md", 20000);
  ok(await b.evaluate("document.querySelector('.question .q-text strong')?.textContent === 'day'") && !marks.test(await b.text(".question .q-text")), "an agent's question shows formatted", await b.text(".question .q-text"));
  await b.wait("#asks .share-ask .md", 10000);
  const why = await b.text("#asks .share-ask .md");
  ok(["http://example.com/plan", "soon", "and to copy it", "a note nobody points to", "sh and send it", "past the end"].every((x) => why.includes(x)),
    "on a card that waits for an answer, formatting leaves nothing written out of sight", why);
  ok(await b.evaluate("document.querySelector('#asks .share-ask .md strong')?.textContent === 'last year'"), "why it asks for a folder shows formatted", await b.text("#asks .share-ask"));
  await b.evaluate("document.querySelectorAll('#stream details.steps').forEach((d) => { d.open = true; })");
  await b.click("#stream .step[data-kind=think] .step-line");
  await b.wait("#stream .step[data-kind=think] .step-out .md", 5000);
  ok(await b.evaluate("(() => { const o = document.querySelector('#stream .step[data-kind=think] .step-out'); return o.querySelector('strong')?.textContent === 'Weighing the days' && !!o.querySelector('li code') && !o.textContent.includes('**'); })()"),
    "what the agent thought opens formatted", await b.text("#stream .step[data-kind=think]"));
  await w.shot("formatted-task.png");
  await w.open("needs");
  await b.until(`!!document.querySelector("#needs-list .need[data-task='${t}'] .what .md")`, "the question in Needs you", 15000);
  ok(!marks.test(await b.text(`#needs-list .need[data-task='${t}'] .what`)), "Needs you shows the question formatted", await b.text("#needs-list"));
  await w.shot("formatted-needs.png");
} catch (e) { await w.done(e); }
await w.done();
