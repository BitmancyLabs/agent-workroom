// seconds: 10
// fits: crates/workroom/src/engine/workflows.rs crates/workroom/web-app/src/pages/Board.tsx crates/workroom/web-app/src/pages/CardPanel.tsx
// A card whose item was discarded in the middle of its workflow: dragged to another column, or sent there from its menu, it
// goes back to where it was, and the page says what to do first, in the words of the card's own form. A note that was written
// there when the item ended is still in its box.
//   node pages-board-ended.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-board-ended");
const { b, ok, get, post, choose } = w;
const note = `(document.querySelector("#toast").hidden ? "" : document.querySelector("#toast-text")?.textContent ?? "")`;
const SAYS = "it has ended: message it first, which opens it again";
const NEVER = "this task was discarded before it started; make a new task for the work";
// Both forms of the words: the page's own begin as a sentence does.
const sentence = (words) => `${words[0].toUpperCase()}${words.slice(1)}.`;

try {
  await post("/api/orgs/default/workflows", { text: [
    "schema: 1", "id: leaflet", "name: Leaflet", "start: todo", "", "steps:",
    "  - id: todo", "    name: To do", "    category: backlog",
    "  - id: write", "    name: Writing", "    category: active", "    on:", "      enter:", "        - start_agent",
    "  - id: review", "    name: Reviewing", "    category: active",
    "  - id: sent", "    name: Sent", "    category: done", "",
  ].join("\n") });
  const id = (await post("/api/tasks", { project_id: w.project.id, title: "Write the leaflet", prompt: "say done", workflow: "leaflet" })).id;
  await post(`/api/tasks/${id}/move`, { step: "write" });
  const rests = () => waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && !v.workflow.busy; }, "the agent's turn to end");
  await rests();
  const step = async () => (await get(`/api/tasks/${id}`)).task.step;
  const moves = async () => (await get(`/api/record?task=${id}&limit=200`)).entries.filter((e) => e.action === "task.move").length;
  const card = `[data-card="${id}"]`, title = `${card} a[href="#task-${id}"]`;
  await b.goto(`${w.url}#board?workflow=leaflet`);
  await b.wait(`[data-lane=write] ${title}`, 20000);

  // A note is being written in the card's form as the item ends.
  await b.click(title);
  await b.wait("#cp-note", 10000);
  await b.click("[aria-label^='To:']"); await choose("Reviewing");
  await b.type("#cp-note", "look at the blue part");
  await post(`/api/tasks/${id}/discard`);
  await b.until(`document.querySelector("#cp-move").innerText.includes(${JSON.stringify(sentence(SAYS))}) && document.querySelector("#cp-move-go").disabled`, "the form to say that it has ended", 15000);
  ok(await b.evaluate(`document.querySelector("#cp-note").value`) === "look at the blue part", "the note stays in its box when the item ends", await b.text("#cp-move"));
  await b.key("Escape");
  await b.until(`!document.querySelector("#card-panel")`, "the panel to close", 5000);

  const refused = async (how) => {
    await b.until(`${note} === ${JSON.stringify(SAYS)}`, "the refusal", 10000).catch(() => {});
    const said = await b.evaluate(note);
    ok(said === SAYS, `${how}, the page says what to do first, in the words of the card's form`, said);
    await b.until(`!!document.querySelector('[data-lane=write] ${card}')`, "the card to go back", 5000).catch(() => {});
    ok(await b.evaluate(`!!document.querySelector('[data-lane=write] ${card}') && !document.querySelector('[data-lane=review] ${card}')`) && await step() === "write" && await moves() === 1,
      `${how}, the card is back where it was, and no move is in the record`, await step());
  };
  await b.drag(title, `[data-lane="review"]`);
  await refused("dragged to another column");
  await b.goto(`${w.url}#overview`);
  await b.goto(`${w.url}#board?workflow=leaflet`);
  await b.wait(`[data-lane=write] ${title}`, 20000);
  await b.click(`${card} [aria-label="Move Write the leaflet"]`);
  const item = `[...document.querySelectorAll("[role=menuitem]")].find((e) => e.innerText.trim() === "Reviewing")`;
  await b.until(`!!${item}`, "the menu", 5000);
  await b.evaluate(`${item}.click()`);
  await refused("sent there from its menu");

  // Without a note it is tidied into the last column, and it stays ended; the form offers that too.
  await b.click(title);
  await b.wait("#cp-note", 10000);
  const goes = () => b.evaluate(`!document.querySelector("#cp-move-go").disabled`);
  await b.click("[aria-label^='To:']"); await choose("Sent");
  ok(await goes(), "the form lets it go to the last step");
  await b.type("#cp-note", "one more word");
  ok(!await goes(), "and not with a note, which nobody would be told");
  await b.key("Escape");
  await b.until(`!document.querySelector("#card-panel")`, "the panel to close", 5000);
  await b.drag(title, `[data-lane="sent"]`);
  await waitFor(async () => await step() === "sent", "the card to be tidied away").catch(() => {});
  ok(await step() === "sent" && (await get(`/api/tasks/${id}`)).task.state === "discarded", "dragged to the last column it goes there, and has ended still", await step());

  // What it says to do works.
  await post(`/api/tasks/${id}/prompt`, { text: "say again" });
  await rests();
  await b.wait(`[data-lane=write] ${title}`, 20000);
  await b.drag(title, `[data-lane="review"]`);
  await waitFor(async () => await step() === "review", "the card to be moved").catch(() => {});
  ok(await step() === "review", "messaged, it is open again and can be moved", await step());

  // One that was discarded before it began is opened by no message: it says that instead, in both places.
  const never = (await post("/api/tasks", { project_id: w.project.id, title: "Draw the cover", prompt: "say done", workflow: "leaflet" })).id;
  await post(`/api/tasks/${never}/discard`);
  const its = `[data-card="${never}"] a[href="#task-${never}"]`;
  await b.drag(its, `[data-lane="review"]`);
  await b.until(`${note} === ${JSON.stringify(NEVER)}`, "its refusal", 10000).catch(() => {});
  ok(await b.evaluate(note) === NEVER, "one that never began says that a new task is needed", await b.evaluate(note));
  await b.wait(`[data-lane=todo] ${its}`, 5000);
  await b.click(its);
  await b.until(`document.querySelector("#cp-move")?.innerText.includes(${JSON.stringify(sentence(NEVER))})`, "its form", 10000).catch(() => {});
  ok((await b.text("#cp-move")).includes(sentence(NEVER)) && !/opens/.test(await b.text("#card-panel")), "and so does its form", await b.text("#card-panel"));
  await w.done();
} catch (e) { await w.done(e); }
