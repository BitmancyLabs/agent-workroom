// Adding a folder of everyday files, not code (issue 253): a folder in Dropbox is no risk, since Workroom keeps the
// folder's history in its own data folder and writes nothing into it; a large video is named; and the history leaves
// out what the system and office programs leave beside the files (.DS_Store, a Word lock file). No git word is shown.
// fits: crates/workroom/web-app/src/task/Review.tsx
//   node pages-folders.mjs WORKROOM [PICTURE-FOLDER]
import { docx, xlsx } from "./documents.mjs";
import { FITS, git, startWorkroom, waitFor } from "./kitpage.mjs";
import fs from "node:fs";

const w = await startWorkroom("pages-folders");
const { b, ok, get, post } = w;

try {
  const notes = `${w.base}/Dropbox/field-notes`;
  fs.mkdirSync(notes, { recursive: true });
  fs.writeFileSync(`${notes}/chapter-one.md`, "It rained.\n");
  fs.writeFileSync(`${notes}/.DS_Store`, "x");
  fs.writeFileSync(`${notes}/~$chapter-two.docx`, "x");
  fs.writeFileSync(`${notes}/chapter-two.docx`, "x");
  const video = fs.openSync(`${notes}/interview.mov`, "w"); fs.ftruncateSync(video, 60 << 20); fs.closeSync(video);

  await w.open("tasks");
  await b.type("#project-path", notes); await b.click("#project-add");
  await b.wait("#project-check:not([hidden]) [data-check=files]", 10000);
  ok(!(await b.evaluate("!!document.querySelector('#pc-body [data-check=sync]')")) && !/\b(git|commit|branch|repository)\b/i.test(await b.text("#pc-body")),
    "a folder in Dropbox is no risk now, and the check says nothing of git", await b.text("#pc-body"));
  ok(/interview\.mov \(60 MB\)/.test(await b.text("#pc-body [data-check='large files']")), "a large video is named, with its size", await b.text("#pc-body"));
  ok(/^3 files/.test(await b.text("#pc-body [data-check=files] td")) && /\.DS_Store/.test(await b.text("#pc-body [data-check=files]")),
    "the count leaves out the system's and office programs' leftovers, and says so", await b.text("#pc-body [data-check=files]"));
  await w.shot("add-project-synced.png");
  ok(await b.text("#pc-add") === "Add project", "it is added with the plain Add project button", await b.text("#pc-add"));
  await b.click("#pc-add");
  await b.until("document.querySelector('#project-check').hidden", "the project to be added", 20000);
  const kept = fs.readdirSync(`${w.base}/data/history`).find((n) => n.endsWith(".git"));
  const tracked = git(notes, `--git-dir=${w.base}/data/history/${kept}`, `--work-tree=${notes}`, "ls-files").trim().split("\n");
  ok(!fs.existsSync(`${notes}/.git`) && JSON.stringify(tracked) === JSON.stringify(["chapter-one.md", "chapter-two.docx", "interview.mov"]),
    "nothing is written into the folder, and its history leaves .DS_Store and the Word lock file out", tracked.join(", "));

  // A task on the folder, kept from its page as a person does: the buttons and the confirm say what they do without
  // git words, and the agent's new file lands in the folder beside an edit the person made meanwhile.
  const pid = (await get("/api/state")).projects.find((p) => p.path === notes).id;
  await b.until(`!!document.querySelector('[data-project="${pid}"] .p-base')`, "the folder in the projects table");
  ok(await b.text(`[data-project="${pid}"] .p-base`) === "kept by Workroom", "the projects table names no base branch for the folder", await b.text(`[data-project="${pid}"]`));
  const id = (await post("/api/tasks", { project_id: pid, title: "Summary", prompt: "writenow summary.md It rained twice." })).id;
  await b.goto(`${w.url}#task-${id}`);
  await b.wait(`#t-key[data-id="${id}"]`, 20000);
  await b.wait(".chat-empty", 10000);
  ok(/its own copy of your folder/.test(await b.text(".chat-empty")) && !/\b(git|branch|commit|repository)\b/i.test(await b.text(".chat-empty")),
    "before it starts, the task says the agent gets its own copy of the folder, with no git word", await b.text(".chat-empty"));
  await post(`/api/tasks/${id}/start`);
  await waitFor(async () => (await get(`/api/tasks/${id}`)).task.state === "idle", "the task's turn to end");
  fs.writeFileSync(`${notes}/chapter-one.md`, "It rained. Then it snowed.\n");
  await b.goto(`${w.url}#task-${id}`);
  await b.wait(`#t-key[data-id="${id}"]`, 20000);
  await b.until("!document.querySelector('#act-merge').hidden", "Keep to be offered");
  await b.until("/Saved this turn's work/.test(document.querySelector('#stream').textContent)", "the turn's save to be said");
  ok(!/\b(git|branch|commit(ted)?|worktree|diff)\b/i.test(await b.text("#stream")) && /^Changes/m.test(await b.text("#d-status")),
    "the conversation says the turn's work was saved, without a commit or branch, and the details say changes, not diff", `${await b.text("#stream")} | ${await b.text("#d-status")}`);
  const hand = await get(`/api/tasks/${id}/publish`);
  ok(hand.offered === false && /Keep the work/.test(hand.why) && !(await b.evaluate("!!document.querySelector('#fin-push, #fin-draft-pr')")),
    "a folder's task is not offered Push branch or Open draft PR: Keep is how its work lands", JSON.stringify(hand));
  ok(await b.text("#act-merge") === "Keep the work" && await b.text("#act-update") === "Bring in my newest files"
    && !/\b(git|branch|merge|worktree)\b/i.test(await b.text("#details")),
    "the task's buttons say Keep the work and Bring in my newest files, and its details name no branch or base", `${await b.text("#act-merge")} | ${await b.text("#act-update")} | ${await b.text("#details")}`);
  await b.click("#act-merge");
  await b.wait("[data-slot=alert-dialog-content]", 10000);
  const asked = await b.text("[data-slot=alert-dialog-content]");
  ok(/Keep this task's work\?/.test(asked) && /stay as you left them/.test(asked) && !/\b(git|commit|branch|merge)\b/i.test(asked),
    "the confirm asks to keep the work, says the person's own changes stay, and has no git word", asked);
  await w.shot("kept-folder-confirm.png");
  await w.answer("Keep the work");
  await b.until("document.querySelector('#t-state').textContent === 'in the project'", "the work to be kept");
  ok(fs.readFileSync(`${notes}/summary.md`, "utf8").trim() === "It rained twice." && fs.readFileSync(`${notes}/chapter-one.md`, "utf8") === "It rained. Then it snowed.\n"
    && !fs.existsSync(`${notes}/.git`),
    "the agent's file is in the folder, the person's edit made meanwhile is kept, and still nothing of git is in the folder");

  // Both the person and the agent change the same file: the person is asked which version to keep, and keeps both,
  // the agent's beside theirs. Then they change their mind and undo the keep from the task's page.
  const id2 = (await post("/api/tasks", { project_id: pid, title: "Rewrite", prompt: "writenow chapter-one.md It poured." })).id;
  await post(`/api/tasks/${id2}/start`);
  await waitFor(async () => (await get(`/api/tasks/${id2}`)).task.state === "idle", "the second task's turn to end");
  fs.writeFileSync(`${notes}/chapter-one.md`, "It rained, then it hailed.\n");
  await b.goto(`${w.url}#task-${id2}`);
  await b.wait(`#t-key[data-id="${id2}"]`, 20000);
  await b.until("!document.querySelector('#act-merge').hidden", "Keep to be offered on the second task");
  await b.click("#act-merge");
  await b.wait("[data-slot=alert-dialog-content]", 10000);
  await w.answer("Keep the work");
  await b.wait("#choose-versions [data-file='chapter-one.md']", 10000);
  const chooser = await b.text("#choose-versions");
  ok(/both changed this file/.test(chooser) && /saves the agent's beside it/.test(chooser) && !/\b(git|commit|branch|merge|conflict)\b/i.test(chooser)
    && await b.evaluate("document.querySelector('#choose-versions [data-pick=both]').getAttribute('aria-pressed') === 'true'"),
    "the person is asked which version of the file to keep, Both chosen at first, in words without git", chooser);
  ok(fs.readFileSync(`${notes}/chapter-one.md`, "utf8") === "It rained, then it hailed.\n", "nothing in the folder changed while they choose");
  await w.shot("kept-folder-choose.png");
  await b.click("#choose-versions [data-pick=mine]");
  await b.click("#choose-versions [data-pick=both]");
  await w.answer("Keep the work");
  await b.until("document.querySelector('#t-state').textContent === 'in the project'", "the second task's work to be kept");
  const copy = `${notes}/chapter-one (agent's version).md`;
  ok(fs.readFileSync(`${notes}/chapter-one.md`, "utf8") === "It rained, then it hailed.\n" && fs.existsSync(copy)
    && fs.readFileSync(copy, "utf8").trim() === "It poured.",
    "keeping both, the person's file stays where it is and the agent's is saved beside it");

  await b.until("!document.querySelector('#act-unkeep').hidden", "Undo keeping to be offered");
  await b.click("#act-unkeep");
  await b.wait("[data-slot=alert-dialog-content]", 10000);
  const undoAsk = await b.text("[data-slot=alert-dialog-content]");
  ok(/back out of your folder/.test(undoAsk) && /What you changed since stays/.test(undoAsk) && !/\b(git|commit|branch|merge|revert)\b/i.test(undoAsk),
    "Undo keeping asks first, says the person's later changes stay, and has no git word", undoAsk);
  await w.answer("Undo");
  await b.until("document.querySelector('#t-state').textContent !== 'in the project'", "the keep to be undone");
  ok(!fs.existsSync(copy) && fs.readFileSync(`${notes}/chapter-one.md`, "utf8") === "It rained, then it hailed.\n"
    && fs.readFileSync(`${notes}/summary.md`, "utf8").trim() === "It rained twice." && !fs.existsSync(`${notes}/.git`),
    "undone, the agent's copy leaves the folder, the person's file and the first task's work stay");
  await b.until("!document.querySelector('#act-merge').hidden", "Keep to be offered again after the undo");
  ok(true, "the task can be kept again after the undo");

  // A Word document and an Excel workbook the agent changed: Review & finish shows the paragraphs and the cells that
  // changed, not a diff of zipped files, so a person who never opens a diff reads what they would keep.
  fs.writeFileSync(`${notes}/letter.docx`, docx([{ h: 1, text: "Our fence" }, "Dear neighbour,", "The fence is ours.", { row: ["Paint", "Who"] }, { row: ["Green", "Sam"] }, "Thanks, Sam"]));
  fs.writeFileSync(`${notes}/budget.xlsx`, xlsx([["Item", "Cost", "Due"], ["Rent", 1200, { day: 46392 }], ["Food", 300]]));
  const id3 = (await post("/api/tasks", { project_id: pid, title: "Letter and budget", prompt: "say I will read them." })).id;
  await post(`/api/tasks/${id3}/start`);
  await waitFor(async () => (await get(`/api/tasks/${id3}`)).task.state === "idle", "the third task's first turn to end");
  const copyOf = (await get(`/api/tasks/${id3}`)).task.worktree;
  fs.writeFileSync(`${copyOf}/letter.docx`, docx([{ h: 1, text: "Our fence" }, "Dear neighbour,", "The fence is ours.", "Shall we paint it together?", { row: ["Paint", "Who"] }, { row: ["Green", "Sam"] }, { row: ["Brush", "You"] }, "Thanks, Sam"]));
  fs.writeFileSync(`${copyOf}/budget.xlsx`, xlsx([["Item", "Cost", "Due"], ["Rent", 1250, { day: 46392 }], ["Power", 90], ["Food", 300]]));
  await post(`/api/tasks/${id3}/prompt`, { text: "say Done." });
  await waitFor(async () => (await get(`/api/tasks/${id3}/diff`)).files?.length === 2, "the changed document and workbook to be in the work");
  await b.goto(`${w.url}#task-${id3}`);
  await b.wait(`#t-key[data-id="${id3}"]`, 20000);
  await b.click("[data-tab=changes]");
  await b.wait("#rv-files [data-file='letter.docx']", 10000);
  // Both files are drawn as words and cells, so the first is open by itself and there are no lines to count.
  await b.wait("#preview[data-preview=sheets] [data-sheet=Budget] table", 10000);
  // It stands in sight: the file comes before the Finish bar and the summary, and its top is in the window.
  const order = await b.evaluate(`(() => { const g = document.querySelector('.rv-grid'), f = document.querySelector('.finish-bar'), t = document.querySelector('.rv-top');
    const before = (x, y) => !!(x.compareDocumentPosition(y) & Node.DOCUMENT_POSITION_FOLLOWING);
    return [before(g, f), before(f, t), document.querySelector('#preview').getBoundingClientRect().top < innerHeight]; })()`);
  ok(order[0] && order[1] && order[2], "with only files drawn as words and cells, the file opens in sight: it stands before the Finish bar and the summary, and its top is in the window",
    JSON.stringify(order));
  ok(await b.text("#rv-file") === "budget.xlsx" && await b.text("#rv-lines") === "",
    "with only files drawn as words and cells, the first opens by itself and no lines are counted", await b.text("#rv-file"));
  await b.click("#rv-files [data-file='letter.docx']");
  await b.wait("#preview[data-preview=document] .preview-doc", 10000);
  const letter = await b.text("#preview");
  ok(/2 paragraphs added, 0 taken out/.test(letter) && await b.text("#preview .preview-doc p.add") === "Shall we paint it together?"
    && !/word\/document\.xml|Binary/i.test(letter) && await b.text("#rv-files [data-file='letter.docx']") === "letter.docx",
    "a changed Word document shows its paragraphs, the one the agent added marked, and the file list counts no lines for it", letter);
  const rows = await b.evaluate(`[...document.querySelectorAll("#preview .preview-doc table tr")].map((r) => (r.className || "same") + ":" + [...r.cells].map((c) => c.textContent).join("|"))`);
  ok(await b.text("#preview .preview-doc [role=heading]") === "Our fence" && rows.join() === "same:Paint|Who,same:Green|Sam,add:Brush|You",
    "its heading stands out, and its table is a table with the added row marked", rows);
  await w.shot("kept-folder-document.png");
  await b.click("#rv-files [data-file='budget.xlsx']");
  await b.wait("#preview[data-preview=sheets] [data-sheet=Budget] table", 10000);
  const sheet = await b.text("#preview");
  ok(/2 rows changed/.test(sheet) && await b.evaluate("document.querySelector('#preview td.changed').textContent") === "12501200"
    && await b.evaluate("document.querySelector('#preview td.changed .was').textContent") === "1200"
    && await b.evaluate("document.querySelector('#preview tr.add').textContent") === "3Power90"
    && await b.evaluate("document.querySelectorAll('#preview tr.changed, #preview tr.add, #preview tr.del').length") === 2,
    "a changed spreadsheet shows its cells, the changed one saying what it was and the added row marked, the rows below it not", sheet);
  ok(/2027-01-05/.test(sheet) && !/46392/.test(sheet), "a cell that holds a day shows the day, not Excel's number for it", sheet);
  await w.shot("kept-folder-sheet.png");

  // A name of a changed file at the top opens that file here, without a press in the list.
  await b.evaluate(`document.querySelector("#rv-short [data-short='letter.docx']").focus()`);
  await b.key("Enter");
  await b.wait("#preview[data-preview=document] .preview-doc", 10000);
  ok(await b.text("#rv-file") === "letter.docx", "a name in the 'Edited' box opens that file in Review", await b.text("#rv-file"));
  const shown = await b.evaluate(`(() => { const d = document.querySelector('.rv-diff').getBoundingClientRect().top, tabs = document.querySelector('.details > .tabs').getBoundingClientRect().bottom;
    return [d >= 0 && d <= innerHeight / 2, document.querySelector('#rv-file').getBoundingClientRect().top >= tabs]; })()`);
  ok(shown[0] && shown[1], "pressing a name in the 'Edited' box brings the shown file into sight, clear of the row of tabs", JSON.stringify(shown));

  // All files, chosen by the person, stays chosen: not the first file, and not by itself again after a further turn.
  await b.click("#rv-files > button:first-child");
  await b.gone("#preview", 10000);
  ok(await b.evaluate("document.querySelector('#rv-files > button:first-child').className.includes('on')"),
    "All files is chosen when the person presses it", await b.text("#rv-files"));
  await post(`/api/tasks/${id3}/prompt`, { text: "say Done." });
  await waitFor(async () => (await get(`/api/tasks/${id3}`)).task.state === "idle", "the third task's turn to end");
  await b.wait("#rv-files [data-file='letter.docx']", 10000);
  ok(!(await b.evaluate("!!document.querySelector('#preview')"))
    && await b.evaluate("document.querySelector('#rv-files > button:first-child').className.includes('on')"),
    "All files stays chosen and no file is open after a further turn", await b.text("#rv-file"));

  // A file with lines beside them: the sum of lines is there again, and the list is what is shown.
  fs.writeFileSync(`${copyOf}/notes.txt`, "a note\n");
  await post(`/api/tasks/${id3}/prompt`, { text: "say Done again." });
  await waitFor(async () => (await get(`/api/tasks/${id3}/diff`)).files?.length === 3, "the third file to be in the work");
  // The page loaded again, so that All files is what a fresh Review shows and not what was pressed above.
  await b.reload("!!document.querySelector('#t-key')");
  await b.click("[data-tab=changes]");
  await b.wait("#rv-files [data-file='notes.txt']", 10000);
  ok(!(await b.evaluate("!!document.querySelector('#preview')"))
    && await b.evaluate("document.querySelector('#rv-files > button:first-child').className.includes('on')")
    && !!(await b.text("#rv-lines")),
    "a file with lines beside them, the list of all files is what is shown and the lines added are counted", await b.text("#rv-lines"));
  ok(await b.evaluate(`(() => { const a = document.querySelector('.finish-bar'), g = document.querySelector('.rv-grid');
    return !!(a.compareDocumentPosition(g) & Node.DOCUMENT_POSITION_FOLLOWING) && !document.querySelector('#preview'); })()`),
    "a file with lines beside them, the summary and the Finish bar stand before the list, as before, and no file opens by itself");

  // At a phone's width the name of the file and the Save button both stay inside the head of the shown file.
  await b.viewport(390, 844, true);
  await b.click("#rv-files [data-file='budget.xlsx']");
  await b.wait("#preview[data-preview=sheets] [data-sheet=Budget] table", 10000);
  const inside = await b.evaluate(`(() => { const h = document.querySelector('.rv-diff-head').getBoundingClientRect().right;
    return [...document.querySelectorAll('.rv-diff-head *')].every((c) => c.getBoundingClientRect().right <= h + 1); })()`);
  ok(inside, "at a phone's width nothing of the shown file's head runs past its right edge", String(inside));

  // Choosing a step's word and keeping the work in a plain folder: no git words, and the dialog says what happens next.
  await b.viewport();
  await post("/api/orgs/default/agents", { name: "Field writer", kind: "claude", instructions: "Write it." });
  await post("/api/orgs/default/workflows", { text: [
    "schema: 1", "id: checked", "name: Checked", "start: todo", "", "steps:",
    "  - id: todo", "    name: To do", "    category: backlog",
    "  - id: build", "    name: Building", "    category: active", "    agent: field-writer", "    on:", "      enter: [start_agent]", "      turn_end: [use_outcome]", "    outcomes:", "      done: wait",
    "  - id: wait", "    name: Waiting for me", "    category: waiting", "    on:", "      enter: [wait_for_person]", "    outcomes:", "      approve: approved", "      needs-work: build",
    "  - id: approved", "    name: Approved", "    category: done", "",
  ].join("\n") });
  const noGit = (s) => !/\b(merge|branch|main)\b/i.test(s) && !/\bFinish\b/.test(s);
  const id4 = (await post("/api/tasks", { project_id: pid, title: "Field note", prompt: "writenow field.txt done\nsay OUTCOME: done", workflow: "checked" })).id;
  await post(`/api/tasks/${id4}/move`, { step: "build" });
  await waitFor(async () => { const v = await get(`/api/tasks/${id4}`); return v.task.step === "wait" && v.task.state === "idle" && !v.workflow.busy; }, "the item to wait for the person");
  await b.goto(`${w.url}#task-${id4}`);
  await b.wait("#t-flow [data-outcome='needs-work']", 20000);
  const nw = await b.text("#t-flow [data-outcome='needs-work']");
  ok(/needs work/.test(nw) && !/needs-work/.test(nw), "the needs-work button shows words, with data-outcome kept", nw);
  await b.click("#t-flow [data-outcome='needs-work']");
  await b.wait("[data-slot=dialog-content]", 10000);
  await b.until("/where Field writer works on it next/.test(document.querySelector('[data-slot=dialog-content]')?.textContent ?? '')", "the agent's name in the window", 10000);
  const nwDlg = await b.text("[data-slot=dialog-content]");
  ok(/where Field writer works on it next/.test(nwDlg) && /What should Field writer do\?/.test(nwDlg) && !/field-writer/.test(nwDlg)
    && /\(optional\)/.test(nwDlg) && !/as if the step/.test(nwDlg),
    "needs-work's window names the step's agent, says what happens next and takes an optional note", nwDlg);
  await b.evaluate(`[...document.querySelectorAll('[data-slot=dialog-content] button')].find((e) => e.textContent.trim() === 'Cancel').click()`);
  await b.gone("[data-slot=dialog-content]", 10000);
  await b.click("#t-flow [data-outcome='approve']");
  await b.wait("[data-slot=dialog-content]", 10000);
  const apDlg = await b.text("[data-slot=dialog-content]");
  ok(/The workflow ends in Approved\./.test(apDlg) && /A note for the record \(optional\)/.test(apDlg),
    "approve's window says the workflow ends and asks for a note for the record", apDlg);
  await b.click("#t-flow-choose");
  await b.wait("[data-slot=alert-dialog-content]", 10000);
  await w.answer("Not yet");
  await b.until("!!document.querySelector('#t-state[data-finish-left]') && /Keep the work/.test(document.querySelector('#t-flow-why')?.textContent ?? '')", "the item's page to show Keep the work", 15000);
  const plainWords = [await b.text("#t-state"), await b.text("#t-note"), await b.text("#t-flow-why")].join(" | ");
  ok(/Keep the work|keep its work/.test(plainWords) && noGit(plainWords),
    "the item's state, note and workflow line say Keep the work with no merge, branch, main or Finish", plainWords);
  await b.goto(`${w.url}#board?project=${pid}&workflow=checked&card=${id4}`);
  await b.wait(`#card-panel[data-card-panel="${id4}"] #cp-finish`, 20000);
  await b.until(`/Keep the work/.test(document.querySelector('#card-panel header')?.textContent ?? '')`, "the panel header to say Keep the work", 15000);
  const cpHead = await b.text("#card-panel header"), cpFin = await b.text("#cp-finish");
  ok(/Keep the work/.test(cpHead) && noGit(cpHead) && /Keep the work/.test(cpFin) && noGit(cpFin),
    "the board panel's header and button say Keep the work with no merge, branch, main or Finish", `${cpHead} | ${cpFin}`);
  await b.until(`/Keep the work/.test(document.querySelector('[data-card="${id4}"]')?.textContent ?? '')`, "the board card to say Keep the work", 15000);
  const cardText = await b.text(`[data-card="${id4}"]`);
  ok(/Keep the work/.test(cardText) && noGit(cardText), "the board card says Keep the work with no merge, branch, main or Finish", cardText);
  await b.key("Escape");
  await w.open("needs");
  const need = `#needs-list [data-task="${id4}"]`;
  await b.wait(`${need}[data-finish-left]`, 15000);
  const needText = await b.text(need);
  ok(/Keep the work/.test(needText) && noGit(needText), "the card in Needs you says Keep the work with no merge, branch, main or Finish", needText);
  const id5 = (await post("/api/tasks", { project_id: pid, title: "Second field note", prompt: "writenow field2.txt done\nsay OUTCOME: done", workflow: "checked" })).id;
  await post(`/api/tasks/${id5}/move`, { step: "build" });
  await waitFor(async () => { const v = await get(`/api/tasks/${id5}`); return v.task.step === "wait" && v.task.state === "idle" && !v.workflow.busy; }, "the second item to wait for the person");
  await b.viewport(390, 844, true);
  await b.goto(`${w.url}#task-${id5}`);
  await b.wait("#t-flow [data-outcome='approve']", 20000);
  await b.click("#t-flow [data-outcome='approve']");
  await b.wait("[data-slot=dialog-content]", 10000);
  ok(await b.evaluate(FITS), "at 390x844 approve's window fits inside the window");
  await b.key("Escape");
  await b.viewport();
} catch (e) { await w.done(e); }
await w.done();
