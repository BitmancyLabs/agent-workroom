// seconds: 20
// Two open tasks that changed the same file, as a person sees it: a line in both conversations, the other task named
// beside the changes in the Details, what a task is to change, and the switch in the project's settings that turns the
// word off.
//   node pages-same-files.mjs WORKROOM [PICTURE-FOLDER]
import { FITS, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-same-files");
const { b, ok, get, post } = w;
const pid = w.project.id;
const project = async () => (await get("/api/state")).projects.find((p) => p.id === pid);

/** A task whose agent has written these files. */
async function changed(title, files, more = {}) {
  const { id } = await post("/api/tasks", { project_id: pid, title, prompt: files.map((f) => `writenow ${f} ${title}`).join("\n"), mode: "accept-edits", ...more });
  await post(`/api/tasks/${id}/start`);
  await waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length > 0; }, `${title} to be done`);
  return id;
}

try {
  const offer = await changed("Autumn offer", ["prices.txt", "offer.txt"]);
  const list = await changed("New price list", ["prices.txt", "terms.txt"], { changes: ["prices.txt", "terms.txt"] });

  await b.goto(`${w.url}#task-${list}`);
  await b.wait(`#d-same [data-task="${offer}"]`, 20000);
  ok((await b.text("#d-same")).trim() === "“Autumn offer” has changed prices.txt too", "the Details name the other task and the file", await b.text("#d-same"));
  ok((await b.text("#d-will-change")).trim() === "prices.txt, terms.txt", "and what the task is to change", await b.text("#d-status"));
  const said = "“Autumn offer” has changed prices.txt too. Nothing is held up: the two changes come together when both tasks are finished.";
  await b.until(`document.querySelector('#app').innerText.includes(${JSON.stringify(said)})`, "the line in the conversation", 10000).catch(() => {});
  ok(await b.evaluate(`document.querySelector('#app').innerText.includes(${JSON.stringify(said)})`), "the conversation says it in plain words");
  await w.shot("same-files.png");

  // The name opens the other task, whose Details name this one.
  await b.click(`#d-same [data-task="${offer}"]`);
  await b.wait(`#d-same [data-task="${list}"]`, 20000);
  ok(/“New price list” has changed prices\.txt too/.test(await b.text("#d-same")), "a click opens the other task, which names this one", await b.text("#d-same"));

  await b.viewport(390, 800); await b.settle();
  await w.shot("same-files-phone.png");
  ok(await b.evaluate(FITS), "a phone's width holds it");
  await b.viewport(1280, 860); await b.settle();

  // The switch in the project's settings.
  await b.goto(`${w.url}#tasks`);
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait("#ps-same-on", 10000);
  await b.evaluate("document.querySelector('#ps-same').scrollIntoView({ block: 'center' })"); await b.settle();
  ok(await b.evaluate("document.querySelector('#ps-same [role=switch]').getAttribute('aria-checked') === 'true' && document.querySelector('#ps-same-save').disabled"), "a project says it until you turn it off");
  await w.shot("same-files-setting.png");
  await b.click("#ps-same-on"); await b.click("#ps-same-save");
  await waitFor(async () => (await project())?.same_files === 0, "the switch to be saved", 10000);
  await b.click("#ps-close");
  await b.goto(`${w.url}#task-${list}`);
  await b.wait("#d-will-change", 20000);
  await b.until("!document.querySelector('#d-same')", "the word to be gone", 10000).catch(() => {});
  ok(!(await b.evaluate("!!document.querySelector('#d-same')")), "turned off, the Details name no other task");

  // An open page follows: turned on again it is named, and once the other task has ended it is not.
  await post(`/api/projects/${pid}/same-files`, { on: true });
  const back = await b.wait(`#d-same [data-task="${offer}"]`, 10000).then(() => true, () => false);
  await post(`/api/tasks/${offer}/discard`);
  await b.until("!document.querySelector('#d-same')", "the ended task to be gone", 10000).catch(() => {});
  ok(back && !(await b.evaluate("!!document.querySelector('#d-same')")), "a page that is open follows the switch, and names no task that has ended", String(back));
} catch (e) { await w.done(e); }
await w.done();
