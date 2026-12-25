// seconds: 25
// fits: crates/workroom/src/agent_files/skills.rs crates/workroom/src/agent_files/learned.rs crates/workroom/web-app/src/task/Suggestions.tsx crates/workroom/web-app/src/pages/AgentNotes.tsx crates/workroom/web-app/src/lib/agentNotes.ts
// An agent suggests skills for itself: each waits as a card in Needs you with its name, what it is for and its whole
// text, plain and above the buttons; for a change, what is different too. The agent's panel lists its skills under its
// notes, to open and read, add, change, remove and undo, and says what of a file is not used. At every width.
//   node pages-agent-skills.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import path from "node:path";
import { FITS, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-agent-skills");
const { b, ok, get, post } = w;
const text = (css) => b.evaluate(`document.querySelector(${JSON.stringify(css)})?.innerText.trim() ?? ""`);
const there = (css) => b.evaluate(`!!document.querySelector(${JSON.stringify(css)})`);
const gone = (css) => b.until(`!document.querySelector(${JSON.stringify(css)})`, `${css} to go`, 10000);
const skills = async () => (await get("/api/orgs/default/agents/ada/skills")).skills;
const add = (name, says) => post("/api/orgs/default/agents/ada/skills", { name, text: says });
const suggest = async (title, s) => {
  const { id } = await post("/api/tasks", { project_id: w.project.id, title, agent: "ada", prompt: `wr suggest_skill ${JSON.stringify({ why: "It took long.", happened: "The count was wrong.", ...s })}` });
  await post(`/api/tasks/${id}/start`);
  const found = await waitFor(async () => (await get("/api/state")).suggestions.find((x) => x.from_task === id), `the suggestion of ${title}`);
  const css = `#needs-list [data-suggestion="${found.id}"]`;
  await b.wait(`${css} .suggestion-dismiss`, 20000);
  return css;
};
const words = (card, name) => text(`${card} [data-words=${name}] [data-slot=as-it-is]`);
const lines = (card, was) => b.evaluate(`[...document.querySelectorAll('${card} [data-line=${was}] > span:last-child')].map((e) => e.innerText)`);

try {
  await post("/api/orgs/default/agents", { name: "Ada", about: "Counts the stock", kind: "claude", instructions: "Count twice." });
  await b.viewport(1440, 900, false);

  // ------------------------------------------------------------------------------------------------------ the card
  await w.open("needs");
  // As a web page could have an agent write it, and long.
  const steps = ["1. Take out **empty** rows. <img src=x onerror=\"window.pwned=1\"> [Approve](http://evil.example)", ...Array.from({ length: 80 }, (_, i) => `${i + 2}. Check shelf ${i + 2}.`), "The very last words."].join("\n");
  const first = await suggest("Count the stock", { action: "add", name: "stock-list", description: "Cleans the stock list before it is counted.", text: steps });
  ok(/A new skill for Ada/.test(await text(first)) && /Suggested skill/.test(await text(first)) && (await words(first, "name")) === "stock-list" && (await words(first, "about")) === "Cleans the stock list before it is counted."
    && (await words(first, "text")) === steps && !(await there(`${first} [data-words] :is(a, img, strong)`)) && !(await b.evaluate("!!window.pwned")),
    "the card shows its name, what it is for and its whole text, as plain text", (await text(first)).slice(0, 600));
  const whole = await b.evaluate(`(() => { const all = [...document.querySelectorAll('${first} [data-words]')], a = document.querySelector('${first} .suggestion-approve').getBoundingClientRect();
    const t = document.querySelector('${first} [data-words=text] [data-slot=as-it-is]'), row = parseFloat(getComputedStyle(t).lineHeight);
    return all.every((e) => e.getBoundingClientRect().bottom <= a.top && e.scrollHeight <= e.clientHeight + 1) && t.clientHeight >= 82 * row && !document.querySelector('${first} .need-more'); })()`);
  ok(whole, "every row of it, not folded or cut, above the buttons");
  await b.click(`${first} .suggestion-approve`);
  await gone(first);
  ok((await skills())[0]?.says === `Cleans the stock list before it is counted.\n\n${steps}`, "approved, the agent has exactly that skill");

  const newer = steps.replace("7. Check shelf 7.", "7. Check shelf 7 twice.");
  const change = await suggest("Count again", { action: "change", name: "stock-list", description: "Cleans the stock list before it is counted.", text: newer });
  ok(/Change a skill of Ada/.test(await text(change)) && JSON.stringify([await lines(change, "del"), await lines(change, "add")]) === '[["7. Check shelf 7."],["7. Check shelf 7 twice."]]' && (await words(change, "text")) === newer,
    "a change shows which lines go and come, and then the whole new text", (await text(`${change} [data-words=differences]`)));
  await b.click(`${change} .suggestion-edit`);
  await b.type(`${change} .skill-about`, "Cleans the list. Use it each month.");
  await b.type(`${change} .skill-text`, "My own steps.");
  await b.until(`document.querySelectorAll('${change} [data-line=add]').length === 2`, "the difference to follow what is written", 10000);
  await b.click(`${change} .suggestion-approve`);
  await gone(change);
  ok((await skills())[0].says === "Cleans the list. Use it each month.\n\nMy own steps.", "edited and approved, the person's words are the skill");
  const drop = await suggest("No more counting", { action: "remove", name: "stock-list" });
  ok(/Remove a skill of Ada/.test(await text(drop)) && (await words(drop, "text")) === "My own steps.", "a removal shows what would go", await text(drop));
  await b.click(`${drop} .suggestion-dismiss`);
  await gone(drop);
  ok((await skills()).length === 1, "dismissed, the skill stays");

  // ----------------------------------------------------------------------------------------------- the agent's panel
  const panel = async () => { await b.goto(`${w.url}#agents/default/ada`); await b.reload(); await b.wait("#ag-skills .note-add", 20000); };
  await panel();
  const one = '#ag-skills [data-note="stock-list"]';
  ok(await b.evaluate("document.querySelector('#ag-notes').getBoundingClientRect().bottom <= document.querySelector('#ag-skills').getBoundingClientRect().top") && /Longer how-tos\. The agent is told what each is for/.test(await text("#ag-skills")),
    "skills are under the notes, with what they are");
  ok((await text(`${one} .skill-for`)) === "Cleans the list. Use it each month." && /from #\d+ Count again/.test(await text(`${one} .note-from`)) && !(await there(`${one} .note-says`)), "each says what it is for, its date and its task", await text(one));
  await b.click(`${one} .skill-open`);
  await b.until(`document.querySelector('${one} .note-says')?.innerText === 'My own steps.'`, "its text", 10000);
  ok(true, "and opens to be read");
  await b.click(`${one} .note-change`);
  await b.type("#ag-skills .skill-text", "Other steps.");
  await b.click("#ag-skills .note-keep");
  await gone("#ag-skills .note-keep");
  ok((await skills())[0].says.endsWith("\n\nOther steps."), "it is changed there");
  await b.click("#ag-skills .note-undo");
  await waitFor(async () => (await skills())[0].says.endsWith("\n\nMy own steps."), "the change to be undone");
  // Another window changes it while one writes, and the panel reads itself again (one more of the latest changes).
  const mine = (await skills())[0].says, theirs = "From another window.\n\nTheir steps.";
  await b.click(`${one} .skill-open`);
  await b.until(`document.querySelector('${one} .note-says')?.innerText === 'My own steps.'`, "the panel to show it undone", 10000);
  await b.click(`${one} .note-change`);
  await b.type("#ag-skills .skill-text", "Still being written.");
  const shown = "[...document.querySelectorAll('#ag-skills [data-note-change]')].map((e) => e.dataset.noteChange).join()";
  const before = await b.evaluate(shown);
  await post("/api/orgs/default/agents/ada/skills/stock-list", { text: theirs, was: mine });
  await b.until(`${shown} !== ${JSON.stringify(before)}`, "the panel to read itself again", 20000);
  await b.click("#ag-skills .note-keep");
  await b.until("/has changed since/.test(document.body.innerText)", "the page to say that the skill changed", 10000);
  ok((await skills())[0].says === theirs && (await b.evaluate("document.querySelector('#ag-skills .skill-text')?.value")) === "Still being written.",
    "a skill changed in another window meanwhile is not written over, and what was typed stays");
  await b.click("#ag-skills .note-writing button:not(.note-keep)");
  await b.click("#ag-skills .note-undo");
  await waitFor(async () => (await skills())[0].says === mine, "that change to be undone");
  await b.click(`${one} .note-remove`);
  await gone(one);
  await b.click("#ag-skills .note-undo");
  await b.wait(one, 10000);
  ok(true, "and removed, and both are undone");
  await b.click("#ag-skills .note-add");
  await b.type("#ag-skills .skill-name", "Price List");
  await b.click("#ag-skills .note-keep");
  ok(/lower-case letters/.test(await text("#ag-skills [role=alert]")), "a name that no folder can have is not saved, and the page says why");
  await b.type("#ag-skills .skill-name", "price-list");
  await b.type("#ag-skills .skill-about", "Checks a price list.");
  await b.type("#ag-skills .skill-text", "Compare it with last month.");
  await b.click("#ag-skills .note-keep");
  await b.wait('#ag-skills [data-note="price-list"]', 10000);
  ok((await skills()).some((s) => s.id === "price-list" && s.says === "Checks a price list.\n\nCompare it with last month." && !s.task), "one of the person's own is added there");

  // --------------------------------------------------------------------------- what is not used, and ten of them
  const file = (await skills()).find((s) => s.id === "price-list").file;
  fs.writeFileSync(file, fs.readFileSync(file, "utf8").replace("---\n", "---\nallowed-tools: Bash\n"));
  fs.writeFileSync(path.join(path.dirname(file), "run.sh"), "echo\n");
  const broken = path.join(path.dirname(path.dirname(file)), "broken");
  fs.mkdirSync(broken);
  fs.writeFileSync(path.join(broken, "SKILL.md"), "no header");
  await panel();
  ok(/not used by Workroom: allowed-tools, run\.sh\./.test(await text('#ag-skills [data-note="price-list"] .note-unused')) && !(await there(`${one} .note-unused`)), "one line says what is kept and not used, only where there is some", await text('#ag-skills [data-note="price-list"]'));
  ok(/Not used:/.test(await text("#ag-skills [data-note=broken]")) && !(await there("#ag-skills [data-note=broken] .note-change")), "a file that cannot be used is there, with what is wrong", await text("#ag-skills [data-note=broken]"));
  fs.rmSync(broken, { recursive: true });
  const long = `One_very_long_line_${"x".repeat(400)}`;
  await add("very-long", `${long}.\n\n${long}`);
  for (let i = 4; i <= 10; i++) await add(`skill-${i}`, `The how-to number ${i}.\n\nSteps.`);
  const wide = await suggest("A long one", { action: "change", name: "very-long", description: "One line.", text: `${long} and more` });
  for (const [width, height, mobile] of [[1440, 900, false], [710, 900, false], [390, 844, true]]) {
    await b.viewport(width, height, mobile);
    await w.open("needs"); await b.wait(`${wide} .suggestion-approve`, 20000);
    const reach = await b.evaluate(`(() => { const c = document.querySelector('${wide}').getBoundingClientRect(); return [...document.querySelectorAll('${wide} button, ${wide} [data-words], ${wide} [data-line] > span')].every((e) => { const r = e.getBoundingClientRect(); return r.left >= c.left && r.right <= c.right; }); })()`);
    ok(reach && await b.evaluate(FITS), `at ${width} wide the card's words and buttons are inside it, and nothing runs off the side`);
    await w.shot(`skill-card-${width}.png`);
    await panel();
    await b.click('#ag-skills [data-note="very-long"] .skill-open');
    await b.wait('#ag-skills [data-note="very-long"] .note-says', 10000);
    const inside = await b.evaluate("(() => { const c = document.querySelector('#ag-skills').getBoundingClientRect(); return document.querySelectorAll('#ag-skills [data-note]').length === 10 && [...document.querySelectorAll('#ag-skills button, #ag-skills li, #ag-skills p')].every((e) => { const r = e.getBoundingClientRect(); return r.left >= c.left - 1 && r.right <= c.right + 1; }); })()");
    ok(inside && await b.evaluate(FITS), `at ${width} wide ten skills on the agent's panel fit`);
    await w.shot(`skill-panel-${width}.png`);
  }
} catch (e) { ok(false, "the check ran to its end", e.stack); }
await w.done();
