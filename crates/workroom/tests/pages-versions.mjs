// seconds: 15
// Two tasks change the same Word document: nothing of either is lost without a word. The person is asked which version
// to keep, in words that name the other task and say nothing of git, from the conversation and from Finish, in a git
// project and in a plain folder; and a version that was not kept can be fetched from the conversation, also later.
//   node pages-versions.mjs WORKROOM [PICTURE-FOLDER]
import { docx } from "./documents.mjs";
import { FITS, git, startWorkroom, waitFor } from "./kitpage.mjs";
import fs from "node:fs";

const START = docx(["Offer", "Price: 100", "Thanks"]);
const PRICE = docx(["Offer", "Price: 120", "Thanks"]);
const DATE = docx(["Offer", "Price: 100", "Thanks", "Valid until May"]);
const GIT = /\b(git|commit|branch|merge[ds]?|conflict|marker|worktree)\b/i;
const CHOOSER = "#choose-versions";

const w = await startWorkroom("pages-versions");
const { b, ok, get, post } = w;

const same = (file, data) => fs.existsSync(file) && fs.readFileSync(file).equals(data);
// A task whose agent writes `data` to the offer, and a file of its own, once its turn is over.
async function task(pid, title, data) {
  const id = (await post("/api/tasks", { project_id: pid, title, prompt: `putnow offer.docx ${data.toString("base64")}\nwritenow ${title.split(" ")[0]}.txt done` })).id;
  await post(`/api/tasks/${id}/start`);
  await waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length === 1; }, `the work of ${title}`);
  return id;
}
async function finish() {
  await b.until("!!document.querySelector('#act-merge') && !document.querySelector('#act-merge').hidden", "Finish to be offered");
  await b.click("#act-merge");
  await b.wait("[data-slot=alert-dialog-content]", 20000);
  await b.click("[data-slot=alert-dialog-content] button:last-of-type");
}
// What the browser would save, caught: its name and its bytes.
const CATCH = `(() => {
  const make = URL.createObjectURL.bind(URL); let last = null; window.__saved = null;
  URL.createObjectURL = (blob) => { last = blob; return make(blob); };
  HTMLAnchorElement.prototype.click = function () {
    const name = this.download;
    last.arrayBuffer().then((a) => { window.__saved = { name, data: btoa(String.fromCharCode(...new Uint8Array(a))) }; });
  };
})()`;

try {
  // A git project. The first task goes in; the second's agent is handed both versions and leaves the document alone.
  fs.writeFileSync(`${w.repo}/offer.docx`, START);
  git(w.repo, "add", "-A"); git(w.repo, "commit", "-q", "-m", "offer");
  const one = await task(w.project.id, "Autumn budget", PRICE), two = await task(w.project.id, "Winter offer", DATE);
  await post(`/api/tasks/${one}/merge`, { head: (await get(`/api/tasks/${one}/diff`)).head });
  await b.goto(`${w.url}#task-${two}`);
  await b.wait(`#t-key[data-id="${two}"]`, 20000);
  await finish();
  await b.until("/Autumn budget/.test(document.querySelector('[data-slot=alert-dialog-content]')?.innerText ?? '')", "the question to name the other task");
  ok(!(await b.evaluate(`!!document.querySelector("${CHOOSER}")`)), "Finish offers to have the agent combine the two first, and names the task that changed the file",
    await b.text("[data-slot=alert-dialog-content]"));
  await w.shot("versions-combine.png");
  await b.click("[data-slot=alert-dialog-content] button:last-of-type");
  await b.wait(".ask-versions .choose-version", 40000);
  const asked = await b.text(".ask-versions");
  ok(/The task \u201cAutumn budget\u201d changed offer\.docx too/.test(asked) && !GIT.test(asked),
    "the agent left the document alone: the conversation says so, names the other task, and offers the choice", asked);
  await b.until("/waits for your choice/.test(document.querySelector('#t-state').textContent)", "the task to say it waits for a choice");
  // With the details hidden the head has the next step, but no Finish while the choice is the person's.
  await b.click("#t-panel"); await b.until("!document.querySelector('.details').checkVisibility()", "the details to be hidden", 5000);
  ok(!(await b.evaluate("!!document.querySelector('#t-next')")) && await b.evaluate("!document.querySelector('#act-merge').hidden"), "with the details hidden, no Finish in the head stands over the choice");
  await b.click("#t-panel"); await b.until("document.querySelector('.details').checkVisibility()", "the details to be back", 5000);
  await w.shot("versions-asked.png");
  await b.goto(`${w.url}#overview`);
  await b.wait(`[data-task="${two}"] .need-open`, 20000);
  const card = await b.text(`[data-task="${two}"]`);
  ok(/Your choice/.test(card) && !/failed/i.test(card), "the card on the first page says a choice waits, not that a turn failed", card);

  // From the conversation: the dialog says whose each version is and what changed; "Not yet" changes nothing.
  await b.goto(`${w.url}#task-${two}`);
  await b.click(".ask-versions .choose-version");
  await b.wait(`${CHOOSER} [data-file='offer.docx']`, 10000);
  const chooser = await b.text(CHOOSER);
  ok(/The task \u201cAutumn budget\u201d changed this file too/.test(chooser) && /From \u201cAutumn budget\u201d/.test(chooser) && /This task's/.test(chooser)
    && /offer \(from Winter offer\)\.docx/.test(chooser) && !/\byou and the agent\b/i.test(chooser) && !GIT.test(chooser)
    && await b.evaluate(`document.querySelector("${CHOOSER} [data-pick=both]").getAttribute('aria-pressed') === 'true'`),
    "the dialog names the other task, never says the person changed it, and Both is chosen at first, with the second one's name", chooser);
  await b.click(`${CHOOSER} summary`);
  const changes = await b.text(`${CHOOSER} details`);
  ok(/Price: 120/.test(changes) && /Valid until May/.test(changes), "it says what changed in each version", changes);
  ok(await b.evaluate(FITS) && await b.evaluate(`(() => { const d = document.querySelector("${CHOOSER}"); return d.scrollWidth <= d.clientWidth; })()`),
    "the dialog fits the window, and nothing in it is cut off at the side");
  await w.shot("versions-choose.png");
  await w.answer("Not yet");
  await b.gone(CHOOSER, 5000);
  ok(await b.evaluate("!!document.querySelector('.ask-versions .choose-version')"), "not yet: the choice is still there");

  // The other task's version is kept: the conversation says so, and gives the one that was not kept.
  await b.click(".ask-versions .choose-version");
  await b.wait(CHOOSER, 10000);
  await b.click(`${CHOOSER} [data-pick=mine]`);
  await w.answer("Keep my choice");
  await b.wait(".got-versions .get-version", 20000);
  const said = await b.text(".got-versions");
  ok(/You kept the version from the task \u201cAutumn budget\u201d of offer\.docx/.test(said) && /you can get it here at any time/.test(said) && !GIT.test(said),
    "the conversation says which version was kept, whose the other was, and where to get it", said);
  await b.until("!document.querySelector('.ask-versions .choose-version')", "the choice to be over");
  await w.shot("versions-kept.png");
  await finish();
  await b.until("document.querySelector('#t-state').textContent === 'in the project'", "the task to be finished");
  ok(same(`${w.repo}/offer.docx`, PRICE), "finished, the project has the version that was kept");
  await w.restart();
  await b.goto(`${w.url}#task-${two}`);
  await b.reload();
  await b.wait(".got-versions .get-version", 20000);
  await b.evaluate(CATCH);
  await b.click(".got-versions .get-version");
  await b.until("!!window.__saved", "the version to be saved");
  const saved = await b.evaluate("window.__saved");
  ok(/^offer \(.+\)\.docx$/.test(saved.name) && Buffer.from(saved.data, "base64").equals(DATE),
    "after Finish and a restart, the version that was not kept is saved whole, under a name that says whose it is", saved.name);

  // Discarded while the two are not combined: the line that says so gives the files, and what the agent wrote is saved whole.
  fs.writeFileSync(`${w.repo}/offer.docx`, START);
  git(w.repo, "add", "-A"); git(w.repo, "commit", "-q", "-m", "offer again");
  const ahead = await task(w.project.id, "Spring budget", PRICE), left = await task(w.project.id, "Summer offer", DATE);
  await post(`/api/tasks/${ahead}/merge`, { head: (await get(`/api/tasks/${ahead}/diff`)).head });
  await post(`/api/tasks/${left}/update`);
  await waitFor(async () => { const v = await get(`/api/tasks/${left}`); return v.task.state === "idle" && v.turns.length === 2; }, "the update of Summer offer");
  await post(`/api/tasks/${left}/prompt`, { text: "writenow notes.txt mine" });
  await waitFor(async () => { const v = await get(`/api/tasks/${left}`); return v.task.state === "idle" && v.turns.length === 3; }, "the notes of Summer offer");
  await post(`/api/tasks/${left}/discard`);
  await b.goto(`${w.url}#task-${left}`);
  await b.reload();
  await b.until("[...document.querySelectorAll('.got-versions .get-version')].some((x) => x.textContent === 'Get notes.txt')", "the files of the discarded task");
  ok(/Work that was not combined yet is saved beside it, on the branch kept\//.test(await b.evaluate("[...document.querySelectorAll('.got-versions')].at(-1).textContent")) && await b.evaluate(FITS),
    "discarded with two versions not combined, the conversation says where the work is, and it fits");
  await w.shot("versions-discarded.png");
  await b.evaluate(CATCH);
  await b.evaluate("[...document.querySelectorAll('.get-version')].find((x) => x.textContent === 'Get notes.txt').click()");
  await b.until("!!window.__saved", "the notes to be saved");
  const notes = await b.evaluate("window.__saved");
  ok(notes.name === "notes.txt" && Buffer.from(notes.data, "base64").toString().trim() === "mine", "a click gives the file as the agent left it", JSON.stringify(notes));

  // A plain folder: the same dialog straight from Finish, which keeps both, the second beside the first.
  const folder = `${w.base}/offers`;
  fs.mkdirSync(folder);
  fs.writeFileSync(`${folder}/offer.docx`, START);
  const pid = (await post("/api/projects", { path: folder, keep_history: true })).id;
  const first = await task(pid, "Autumn budget", PRICE), second = await task(pid, "Winter offer", DATE);
  await post(`/api/tasks/${first}/merge`, { head: (await get(`/api/tasks/${first}/diff`)).head });
  await b.goto(`${w.url}#task-${second}`);
  await b.wait(`#t-key[data-id="${second}"]`, 20000);
  await finish();
  await b.wait(`${CHOOSER} [data-file='offer.docx']`, 20000);
  const plain = await b.text(CHOOSER);
  ok(/The task \u201cAutumn budget\u201d changed this file too/.test(plain) && !/\byou and the agent\b/i.test(plain) && /Let the agent combine them/.test(plain) && !GIT.test(plain),
    "in a plain folder Finish names the task too, not the person, and offers the agent", plain);
  await w.shot("versions-plain-folder.png");
  await w.answer("Keep the work");
  await b.until("document.querySelector('#t-state').textContent === 'in the project'", "the folder's task to be finished");
  ok(same(`${folder}/offer.docx`, PRICE) && same(`${folder}/offer (from Winter offer).docx`, DATE), "both versions are in the folder, the second beside the first",
    fs.readdirSync(folder).join(", "));
  await w.done();
} catch (e) { await w.done(e); }
