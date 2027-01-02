// seconds: 21
// fits: crates/workroom/web-app/src/views/AddProject.tsx
// A project's own page, as a person reaches and uses it: the project's name in the side column opens it; its box starts a
// task (or, with a coordinator on, tells the coordinator); its tasks are grouped by where they stand, what waits on the
// person first; beside them are its instructions, shared folders, check and coordinator, each opening the project's
// settings where it is changed. The jump box finds a project by its name, and a coordinator's conversation lists its
// project's tasks beside it.
//   node pages-project.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { startWorkroom, waitFor, git } from "./kitpage.mjs";

const w = await startWorkroom("pages-project");
const { b, ok, get, post } = w;
const pid = w.project.id;
const view = (id) => get(`/api/tasks/${id}`);
const project = async () => (await get("/api/state")).projects.find((p) => p.id === pid);
const page = `#project-page[data-project="${pid}"]`;
const openPage = async () => {
  await b.click(`#projects .project-open[data-project="${pid}"]`);
  await b.until(`location.hash === "#project/${pid}"`, "the project's page to open", 10000);
  await b.wait(`#view-project:not([hidden]) ${page}`, 15000);
};

try {
  await w.open("overview");
  // The name in the side column opens the project's page, marked there as the page open.
  await openPage();
  ok((await b.text("#pp-name")) === w.project.name, "the page is headed by the project's name", await b.text("#pp-name"));
  ok(await b.evaluate(`document.querySelector('#projects .project-open[data-project="${pid}"]').getAttribute('aria-current') === 'page'`),
    "the side column marks the project whose page is open");
  ok(/No task yet/.test(await b.text("#pp-threads")), "with no task, the list says what starts the first", await b.text("#pp-threads"));
  ok(/Off/.test(await b.text("#pp-coordinator")) && /None yet/.test(await b.text("#pp-instructions")),
    "beside the list: the coordinator is off and there are no instructions yet");
  // A project with no check is not warned about: a check is optional, and a project of letters or notes needs none.
  ok(/which is fine/.test(await b.text("#pp-check")) && !(await b.evaluate("!!document.querySelector('#pp-check [class*=triangle], #pp-check [class*=alert]')")),
    "with no check, the check card says it is optional, with no warning", await b.text("#pp-check"));
  // With a check, the card says plainly what a failure leads to: the agent's own tries (each a turn of its usage) first.
  await post(`/api/projects/${pid}/check-command`, { command: "true" });
  await b.until("/tries up to 2 more times before the task waits for you/.test(document.querySelector('#pp-check-fix')?.textContent ?? '')", "the check card to say a failure goes back twice");
  await post(`/api/projects/${pid}/check-command`, { command: "true", fix_rounds: 0 });
  await b.until("/^When it fails, the task waits for you\\.$/.test(document.querySelector('#pp-check-fix')?.textContent ?? '')", "the check card to say a failure waits for the person");
  ok(true, "with a check, the card says how many times the agent tries again before a failure waits for the person");
  await post(`/api/projects/${pid}/check-command`, { command: "", fix_rounds: 2 });
  await b.until("!document.querySelector('#pp-check-fix') && /which is fine/.test(document.querySelector('#pp-check').textContent)", "the check to be gone again");
  ok(await b.evaluate("document.querySelector('#pp-say').dataset.to") === "task", "with no coordinator, the box starts a task");
  await w.shot("project-empty.png");

  // An empty send says what is missing, and makes nothing.
  await b.click("#pp-say-send");
  ok(/Write what needs doing first/.test(await b.text("#pp-say-help")), "an empty send says what is missing", await b.text("#pp-say-help"));
  ok((await get("/api/state")).tasks.length === 0, "an empty send makes no task");

  // Written in the box, it starts a task of this project and opens it.
  await b.type("#pp-say-text", "say the page started me");
  await b.click("#pp-say-send");
  await b.until("/^#task-\\d+$/.test(location.hash)", "the new task to open", 15000);
  const tid = Number((await b.evaluate("location.hash")).slice(6));
  const t = (await view(tid)).task;
  ok(t.project_id === pid && t.title === "say the page started me", "the box made a task of this project, titled by its first line", JSON.stringify(t));
  await waitFor(async () => (await view(tid)).task.state === "idle", "its first turn");

  // Back on the page, the task is listed in the group of where it stands.
  await openPage();
  await b.wait(`#pp-threads [data-task="${tid}"]`, 15000);
  const group = await b.evaluate(`document.querySelector('#pp-threads [data-task="${tid}"]').dataset.group`);
  ok(group === "answer", "a task that answered and changed no file is under Answers to read", group);
  ok(/1 waiting on you/.test(await b.text(page)), "the head counts what waits on the person");
  await w.shot("project-tasks.png");
  // The find box narrows the list by the tasks' words.
  await b.type("#pp-find", "nothing like this");
  ok(/No task of this project matches/.test(await b.text("#pp-threads")), "words no task has leave none listed, and say so");
  await b.type("#pp-find", "started");
  ok(await b.evaluate(`!!document.querySelector('#pp-threads [data-task="${tid}"]')`), "words of its title find it");
  await b.type("#pp-find", "");
  // A row opens its task.
  await b.click(`#pp-threads [data-task="${tid}"]`);
  await b.until(`location.hash === "#task-${tid}"`, "the row to open its task", 10000);
  ok(true, "a task's row opens it");

  // The instructions show beside the list, and Edit opens the settings at them.
  await post(`/api/projects/${pid}/instructions`, { text: "Keep pages fast on phones." });
  await openPage();
  await b.until("/Keep pages fast on phones/.test(document.querySelector('#pp-instructions')?.textContent ?? '')", "the instructions on the page", 10000);
  ok(true, "the page shows the project's instructions");
  await b.click("#pp-instructions .pp-edit");
  await b.wait("#project-settings:not([hidden]) #ps-instructions-text", 10000);
  await b.until("document.activeElement?.id === 'ps-instructions-text'", "the instructions box to have the focus", 5000);
  ok(true, "Edit opens the project's settings with the instructions box in focus");
  await b.click("#ps-close");

  // The project's memory: empty at first; the person writes the index and a note, opens one, changes it, takes it away.
  ok(/Empty/.test(await b.text("#pp-memory")), "the memory is empty at first, and says what it is for", await b.text("#pp-memory"));
  await b.click("#pp-memory-new");
  await b.wait("#pp-memory-dialog #pp-memory-text", 10000);
  ok(await b.evaluate("document.querySelector('#pp-memory-name').value") === "MEMORY.md", "the first note offered is the index");
  await b.type("#pp-memory-text", "# Memory\n\n- [Pitfalls](pitfalls.md)\n");
  await b.click("#pp-memory-dialog-save");
  await b.wait('#pp-memory [data-memory="MEMORY.md"]', 10000);
  await b.click("#pp-memory-new");
  await b.wait("#pp-memory-dialog #pp-memory-name", 10000);
  await b.type("#pp-memory-name", "pitfalls.md");
  await b.type("#pp-memory-text", "# Pitfalls\n\nNever run the deploy twice.\n");
  await b.click("#pp-memory-dialog-save");
  await b.wait('#pp-memory [data-memory="pitfalls.md"]', 10000);
  const mem = await get(`/api/projects/${pid}/memory`);
  ok(mem.files.map((f) => f.name).join() === "MEMORY.md,pitfalls.md" && mem.files[1].about === "Pitfalls",
    "the notes written on the page are in the project's memory, the index first", JSON.stringify(mem.files));
  await w.shot("project-memory.png");
  await b.click('#pp-memory [data-memory="pitfalls.md"]');
  await b.until("/Never run the deploy twice/.test(document.querySelector('#pp-memory-read')?.innerText ?? '')", "the note to open whole", 10000);
  await b.click("#pp-memory-edit");
  await b.until("/Never run the deploy twice/.test(document.querySelector('#pp-memory-text')?.value ?? '')", "Edit to open its text", 10000);
  await b.type("#pp-memory-text", "# Pitfalls\n\nNever run the deploy twice. Back up first.\n");
  await b.click("#pp-memory-dialog-save");
  await waitFor(async () => /Back up first/.test((await get(`/api/projects/${pid}/memory/pitfalls.md`)).text), "the change to be saved", 10000);
  ok(true, "a note opened on the page is changed and saved");
  await b.click('#pp-memory [data-memory="pitfalls.md"]');
  await b.wait("#pp-memory-remove", 10000);
  await b.click("#pp-memory-remove");
  await w.answer("Take it away");
  await b.until(`!document.querySelector('#pp-memory [data-memory="pitfalls.md"]')`, "the note to go", 10000);
  ok((await get(`/api/projects/${pid}/memory`)).files.map((f) => f.name).join() === "MEMORY.md", "Take it away removes the note, and the index stays");

  // The jump box finds the project by its name.
  await w.open("overview");
  await b.type("#jump", w.project.name);
  await b.wait(`#jump-menu [data-command="${w.project.name}"]`, 5000);
  await b.click(`#jump-menu [data-command="${w.project.name}"]`);
  await b.until(`location.hash === "#project/${pid}"`, "the jump box to open the project's page", 10000);
  ok(true, "the jump box opens a project's page by its name");

  // With a coordinator on, the box tells it, and its conversation lists the project's tasks beside it.
  await post(`/api/projects/${pid}/coordinator`, { on: true });
  const lead = (await waitFor(async () => { const p = await project(); return p.lead_task > 0 && p; }, "the coordinator")).lead_task;
  await waitFor(async () => (await view(lead)).task.state === "idle", "the coordinator's first turn");
  await openPage();
  await b.until("document.querySelector('#pp-say')?.dataset.to === 'coordinator'", "the box to go to the coordinator", 10000);
  ok(!(await b.evaluate(`!!document.querySelector('#pp-threads [data-task="${lead}"]')`)), "the coordinator's own conversation is not listed among the tasks");
  ok(await b.evaluate("!!document.querySelector('#pp-lead-open')"), "the coordinator card opens its conversation");
  await w.shot("project-coordinator.png");
  const turns = (await view(lead)).turns.length;
  await b.type("#pp-say-text", "say heard from the project page");
  await b.click("#pp-say-send");
  await b.until(`location.hash === "#task-${lead}"`, "the coordinator's conversation to open", 10000);
  await waitFor(async () => { const v = await view(lead); return v.task.state === "idle" && v.turns.length > turns; }, "the coordinator's turn");
  ok(/heard from the project page/.test((await view(lead)).turns.at(-1).prompt), "what was written went to the coordinator");
  await b.wait(`#d-lead-project [data-task="${tid}"]`, 15000);
  ok(true, "beside the coordinator's conversation, its project's open tasks are listed");
  await w.shot("project-lead-details.png");
  await b.click("#d-lead-page");
  await b.until(`location.hash === "#project/${pid}"`, "the details to open the project's page", 10000);
  ok(true, "the coordinator's details open its project's page");

  // The pencil beside the name renames the project and gives it a one-line goal; the side column shows the new name.
  ok(await b.evaluate("!!document.querySelector('#pp-about-add')"), "with no goal, the head offers to say what the project is for");
  await b.click("#pp-rename");
  await b.wait("#pp-describe #pp-describe-name", 10000);
  await b.type("#pp-describe-name", "The shop");
  await b.type("#pp-describe-about", "Keep the shop's site fast and its prices right.");
  await b.click("#pp-describe-save");
  await b.until("document.querySelector('#pp-name')?.textContent === 'The shop'", "the new name on the page", 10000);
  ok(/Keep the shop's site fast/.test(await b.text("#pp-about")), "the goal shows under the name");
  ok(/The shop/.test(await b.text(`#projects .project-open[data-project="${pid}"]`)), "the side column shows the new name");
  const renamed = await project();
  ok(renamed.name === "The shop" && renamed.about === "Keep the shop's site fast and its prices right." && renamed.path === w.project.path,
    "the project is renamed and has its goal; its folder stays", JSON.stringify(renamed));
  await w.shot("project-renamed.png");

  // New tasks: the card opens the project's settings at its New tasks part; the model chosen there is what a task
  // started from the box runs with, and the card says it.
  ok(/Workroom's default/.test(await b.text("#pp-new-tasks")), "the New tasks card says new tasks run Workroom's default", await b.text("#pp-new-tasks"));
  await b.click("#pp-new-tasks .pp-edit");
  await b.wait("#ps-new-tasks #ps-new-model", 10000);
  await w.pick("#ps-new-model", "Sonnet");
  await b.click("#ps-new-save");
  await waitFor(async () => (await project()).task_model === "sonnet", "the project's model for new tasks");
  await b.click("#ps-close");
  await b.until("/sonnet/.test(document.querySelector('#pp-new-tasks-runs')?.textContent ?? '')", "the card to name the model", 10000);
  ok(true, "the card names the model the project's new tasks run with");
  // With the coordinator off again, the box starts a task.
  await post(`/api/projects/${pid}/coordinator`, { on: false });
  await b.until("document.querySelector('#pp-say')?.dataset.to === 'task'", "the box to start a task again", 10000);
  const before = new Set((await get("/api/state")).tasks.map((t) => t.id));
  await b.type("#pp-say-text", "say started with the project's model");
  await b.click("#pp-say-send");
  const fresh = await waitFor(async () => (await get("/api/state")).tasks.find((t) => !before.has(t.id) && t.project_id === pid), "the new task");
  ok((await view(fresh.id)).task.model === "sonnet", "a task started from the box runs with the project's model", (await view(fresh.id)).task.model);
  await waitFor(async () => (await view(fresh.id)).task.state !== "working", "its turn to end");
  await openPage();
  // A model saved earlier that the agent no longer offers is said in amber where it is chosen.
  await post(`/api/projects/${pid}/new-tasks`, { kind: "", model: "retired-model", effort: "" });
  await openPage();
  await b.click("#pp-new-tasks .pp-edit");
  await b.wait("#ps-new-tasks #ps-new-model-missing", 10000).catch(() => {});
  ok(/retired-model is not one of the models this agent offers now/.test(await b.text("#ps-new-tasks")),
    "a saved model the agent no longer offers is said in amber", await b.text("#ps-new-tasks"));
  await b.click("#ps-close");
  await post(`/api/projects/${pid}/new-tasks`, { kind: "", model: "sonnet", effort: "" });
  await openPage();

  // Pause, from the project's settings: the box gives way to a banner, Resume brings it back.
  await b.click("#pp-settings");
  await b.wait("#ps-pause #ps-pause-toggle", 10000);
  await b.click("#ps-pause-toggle");
  await w.answer("Pause");
  await waitFor(async () => (await project()).paused_ts > 0, "the project to be paused");
  await b.click("#ps-close");
  await b.wait('#pp-held[data-held="paused"]', 10000);
  ok(!(await b.evaluate("!!document.querySelector('#pp-say')")) && !(await b.evaluate("!!document.querySelector('#pp-new')")),
    "paused, the page has no box and no New task button, but a banner that says why");
  ok(/paused/.test(await b.text(`#projects .project-open[data-project="${pid}"]`)), "the side column marks the project paused");
  await w.shot("project-paused.png");
  await b.click("#pp-resume");
  await b.wait("#pp-say", 10000);
  ok((await project()).paused_ts === 0, "Resume on the banner resumes the project");

  // Archive: the project leaves the side column; its page offers Unarchive, which brings it back.
  await b.click("#pp-settings");
  await b.wait("#ps-pause #ps-archive-toggle", 10000);
  await b.click("#ps-archive-toggle");
  await w.answer("Archive");
  await waitFor(async () => (await project()).archived_ts > 0, "the project to be archived");
  await b.click("#ps-close");
  await b.until(`!document.querySelector('#projects .project-open[data-project="${pid}"]')`, "the project to leave the side column", 10000);
  await b.wait('#pp-held[data-held="archived"]', 10000);
  ok((await get("/api/state")).tasks.filter((t) => t.project_id === pid).every((t) => t.archived_ts > 0), "archiving archived the project's tasks");
  await w.shot("project-archived.png");
  await b.click("#pp-unarchive");
  await b.wait(`#projects .project-open[data-project="${pid}"]`, 10000);
  ok((await project()).archived_ts === 0, "Unarchive on the banner brings the project back to the side column");
  await waitFor(async () => (await get("/api/state")).tasks.filter((t) => t.project_id === pid).every((t) => t.archived_ts === 0), "the project's tasks to come back", 10000);
  ok(/is back, with/.test(await b.text("#toast-text")), "and brings back the tasks it took along, and says so", await b.text("#toast-text"));

  // Files, as a Claude project's Context tab: the tab beside Tasks; a file chosen with Add files and one dropped on
  // the list are kept for every task of the project; one is downloaded and one taken away.
  await b.click("#pp-tab-files");
  await b.until(`location.hash === "#project/${pid}/files"`, "the Files tab to open", 10000);
  await b.wait("#pp-files", 10000);
  ok(/No file yet/.test(await b.text("#pp-files")), "with no file, the Files tab says what it is for", await b.text("#pp-files"));
  await b.evaluate(`(() => {
    const dt = new DataTransfer(); dt.items.add(new File(['# Brief\\n\\nShip it by Friday.\\n'], 'brief.md', { type: 'text/markdown' }));
    const input = document.querySelector('#pp-files-input'); input.files = dt.files;
    input.dispatchEvent(new Event('change', { bubbles: true }));
  })()`);
  await b.wait('#pp-files [data-file="brief.md"]', 10000);
  await b.evaluate(`(() => {
    const dt = new DataTransfer(); dt.items.add(new File(['name,kind\\nfern,plant\\n'], 'plants.csv', { type: 'text/csv' }));
    const at = document.querySelector('#pp-files');
    at.dispatchEvent(new DragEvent('dragover', { dataTransfer: dt, bubbles: true, cancelable: true }));
    at.dispatchEvent(new DragEvent('drop', { dataTransfer: dt, bubbles: true, cancelable: true }));
  })()`);
  await b.wait('#pp-files [data-file="plants.csv"]', 10000);
  const kept = await get(`/api/projects/${pid}/files`);
  ok(kept.files.map((f) => f.name).join(",") === "brief.md,plants.csv" && kept.files.every((f) => f.by === "person" && f.text),
    "a file chosen with Add files and one dropped on the list are the project's files, added by the person", JSON.stringify(kept.files));
  ok(/added by you/.test(await b.text('#pp-files [data-file="brief.md"]')), "each row says who added it");
  await w.shot("project-files.png");
  // Download builds the file from what the server sends; the link it clicks names the file.
  await b.evaluate(`window.__downloaded = null; document.addEventListener('click', (e) => { const a = e.target.closest && e.target.closest('a[download]'); if (a) { window.__downloaded = a.download; e.preventDefault(); } }, true)`);
  await b.click('#pp-files [data-file="brief.md"] .pp-file-download');
  await b.until("window.__downloaded === 'brief.md'", "the download of brief.md", 10000);
  ok(true, "Download hands the file over by its name");
  await b.click('#pp-files [data-file="plants.csv"] .pp-file-remove');
  await w.answer("Take it away");
  await b.until(`!document.querySelector('#pp-files [data-file="plants.csv"]')`, "the file to go", 10000);
  ok((await get(`/api/projects/${pid}/files`)).files.map((f) => f.name).join(",") === "brief.md", "a file taken away is gone from the project's files");
  // Settings, beside Tasks and Files: every part of the project's settings, each opening its window there, and where
  // each value comes from.
  await b.click("#pp-tab-settings");
  await b.wait("#pp-settings-parts [data-part=rules]", 10000);
  await b.wait("#pp-levels [data-level-key='new_work']", 10000);
  const parts = await b.evaluate("[...document.querySelectorAll('#pp-settings-parts [data-part]')].map((e) => e.dataset.part)");
  ok(["instructions", "new-tasks", "rules", "network", "setup", "check", "made", "after", "pause"].every((k) => parts.includes(k)),
    "the project's Settings tab lists every part of its settings", JSON.stringify(parts));
  // Where its values come from is the tab's first card: which agent new work runs as, then only what is changed from
  // Workroom's defaults, each with where it comes from; the default login's program, which the first line answers, is
  // not listed again; a long value is cut short on its row (all of it on hover), and nothing runs off the side.
  const card = await b.evaluate(`(() => { const c = document.querySelector('#pp-levels'); const rows = [...c.querySelectorAll('[data-level-key]')];
    const prog = c.querySelector("[data-level-key='agent.program'] [title]");
    return { first: c.compareDocumentPosition(document.querySelector('#pp-settings-parts')) === Node.DOCUMENT_POSITION_FOLLOWING,
      keys: rows.map((r) => r.dataset.levelKey), changed: [...c.querySelectorAll('#pp-levels-list [data-level-key]')].map((r) => r.dataset.levelKey),
      badge: c.querySelector("#pp-levels-list [data-level-key='agent.program'] [data-badge]")?.textContent ?? "",
      cut: prog ? prog.scrollWidth > prog.clientWidth && prog.title.length > 20 : false, fits: c.scrollWidth <= c.clientWidth + 1 }; })()`);
  ok(card.first && card.keys[0] === "new_work" && !card.keys.includes("agent.kind") && card.changed.includes("agent.program") && /Set at start/.test(card.badge)
    && card.cut && card.fits,
    "the Settings tab starts with where its values come from: who new work runs as, then what is changed and by whom, long values cut short", JSON.stringify(card));
  await b.click("#pp-levels-list [data-level-key='agent.program'] [data-levels-toggle]");
  await b.wait("#pp-levels-list [data-level-key='agent.program'] [data-level='computer'][data-on]", 5000);
  ok(await b.evaluate("document.querySelector(\"#pp-levels-list [data-level-key='agent.program'] [data-levels-toggle]\").getAttribute('aria-expanded') === 'true' && !document.querySelector(\"#pp-levels-list [data-level-key='agent.program'] button[data-level='computer']\")"),
    "opening a row shows every level with this computer's in use; a value given where Workroom is started has no place to change it on the page");
  await w.shot("project-settings-levels.png");
  await b.click("#pp-settings-parts [data-part=rules]");
  await b.wait("#project-settings:not([hidden]) #ps-body [data-section=rules]", 10000);
  ok(await b.evaluate("location.hash.endsWith('/settings') && !document.querySelector('#project-settings').hidden"), "a part opens the project's settings there");
  await b.click("#ps-close");
  await b.click("#pp-tab-tasks");
  await b.wait("#pp-threads", 10000);

  // With a project and a task that has run, the Overview no longer shows the way in.
  await b.evaluate("location.hash = '#overview'");
  await b.wait("#overview-sum", 10000); await b.settle();
  ok(!(await b.evaluate("!!document.querySelector('#getting-started')")), "once a project has a task that ran, the getting-started steps are gone from the Overview");
  await openPage();
  // Add a project, opened before the page has read its projects: it starts on New folder until the projects are read.
  const code = `${w.base}/code/notes`; fs.mkdirSync(code, { recursive: true });
  git(code, "init", "-q", "-b", "trunk"); fs.writeFileSync(`${code}/notes.md`, "# x\n");
  git(code, "add", "-A"); git(code, "commit", "-q", "-m", "first");
  // From this load on, every reading of the projects (the page's own and those a live event asks for) stands held back
  // until the test lets it go, and every one is kept, not only the last: `letReadsGo` lets them all go. `__reads` counts
  // the readings asked for, before each waits.
  const hold = `(() => { const real = window.fetch.bind(window); const held = [];
    window.letReadsGo = () => { held.splice(0).forEach((go) => go()); };
    window.__reads = 0; window.__searches = 0;
    window.fetch = (u, o) => { const where = String(u);
      if (where.includes('/api/projects/scan')) window.__searches++;
      if (!where.includes('/api/state')) return real(u, o);
      window.__reads++;
      return new Promise((yes) => { held.push(() => real(u, o).then(yes)); }); }; })()`;
  // Put in before the load, as pages-everyday-work.mjs and pages-backup-code.mjs put theirs in; then the page loads again.
  const { identifier: held } = await b.send("Page.addScriptToEvaluateOnNewDocument", { source: hold });
  const opens = async () => {
    await b.reload("!!document.querySelector('#project-new')");
    await b.click("#project-new"); await b.wait("#project-dialog:not([hidden]) #project-picker", 5000);
  };
  // Lets the answer go, and waits until the page has taken it: the project is in the side column then.
  const letGo = async () => {
    await b.until("window.__reads > 0", "the projects to be asked for");
    await b.evaluate("window.letReadsGo(); 1");
    await b.wait(`#projects .project-open[data-project="${pid}"]`, 20000); await b.settle();
  };
  const tabNow = () => b.evaluate("document.querySelector('#project-picker [role=tab][aria-selected=true]')?.dataset.pick");
  await opens();
  ok(await tabNow() === "new", "Add a project before the projects are read starts on New folder", await tabNow());
  await letGo();
  ok(await tabNow() === "found" && await b.evaluate("window.__searches") === 1, "a code project read a moment later moves the picker to the code projects found, and they are looked for once", await tabNow());
  const name = "#project-picker [data-role=name]";
  for (const [what, tab, does] of [
    ["a press into the box of a name", "new", () => b.click(name)],
    ["a name begun", "new", () => b.type(name, "field-notes")],
    ["a tab picked", "clone", () => b.click("#project-picker [data-pick=clone]")],
  ]) {
    await opens(); await does(); await letGo();
    ok(await tabNow() === tab && (what !== "a name begun" || await b.evaluate(`document.querySelector(${JSON.stringify(name)}).value`) === "field-notes"),
      `${what} keeps the tab and what is in it when the projects are read`, await tabNow());
  }
  // With the dialog closed again, the projects that come in set off no search of the home folder.
  await opens(); await b.click("#project-cancel"); await letGo();
  ok(await b.evaluate("window.__searches") === 0, "with the dialog closed, projects read a moment later set off no search", `${await b.evaluate("window.__searches")} searches`);
  await b.send("Page.removeScriptToEvaluateOnNewDocument", { identifier: held });
  // On a phone the page fits its width.
  await b.viewport(390, 844);
  await b.settle();
  ok(await w.fits(), "on a phone the project's page is no wider than the screen");
  await w.shot("project-phone.png");
  await b.viewport(0, 0);
} catch (e) { await w.done(e); }
await w.done();
