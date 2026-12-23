// seconds: 30
// fits: crates/workroom/web-app/src/task/OwnWords.tsx crates/workroom/web-app/src/lib/ownWords.ts crates/workroom/web-app/src/views/settings/ProjectOwnWords.tsx
// A quick check made from a person's own sentences, as they ask for it and see it: sentences typed in the project's
// settings, the card in the task that shows what it lets through and what it catches, a yes, and then a note with the
// file and the line, with no command and no exit code in sight.
//   node pages-own-words.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { git, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-own-words");
const { b, ok, get, post } = w;
fs.writeFileSync(`${w.repo}/offer.md`, "# The offer\n\nThree tins of tea.\n");
git(w.repo, "add", "offer.md"); git(w.repo, "commit", "-q", "-m", "an offer");
const pid = w.project.id;
const RULES = (word) => `def words(file):
    for place, text in file.lines:
        if "${word}" in text:
            yield place, "says “cheap”, a word you never want."


SENTENCES = [
    {"sentence": "The word cheap is never used", "rule": words, "example": "offer.md", "mistake": {"at": "line 3", "becomes": "Three cheap tins."}},
    {"sentence": "It sounds friendly", "cannot": "judge", "why": "That is for a reader to say."},
    {"sentence": "Outside links still work", "cannot": "internet", "why": "Only the internet knows."},
]
`;
const project = async () => (await get("/api/state")).projects.find((p) => p.id === pid);
const write = async (id, word) => {
  await post(`/api/tasks/${id}/prompt`, { text: `putnow quick-check/rules.py ${Buffer.from(RULES(word)).toString("base64")}` });
};

try {
  await w.open("tasks");
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait("#ps-own-words-text", 10000);
  const card = await b.text("#ps-own-words");
  ok(/plain text, Markdown, CSV, Word \(\.docx\) and Excel \(\.xlsx\) files, and no other kind/.test(card) && /no internet/.test(card),
    "the settings say which files it reads and what it cannot check", card);
  await b.click("#ps-own-words-make");
  await b.wait("#ps-own-words [role=alert]", 5000);
  ok(!(await project()).own_words, "with nothing written it says so and makes nothing");
  await b.type("#ps-own-words-text", "The word cheap is never used\nIt sounds friendly\nOutside links still work");
  await b.evaluate("document.querySelector('#ps-own-words').scrollIntoView({ block: 'center' })");
  await w.shot("own-words-settings.png");
  await b.click("#ps-own-words-make");
  await waitFor(async () => (await project()).own_words, "the task to be made");
  const id = JSON.parse((await project()).own_words).task;
  await b.wait(`#t-key[data-id="${id}"]`, 20000);
  await waitFor(async () => (await get(`/api/tasks/${id}`)).task.state === "idle", "its first turn");
  await b.wait('#own-words[data-state="not_ready"]', 10000);
  ok(/The agent has not written it yet/.test(await b.text("#own-words")) && await b.evaluate("!document.querySelector('#own-words-yes')") && /write it/.test(await b.text("#own-words-mend")),
    "an agent that wrote nothing is said to have, with a button that asks it to", await b.text("#own-words"));
  const stands = async () => {
    await w.open("tasks");
    await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
    await b.wait("#ps-own-words-stands", 10000);
    return b.text("#ps-own-words-stands");
  };
  const said = await stands();
  ok(/The agent stopped and has not written it yet/.test(said) && !/is making it/.test(said), "and the settings do not say that an agent is making it", said);
  await b.goto(`${w.url}#task-${id}`);
  await b.wait(`#t-key[data-id="${id}"]`, 20000);

  await write(id, "cheep");
  await b.until("/could not be made to work/.test(document.querySelector('#own-words')?.textContent ?? '')", "the trial of it, and three rounds of mending", 60000);
  ok(/mended its rules three times/.test(await b.text("#own-words")), "it says what was tried, in plain words", await b.text("#own-words"));
  ok(/does not catch its made-up mistake/.test(await b.text("#own-words")) && await b.evaluate("!document.querySelector('#own-words-yes')"),
    "a check that misses its mistake says so, with no yes to press", await b.text("#own-words"));
  await write(id, "cheap");
  await b.wait('#own-words[data-state="ready"]', 40000);
  const shown = await b.text("#own-words");
  ok(/It can check 1 of your 3 sentences/.test(shown) && /Lets through: offer\.md/.test(shown) && /If line 3 of offer\.md said “Three cheap tins\.”, it says:/.test(shown)
    && /offer\.md, line 3: says “cheap”, a word you never want\./.test(shown) && /In your files as they are now it finds nothing/.test(shown), "the card shows an example it lets through and a mistake it catches", shown);
  ok(/It sounds friendly\s+Not checked: a program cannot judge it/.test(shown) && /A review step in a workflow can/.test(shown) && /Outside links still work\s+Not checked: it needs the internet/.test(shown),
    "what it cannot check is said for each sentence, with the way to a review step", shown);
  ok(!/python|look\.py|exit|\$ /i.test(shown), "no code and no command is in it", shown);
  ok(await b.evaluate("!document.querySelector('#own-words .need-more, #own-words [data-folded]')"), "all of it is in sight beside the yes, none folded away");
  await b.evaluate("document.querySelector('#own-words').scrollIntoView({ block: 'end' })");
  await w.shot("own-words-card.png");
  ok((await project()).quick_check === "", "nothing is set before the yes");
  // An agent that asks for a command all the same: the card's place says what is waited for, not nothing.
  await post(`/api/tasks/${id}/prompt`, { text: "bash mkdir made" });
  await b.wait('#own-words[data-state="asks"]', 20000);
  const waits = await b.text("#own-words");
  ok(/It waits for your answer/.test(waits) && /nothing goes on until you answer/.test(waits) && /you can press Deny/.test(waits), "while the agent asks for something, the card's place says so", waits);
  await w.shot("own-words-asks.png");
  await b.click(".perm-deny");
  await b.wait('#own-words[data-state="ready"]', 20000);
  await b.click("#own-words-yes");
  await b.wait('#own-words[data-state="yes"]', 10000);
  ok(/used once you press Finish/.test(await b.text("#own-words")) && (await project()).quick_check === "", "the yes is kept until the work is finished", await b.text("#own-words"));
  // On a phone the page's own Finish is far from the card: the card has it too.
  await b.viewport(390, 844);
  await b.evaluate("document.querySelector('#own-words').scrollIntoView({ block: 'end' })");
  ok(await b.evaluate(`(() => { const r = document.querySelector('#own-words-finish').getBoundingClientRect();
    return r.width > 40 && r.height >= 36 && r.top >= 0 && r.bottom <= innerHeight && r.left >= 0 && r.right <= innerWidth; })()`),
    "on a phone the Finish button is in the card, in sight", await b.text("#own-words"));
  await w.shot("own-words-phone.png");
  await b.viewport();
  await b.click("#own-words-finish");
  await b.wait("[role=alertdialog] button", 10000);
  ok((await project()).quick_check === "" && /Add this task's work to/.test(await b.text("[role=alertdialog]")), "it asks first, as Finish does");
  await b.click("[role=alertdialog] button:last-of-type");
  await b.until("/In use: agents of this project/.test(document.querySelector('#own-words')?.textContent ?? '')", "the card to say it is in use", 10000);
  ok(true, "finished, the card says it is in use");

  const next = (await post("/api/tasks", { project_id: pid, title: "Letter", prompt: 'writenow letter.md A cheap tin.\nwr run_check {"quick": true}', mode: "accept-edits" })).id;
  await post(`/api/tasks/${next}/start`);
  await b.goto(`${w.url}#task-${next}`);
  await b.until(`document.querySelector('#stream .event.quick')?.dataset.state === "found"`, "the quick check's end", 40000);
  const note = await b.text("#stream .event.quick");
  ok(/it found something/.test(note) && /letter\.md, line 1: says “cheap”, a word you never want\./.test(note) && !/python3|ended with|\$ /.test(note),
    "its result is a note with the file, the line and what is wrong, and no command", note);
  await w.shot("own-words-found.png");

  // A later task softens the rule: the person reads it there, and settings say it once that task is finished.
  const soft = (await post("/api/tasks", { project_id: pid, title: "Soften", mode: "accept-edits",
    prompt: `putnow quick-check/rules.py ${Buffer.from(RULES("cheapest").replace("Three cheap tins", "The cheapest tins")).toString("base64")}` })).id;
  await post(`/api/tasks/${soft}/start`);
  await b.goto(`${w.url}#task-${soft}`);
  await b.wait('#own-words[data-state="ready"]', 40000);
  const changed = await b.text("#own-words");
  ok(/The rules changed since you said yes/.test(changed) && /No agent uses the new rules until you say yes/.test(changed) && /cheapest/.test(changed) && /Yes, use it/.test(changed),
    "rules a later task changed are shown in it with their trial and a new yes to give", changed);
  await w.shot("own-words-changed.png");
  await post(`/api/tasks/${soft}/merge`, { head: (await get(`/api/tasks/${soft}/diff`)).head });
  const after = await stands();
  ok(/Not in use: the rules changed since you said yes/.test(after), "finished without a yes, the settings say that the check is not in use", after);
} catch (e) { await w.done(e); }
await w.done();
