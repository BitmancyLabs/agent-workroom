// seconds: 15
// fits: crates/workroom/web-app/src/task/OwnWords.tsx crates/workroom/web-app/src/lib/ownWords.ts
// From the button to the card with the examples, as a person who writes no code sees it: what is waited for is said in the
// card's place all the way, there is nothing to answer, and what the check finds in their own files is on the card.
//   node pages-own-words-alone.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { git, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-own-words-alone");
const { b, ok, get, post } = w;
const RULES = (word) => `def words(file):
    for place, text in file.lines:
        if "${word}" in text:
            yield place, "says “cheap”, a word you never want."


SENTENCES = [{"sentence": "The word cheap is never used", "rule": words, "example": "offer.md", "mistake": {"at": "line 3", "becomes": "Three cheap tins."}}]
`;
const put = (word) => `putnow quick-check/rules.py ${Buffer.from(RULES(word)).toString("base64")}`;
fs.writeFileSync(`${w.repo}/offer.md`, "# The offer\n\nThree tins of tea.\n");
fs.writeFileSync(`${w.repo}/old.md`, "A cheap tin.\n");
fs.writeFileSync(`${w.repo}/.stand-in-turns.json`, JSON.stringify([["waitfor go", put("cheep")], ["waitfor go", put("cheap")]]));
git(w.repo, "add", "."); git(w.repo, "commit", "-q", "-m", "texts");
const pid = w.project.id;

// All of the card is inside a phone's width, with nothing of it cut or scrolled sideways.
const fits = async (what) => {
  await b.viewport(390, 844);
  const wide = await b.evaluate(`(() => { const c = document.querySelector('#own-words'); return [c, ...c.querySelectorAll('*')].filter((e) => {
    const r = e.getBoundingClientRect(); return r.width && (r.left < 0 || r.right > innerWidth + 0.5 || e.scrollWidth > e.clientWidth + 1 && getComputedStyle(e).display !== 'inline'); }).map((e) => e.outerHTML.slice(0, 120)); })()`);
  ok(!wide.length, `on a phone ${what} fits`, wide.join(" | "));
  await b.viewport();
};

try {
  await w.open("tasks");
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait("#ps-own-words-text", 10000);
  await b.type("#ps-own-words-text", "The word cheap is never used");
  await b.click("#ps-own-words-make");
  await b.wait('#own-words[data-state="writes"]', 30000);
  const writes = await b.text("#own-words");
  ok(/The agent writes it/.test(writes) && /There is nothing for you to do/.test(writes), "while the agent writes, the card's place says so", writes);
  await w.shot("own-words-writes.png");
  await fits("what is waited for");
  const id = JSON.parse((await get("/api/state")).projects.find((p) => p.id === pid).own_words).task;
  await w.go(id);
  await b.wait('#own-words[data-state="mends"]', 40000);
  const mends = await b.text("#own-words");
  ok(/The agent mends its rules/.test(mends) && /time 1 of at most 3/.test(mends) && /There is nothing for you to do/.test(mends), "while it mends its rules, that is said", mends);
  await waitFor(async () => (await get(`/api/tasks/${id}`)).events.filter((e) => e.kind === "prompt").length === 2, "the second turn");
  await w.go(id);
  await b.wait('#own-words[data-state="ready"]', 40000);
  const card = await b.text("#own-words");
  ok(/In your files as they are now it finds one thing:/.test(card) && /old\.md, line 1: says “cheap”, a word you never want\./.test(card), "the card shows what it finds in the person's own files", card);
  const v = await get(`/api/tasks/${id}`);
  ok(!v.events.some((e) => e.kind === "ask") && !v.permissions.length, "and nothing was asked on the way");
  await w.shot("own-words-alone-card.png");
  await fits("the card with its findings");
} catch (e) { await w.done(e); }
await w.done();
