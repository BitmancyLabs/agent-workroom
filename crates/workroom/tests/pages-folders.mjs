// Adding a folder of everyday files, not code (issue 253): a folder in Dropbox is no risk, since Workroom keeps the
// folder's history in its own data folder and writes nothing into it; a large video is named; and the history leaves
// out what the system and office programs leave beside the files (.DS_Store, a Word lock file). No git word is shown.
//   node pages-folders.mjs WORKROOM [PICTURE-FOLDER]
import { git, startWorkroom, waitFor } from "./kitpage.mjs";
import fs from "node:fs";
import zlib from "node:zlib";

// A zip of the given files, deflated, as Word and Excel write them (CRC-32 by hand: older Node has no zlib.crc32).
const CRC = Array.from({ length: 256 }, (_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; return c >>> 0; });
const crc32 = (b) => { let c = 0xffffffff; for (const x of b) c = CRC[(c ^ x) & 0xff] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; };
function zipOf(files) {
  const parts = [], central = [];
  let at = 0;
  for (const [name, text] of Object.entries(files)) {
    const raw = Buffer.from(text), packed = zlib.deflateRawSync(raw), n = Buffer.from(name);
    const head = Buffer.alloc(30); head.writeUInt32LE(0x04034b50, 0); head.writeUInt16LE(20, 4); head.writeUInt16LE(8, 8);
    head.writeUInt32LE(crc32(raw), 14); head.writeUInt32LE(packed.length, 18); head.writeUInt32LE(raw.length, 22); head.writeUInt16LE(n.length, 26);
    const c = Buffer.alloc(46); c.writeUInt32LE(0x02014b50, 0); c.writeUInt16LE(20, 4); c.writeUInt16LE(20, 6); c.writeUInt16LE(8, 10);
    c.writeUInt32LE(crc32(raw), 16); c.writeUInt32LE(packed.length, 20); c.writeUInt32LE(raw.length, 24); c.writeUInt16LE(n.length, 28); c.writeUInt32LE(at, 42);
    parts.push(head, n, packed); central.push(c, n); at += 30 + n.length + packed.length;
  }
  const cd = Buffer.concat(central), end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0); end.writeUInt16LE(central.length / 2, 8); end.writeUInt16LE(central.length / 2, 10); end.writeUInt32LE(cd.length, 12); end.writeUInt32LE(at, 16);
  return Buffer.concat([...parts, cd, end]);
}
const esc = (t) => t.replace(/&/g, "&amp;").replace(/</g, "&lt;");
const docx = (paragraphs) => zipOf({ "[Content_Types].xml": "<Types/>", "word/document.xml":
  `<?xml version="1.0"?><w:document xmlns:w="w"><w:body>${paragraphs.map((p) => `<w:p><w:r><w:t xml:space="preserve">${esc(p)}</w:t></w:r></w:p>`).join("")}</w:body></w:document>` });
const xlsx = (rows) => zipOf({ "xl/workbook.xml": `<workbook><sheets><sheet name="Budget" sheetId="1" r:id="rId1"/></sheets></workbook>`,
  "xl/_rels/workbook.xml.rels": `<Relationships><Relationship Id="rId1" Target="worksheets/sheet1.xml"/></Relationships>`,
  "xl/worksheets/sheet1.xml": `<worksheet><sheetData>${rows.map((r, i) => `<row r="${i + 1}">${r.map((v, j) => typeof v === "number"
    ? `<c r="${String.fromCharCode(65 + j)}${i + 1}"><v>${v}</v></c>` : `<c r="${String.fromCharCode(65 + j)}${i + 1}" t="inlineStr"><is><t>${esc(v)}</t></is></c>`).join("")}</row>`).join("")}</sheetData></worksheet>` });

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
  ok(!/\b(git|branch|commit(ted)?|worktree|diff)\b/i.test(await b.text("#stream")) && /^changes/m.test(await b.text("#d-status")),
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
  await b.until("document.querySelector('#t-state').textContent === 'finished'", "the work to be kept");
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
  await b.until("document.querySelector('#t-state').textContent === 'finished'", "the second task's work to be kept");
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
  await b.until("document.querySelector('#t-state').textContent !== 'finished'", "the keep to be undone");
  ok(!fs.existsSync(copy) && fs.readFileSync(`${notes}/chapter-one.md`, "utf8") === "It rained, then it hailed.\n"
    && fs.readFileSync(`${notes}/summary.md`, "utf8").trim() === "It rained twice." && !fs.existsSync(`${notes}/.git`),
    "undone, the agent's copy leaves the folder, the person's file and the first task's work stay");
  await b.until("!document.querySelector('#act-merge').hidden", "Keep to be offered again after the undo");
  ok(true, "the task can be kept again after the undo");

  // A Word document and an Excel workbook the agent changed: Review & finish shows the paragraphs and the cells that
  // changed, not a diff of zipped files, so a person who never opens a diff reads what they would keep.
  fs.writeFileSync(`${notes}/letter.docx`, docx(["Dear neighbour,", "The fence is ours.", "Thanks, Sam"]));
  fs.writeFileSync(`${notes}/budget.xlsx`, xlsx([["Item", "Cost"], ["Rent", 1200], ["Food", 300]]));
  const id3 = (await post("/api/tasks", { project_id: pid, title: "Letter and budget", prompt: "say I will read them." })).id;
  await post(`/api/tasks/${id3}/start`);
  await waitFor(async () => (await get(`/api/tasks/${id3}`)).task.state === "idle", "the third task's first turn to end");
  const copyOf = (await get(`/api/tasks/${id3}`)).task.worktree;
  fs.writeFileSync(`${copyOf}/letter.docx`, docx(["Dear neighbour,", "The fence is ours.", "Shall we paint it together?", "Thanks, Sam"]));
  fs.writeFileSync(`${copyOf}/budget.xlsx`, xlsx([["Item", "Cost"], ["Rent", 1250], ["Power", 90], ["Food", 300]]));
  await post(`/api/tasks/${id3}/prompt`, { text: "say Done." });
  await waitFor(async () => (await get(`/api/tasks/${id3}/diff`)).files?.length === 2, "the changed document and workbook to be in the work");
  await b.goto(`${w.url}#task-${id3}`);
  await b.wait(`#t-key[data-id="${id3}"]`, 20000);
  await b.click("[data-tab=changes]");
  await b.wait("#rv-files [data-file='letter.docx']", 10000);
  await b.click("#rv-files [data-file='letter.docx']");
  await b.wait("#preview[data-preview=document] .preview-doc", 10000);
  const letter = await b.text("#preview");
  ok(/1 paragraph added, 0 taken out/.test(letter) && await b.text("#preview .preview-doc p.add") === "Shall we paint it together?"
    && !/word\/document\.xml|Binary/i.test(letter) && await b.text("#rv-files [data-file='letter.docx']") === "letter.docx",
    "a changed Word document shows its paragraphs, the one the agent added marked, and the file list counts no lines for it", letter);
  await w.shot("kept-folder-document.png");
  await b.click("#rv-files [data-file='budget.xlsx']");
  await b.wait("#preview[data-preview=sheets] [data-sheet=Budget] table", 10000);
  const sheet = await b.text("#preview");
  ok(/2 rows changed/.test(sheet) && await b.evaluate("document.querySelector('#preview td.changed').textContent") === "12501200"
    && await b.evaluate("document.querySelector('#preview td.changed .was').textContent") === "1200"
    && await b.evaluate("document.querySelector('#preview tr.add').textContent") === "3Power90"
    && await b.evaluate("document.querySelectorAll('#preview tr.changed, #preview tr.add, #preview tr.del').length") === 2,
    "a changed spreadsheet shows its cells, the changed one saying what it was and the added row marked, the rows below it not", sheet);
  await w.shot("kept-folder-sheet.png");
} catch (e) { await w.done(e); }
await w.done();
