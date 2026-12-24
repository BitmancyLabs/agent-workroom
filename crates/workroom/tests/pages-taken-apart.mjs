// seconds: 15
// fits: crates/workroom/src/engine/moved.rs crates/workroom/src/engine/versions.rs crates/workroom/web-app/src/task/versions.tsx
// One task splits a report into chapters while another corrects a figure in it. The page says where the text is now, what
// each choice does to the correction, and offers the agent; and for a file that was really removed, to have it look.
//   node pages-taken-apart.mjs WORKROOM [PICTURE-FOLDER]
import { docx } from "./documents.mjs";
import { FITS, startWorkroom, waitFor } from "./kitpage.mjs";
import fs from "node:fs";

const NORTH = "The figure for the north is 4,100.", RIGHT = "The figure for the north is 4,700.";
const ONE = ["Chapter 1", "Sales rose in every region this autumn.", "The south did best of all."];
const TWO = ["Chapter 2", NORTH, "It is the third year in a row that it grew."];
const fixed = (lines) => lines.map((l) => (l === NORTH ? RIGHT : l));
const REPORT = docx([...ONE, ...TWO]), CORRECTED = docx(fixed([...ONE, ...TWO]));
const GIT = /\b(git|commit|branch|merge[ds]?|conflict|marker|worktree)\b/i;
const CHOOSER = "#choose-versions";

const w = await startWorkroom("pages-taken-apart");
const { b, ok, get, post } = w;
const put = (file, data) => `putnow ${file} ${data.toString("base64")}`;

async function task(pid, title, lines) {
  const id = (await post("/api/tasks", { project_id: pid, title, prompt: lines.join("\n") })).id;
  await post(`/api/tasks/${id}/start`);
  await rested(id, 1);
  return id;
}
const rested = (id, turns) => waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length === turns; }, `turn ${turns} of task ${id}`);
// A plain folder with the report, where one task (`first`) went in before the other came.
async function folder(name, first, second) {
  const at = `${w.base}/${name}`;
  fs.mkdirSync(at);
  fs.writeFileSync(`${at}/report.docx`, REPORT);
  const pid = (await post("/api/projects", { path: at, keep_history: true })).id;
  const one = await task(pid, "Split the report", first), two = await task(pid, "Correct the north", second);
  await post(`/api/tasks/${one}/merge`, { head: (await get(`/api/tasks/${one}/diff`)).head });
  await b.goto(`${w.url}#task-${two}`);
  await b.wait(`#t-key[data-id="${two}"]`, 20000);
  await finish();
  await b.wait(`${CHOOSER} [data-file='report.docx']`, 20000);
  return { at, two };
}
async function finish() {
  await b.until("!!document.querySelector('#act-merge') && !document.querySelector('#act-merge').hidden", "Finish to be offered");
  await b.click("#act-merge");
  await b.wait("[data-slot=alert-dialog-content]", 20000);
  await b.click("[data-slot=alert-dialog-content] button:last-of-type");
}
const fits = async () => await b.evaluate(FITS) && await b.evaluate(`(() => { const d = document.querySelector("${CHOOSER}"); return d.scrollWidth <= d.clientWidth; })()`);
const has = (at, file, data) => fs.existsSync(`${at}/${file}`) && fs.readFileSync(`${at}/${file}`).equals(data);

try {
  const split = await folder("report", [put("chapter-1.docx", docx(ONE)), put("chapter-2.docx", docx(TWO)), "helper rm report.docx"],
    [put("report.docx", CORRECTED), `onversions ${put("chapter-2.docx", docx(fixed(TWO)))}`]);
  const said = await b.text(CHOOSER);
  ok(/One side took this file apart, and the other changed it/.test(said) && /chapter-1\.docx and chapter-2\.docx/.test(said) && !GIT.test(said),
    "Finish says that the report was taken apart, and where its text is", said);
  ok(/Its text is then there twice/.test(said), "the changed one kept: it says that the text is there twice then", said);
  await b.click(`${CHOOSER} [data-pick=mine]`);
  await b.until(`/chapter-1\\.docx and chapter-2\\.docx, without this change/.test(document.querySelector("${CHOOSER}").innerText)`, "what leaving it removed means");
  ok(true, "left removed: it says where the text is, and that the correction is not in it");
  await b.click(`${CHOOSER} summary`);
  const change = await b.text(`${CHOOSER} details`);
  ok(change.includes(`was \u201c${NORTH}\u201d, now \u201c${RIGHT}\u201d`), "what would be lost is there to read", change);
  ok(await fits(), "the dialog fits the window");
  await w.shot("taken-apart.png");
  await b.viewport(390, 844);
  ok(await fits(), "and a phone's");
  await w.shot("taken-apart-phone.png");
  await b.viewport();
  ok((await b.text(`${CHOOSER} [data-ask-agent=agent]`)) === "Let the agent bring the change over", "the agent is offered for it, in words that say what it does");
  await b.click(`${CHOOSER} [data-ask-agent=agent]`);
  await rested(split.two, 2);
  await b.until("/is now in chapter-2\\.docx/.test(document.querySelector('.got-versions')?.innerText ?? '')", "the conversation to say where the change is");
  const told = await b.text(".got-versions");
  ok(/This task's change to report\.docx is now in chapter-2\.docx\. report\.docx stays removed/.test(told) && !(await b.evaluate("!!document.querySelector('.ask-versions .choose-version')")) && !GIT.test(told),
    "the agent brought it over: the conversation says so, and asks nothing", told);
  await w.shot("taken-apart-brought.png");
  await finish();
  await b.until("document.querySelector('#t-state').textContent === 'in the project'", "the task to be finished");
  ok(has(split.at, "chapter-2.docx", docx(fixed(TWO))) && !fs.existsSync(`${split.at}/report.docx`), "finished: the chapter has the right figure, the report stays away", fs.readdirSync(split.at).join(", "));

  const gone = await folder("removed", ["helper rm report.docx", "writenow list.md Something else"],
    [put("report.docx", CORRECTED), "onversions writenow list.md The north: 4,700."]);
  const asked = await b.text(CHOOSER);
  ok(/One version of this file was removed, and the other changed/.test(asked) && /The file is then back, with the change in it/.test(asked) && !GIT.test(asked)
    && (await b.text(`${CHOOSER} [data-ask-agent=look]`)) === "Let the agent look where it belongs", "really removed: it says that, and offers to have the agent look", asked);
  await w.shot("taken-apart-removed.png");
  await b.click(`${CHOOSER} [data-ask-agent=look]`);
  await rested(gone.two, 2);
  await b.until("/is now in list\\.md/.test(document.querySelector('.got-versions')?.innerText ?? '')", "the conversation to say where the agent put it");
  ok(true, "it looked, and the conversation says where the change is now");
  await w.done();
} catch (e) { await w.done(e); }
