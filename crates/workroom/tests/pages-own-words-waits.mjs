// seconds: 20
// fits: crates/workroom/web-app/src/task/OwnWords.tsx crates/workroom/web-app/src/lib/ownWords.ts crates/workroom/web-app/src/views/settings/ProjectOwnWords.tsx
// The card's place of a quick check in the person's own words, whatever became of the agent's turn: it says that Workroom
// tries the check only while it does, and else what is really waited for.
//   node pages-own-words-waits.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-own-words-waits");
const { b, ok, get, post } = w;
// `before`: what the rules do when they are read; the trial that reads them waits for it.
const put = (before, each = "pass") => `putnow quick-check/rules.py ${Buffer.from(`${before}
def words(file):
    for place, text in file.lines:
        ${each}
        if "cheap" in text:
            yield place, "says “cheap”, a word you never want."


SENTENCES = [{"sentence": "The word cheap is never used", "rule": words, "example": "offer.md", "mistake": {"at": "line 3", "becomes": "Three cheap tins."}}]
`).toString("base64")}`;
const GATE = `import os, time
open("at-gate", "w").close()
while not os.path.exists("go"):
    time.sleep(0.05)`;
const card = () => b.text("#own-words");

// Presses the button in a project of its own, whose agent does this in its first turn, and opens the task.
const make = async (name, first, offer = "# The offer\n\nThree tins of tea.\n") => {
  const folder = `${w.base}/${name}`;
  fs.mkdirSync(folder);
  fs.writeFileSync(`${folder}/offer.md`, offer);
  fs.writeFileSync(`${folder}/.stand-in-turns.json`, JSON.stringify([first]));
  const pid = (await post("/api/projects", { path: folder, keep_history: true })).id;
  const id = (await post(`/api/projects/${pid}/own-words`, { text: "The word cheap is never used" })).task;
  await b.goto(`${w.url}#task-${id}`);
  await b.wait(`#t-key[data-id="${id}"]`, 20000);
  return { pid, id };
};

try {
  const tried = await make("Tried", [put(GATE)]);
  await b.wait('#own-words[data-state="tries"]', 40000);
  ok(/Workroom tries it on your files/.test(await card()) && /There is nothing for you to do/.test(await card()), "while Workroom tries it, the card's place says so", await card());
  const at = `${w.base}/data/checks/w${tried.id}/work`;
  await waitFor(async () => fs.existsSync(`${at}/at-gate`), "the trial to begin");
  fs.writeFileSync(`${at}/go`, "");
  await b.wait('#own-words[data-state="ready"]', 40000);

  const stopped = await make("Stopped", ["waitfor never"]);
  await b.wait('#own-words[data-state="writes"]', 30000);
  await post(`/api/tasks/${stopped.id}/stop`);
  await b.until("/has not written it yet/.test(document.querySelector('#own-words')?.textContent ?? '')", "the card after a Stop", 20000);
  ok(!/tries it/.test(await card()) && await b.evaluate("!!document.querySelector('#own-words-mend')"), "after a Stop it says that nothing is written, and offers to go on", await card());

  await make("Failed", ["fail"]);
  await b.until("/has not written it yet/.test(document.querySelector('#own-words')?.textContent ?? '')", "the card after a failed turn", 30000);
  ok(!/tries it/.test(await card()), "so it does after a turn that failed", await card());

  await make("Big", [put("import look\nlook.allowed = lambda file: 0.4\nlook.SHORT = 0.4", "sum(range(30000))")], `# The offer\n\nThree tins of tea.\n${"A line.\n".repeat(4000)}`);
  await b.until("/could not be tried to its end/.test(document.querySelector('#own-words')?.textContent ?? '')", "the card of a file that is too big", 60000);
  const big = await card();
  ok(/offer\.md is too big to try it on/.test(big) && /Put a smaller copy of the file in the project/.test(big) && await b.evaluate("!document.querySelector('#own-words-mend')"),
    "a file that is too big is named, with what the person can do and nothing for the agent to mend", big);
  await w.shot("own-words-too-big.png");

  // Last, for the account rests from here on.
  const cut = await make("Limit", ["limit 7200"]);
  await waitFor(async () => (await get(`/api/tasks/${cut.id}`)).task.waits?.for === "limit", "the usage limit to cut the turn");
  await b.wait('#own-words[data-state="rests"]', 20000);
  const rests = await card();
  ok(/Its account reached its usage limit\. Its next turn starts by itself at/.test(rests) && !/tries it on your files/.test(rests), "a first turn the usage limit cut: it says when it goes on, and not that it is tried", rests);
  await w.shot("own-words-rests.png");
  await b.goto(`${w.url}#tasks`);
  await b.click(`#project-table tr[data-project="${cut.pid}"] .project-settings-open`);
  await b.wait("#ps-own-words-stands", 10000);
  const stands = await b.text("#ps-own-words-stands");
  ok(/reached its usage limit/.test(stands) && !/is making it/.test(stands), "and the project's settings say the same", stands);
} catch (e) { await w.done(e); }
await w.done();
