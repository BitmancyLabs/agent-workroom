// The files of a team chat, for a person who works with documents: an answer names the files it wrote and opens them; the
// Files button lists them all; one is read there and saved; they go into a project that is a plain folder, a file of
// the same name being asked about first, and Undo takes them out again. The same from a quick chat's Files tab. Then
// the window on a desktop and a phone, light and dark: readable, big enough to press, nothing pushed out sideways.
//   node pages-team-files.mjs WORKROOM [PICTURE-FOLDER]
// seconds: 14
// fits: crates/workroom/web-app/src/task/ChatFiles.tsx crates/workroom/web-app/src/task/Preview.tsx crates/workroom/src/engine/chat_files.rs
import { startWorkroom, waitFor } from "./kitpage.mjs";
import fs from "node:fs";
import path from "node:path";

const w = await startWorkroom("pages-team-files");
const { b, ok, get, post } = w;
const text = (css) => b.evaluate(`document.querySelector(${JSON.stringify(css)})?.innerText ?? ""`);
const names = (css, key) => b.evaluate(`[...document.querySelectorAll(${JSON.stringify(css)})].map((x) => x.dataset.${key}).join('|')`);
const settled = (v) => v.answering === null && v.next.length === 0 && v.lines.length && v.lines.at(-1).who === "workroom";
// What a press on Save would have the browser keep: its name, not a file on this disk.
const catchSaves = () => b.evaluate(`window.__saved = null; document.addEventListener('click', (e) => { const a = e.target.closest && e.target.closest('a[download]'); if (a) { window.__saved = a.download; e.preventDefault(); } }, true)`);

try {
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  for (const name of ["Planner", "Writer"]) await post("/api/orgs/default/agents", { name, kind: "claude" });
  const id = (await post("/api/rooms", { agents: ["planner", "writer"], name: "Candle launch" })).room.id;
  const round = async (say) => {
    const n = (await get(`/api/rooms/${id}`)).lines.length;
    await post(`/api/rooms/${id}/say`, { text: say });
    return waitFor(async () => { const v = await get(`/api/rooms/${id}`); return v.lines.length > n + 1 && settled(v) ? v : null; }, "the round");
  };

  await b.goto(`${w.url}#team/${id}`); await b.wait("#room #room-title", 15000);
  ok(await b.evaluate("!document.querySelector('#room-files')"), "a team chat without files offers no Files button");
  await round("@planner\nputnow plan.md " + Buffer.from("# Launch plan\n\nWe start on **Monday**.\n").toString("base64") + "\nsay The plan is ready.");
  await round("@writer\nwritenow posts/one.txt Two wicks are better than one.\nwritenow logo.bin x");
  await b.until("document.querySelectorAll('#room-lines [data-open-file]').length === 3", "the files under the answers", 15000);
  ok(await names("#room-lines [data-open-file]", "openFile") === "plan.md|logo.bin|posts/one.txt", "each answer names the files it wrote", await names("#room-lines [data-open-file]", "openFile"));
  ok(/Files\s*3/.test(await text("#room-files")), "the head says how many files the team has", await text("#room-files"));

  // One opened from an answer, read as a page and not as code, and saved.
  await b.click('#room-lines [data-open-file="plan.md"]'); await b.wait("#chat-files #preview h1", 10000);
  const plan = await text("#chat-files");
  ok(/Launch plan/.test(plan) && /We start on Monday/.test(plan) && !/\*\*|A new file/.test(plan), "a file opens from the answer, as a page to read", plan);
  await catchSaves(); await b.click("#chat-file-save"); await b.until("window.__saved === 'plan.md'", "the save", 10000);
  ok(true, "Save hands the open file over by its name");
  await w.shot?.("team-file-open.png");
  await b.click("#chat-files-back"); await b.wait("#chat-files-list", 5000);
  ok(await names("#chat-files-list [data-chat-file]", "chatFile") === "logo.bin|plan.md|posts/one.txt", "All files lists what the team has");
  await b.click('#chat-files-list [data-chat-file="posts/one.txt"] > button'); await b.wait("#chat-files #preview pre", 10000);
  ok(/Two wicks/.test(await text("#chat-files")), "a plain text file is shown as it is", await text("#chat-files"));
  await b.click("#chat-files-back"); await b.wait("#chat-files-list", 5000);

  // Into a project: none is a plain folder yet, then one that has another plan already.
  await b.click("#chat-files-put"); await b.wait("#put-form", 5000);
  ok(/No project (of .* )?is a plain folder/.test(await text("#put-none")), "with no plain folder among the projects, it says so and what to do", await text("#put-form"));
  await b.click("#put-go"); await b.gone("#put-form", 5000);
  const folder = path.join(w.base, "Candle shop"); fs.mkdirSync(folder);
  fs.writeFileSync(path.join(folder, "plan.md"), "My own plan\n");
  await post("/api/projects", { path: folder, keep_history: true });
  await b.goto(`${w.url}#team/${id}`); await b.reload(); await b.wait("#room-files", 15000);
  await b.click("#room-files"); await b.wait("#chat-files-list", 5000);
  await b.click("#chat-files-put"); await b.wait("#put-form #put-project", 10000);
  ok(/3 of 3/.test(await text("#put-form")) && !/\bgit\b|commit|repositor|branch/i.test(await text("#put-form")), "every file is picked, in plain words", await text("#put-form"));
  await b.click('#put-form [data-put="logo.bin"]');
  await b.click("#put-go"); await b.wait("#put-taken", 10000);
  ok(/The folder has another plan\.md already/.test(await text("#put-taken")) && fs.readFileSync(path.join(folder, "plan.md"), "utf8") === "My own plan\n" && !fs.existsSync(path.join(folder, "posts")),
    "a file of that name in the folder is asked about, and nothing is put yet", await text("#put-taken"));
  await w.shot?.("team-file-taken.png");
  await b.click("#put-go"); await b.wait("#put-done", 10000);
  ok(/plan \(from the chat\)\.md/.test(await text("#put-done")) && fs.readFileSync(path.join(folder, "plan.md"), "utf8") === "My own plan\n"
    && fs.existsSync(path.join(folder, "plan (from the chat).md")) && fs.existsSync(path.join(folder, "posts/one.txt")) && !fs.existsSync(path.join(folder, "logo.bin")),
    "Keep both puts the new one beside it, and leaves out the file not picked", await text("#put-done"));
  await b.click("#put-undo"); await b.gone("#put-done", 10000);
  ok(fs.readdirSync(folder).filter((f) => !f.startsWith(".")).join() === "plan.md", "Undo takes them out again", fs.readdirSync(folder).join());
  await b.key("Escape"); await b.gone("#chat-files", 5000);

  // The projects offered are those of the team chat's organization, also while another one is open.
  const other = (await post("/api/orgs", { name: "Bakery", example: "small-business" })).org?.id ?? "bakery";
  await b.evaluate(`localStorage.setItem("workroom.org", ${JSON.stringify(other)})`);
  await b.goto(`${w.url}#team/${id}`); await b.reload(); await b.wait("#room-files", 15000);
  await b.click("#room-files"); await b.wait("#chat-files-list", 5000); await b.click("#chat-files-put");
  await b.wait("#put-form #put-project", 10000);
  ok(/Candle shop/.test(await text("#put-project")), "with another organization open, the team chat's own organization's projects are offered", await text("#put-form"));
  await b.click("#put-all"); ok(/0 of 3/.test(await text("#put-form")), "Pick none unpicks every file"); await b.click("#put-all");
  await b.key("Escape"); await b.gone("#put-form", 5000); await b.key("Escape");
  await b.evaluate(`localStorage.setItem("workroom.org", "default")`); await b.reload();

  // A quick chat's Files tab does the same.
  const chat = (await post("/api/chats", { prompt: "writenow note.txt from a quick chat" })).id;
  await waitFor(async () => (await get(`/api/tasks/${chat}`)).task?.head_sha && (await get(`/api/tasks/${chat}/diff`)).files?.length, "the chat's file");
  await b.goto(`${w.url}#task-${chat}`); await b.wait("#t-key", 15000);
  await b.click("[data-tab=changes]"); await b.wait("#chat-put", 15000);
  await b.wait("#rv-save", 10000); await b.until("/from a quick chat/.test(document.querySelector('#preview')?.innerText ?? '')", "the note to read", 10000);
  ok(!/@@|\+from/.test(await text(".rv-diff")), "a chat's one file is open from the start, to read", await text(".rv-diff"));
  await catchSaves(); await b.click("#rv-save"); await b.until("window.__saved === 'note.txt'", "the save", 10000);
  await b.click("#chat-put"); await b.wait("#put-form #put-project", 10000);
  await b.click("#put-go"); await b.wait("#put-done", 10000);
  ok(fs.readFileSync(path.join(folder, "note.txt"), "utf8") === "from a quick chat\n", "a quick chat's file is saved and put into a project from its Files tab");
  await b.click("#put-close"); await b.gone("#put-done", 5000);

  for (const [size, wd, ht] of [["desktop", 1440, 900], ["phone", 390, 664]]) {
    for (const theme of ["light", "dark"]) {
      if (size === "phone") await b.viewport(wd, ht); else await b.viewport();
      await b.evaluate(`localStorage.setItem('workroom.theme', '${theme}')`);
      await b.goto(`${w.url}#team/${id}`); await b.reload(); await b.wait("#room-files", 15000); await b.settle();
      await w.shot?.(`team-files-room-${size}-${theme}.png`);
      await b.click("#room-files"); await b.wait("#chat-files-list", 5000); await b.settle();
      for (const step of ["list", "put"]) {
        if (step === "put") { await b.click("#chat-files-put"); await b.wait("#put-form #put-project", 10000); await b.settle(); }
        const css = step === "put" ? "#put-form" : "#chat-files";
        const out = await b.evaluate(`JSON.stringify((() => { const d = document.querySelector('${css}'), r = d.getBoundingClientRect();
          return { inside: r.left >= 0 && r.right <= innerWidth + 1 && r.top >= 0 && r.bottom <= innerHeight + 1, sideways: [...d.querySelectorAll('*')].filter((e) => !e.closest('.sr-only, [data-slot=dialog-footer]') && e.getBoundingClientRect().right > r.right + 1).map((e) => e.outerHTML.slice(0, 120)),
            small: [...d.querySelectorAll('button')].filter((e) => e.offsetParent && e.getBoundingClientRect().height < 32 && !e.matches('[data-slot=dialog-close]')).map((e) => e.innerText || e.ariaLabel) }; })())`);
        const got = JSON.parse(out);
        ok(got.inside && got.sideways.length === 0 && got.small.length === 0, `${size} ${theme}: the ${step} fits the window and its buttons are big enough to press`, out);
        ok((await w.contrast(`${css} h2`)) >= 7, `${size} ${theme}: the ${step}'s title reads`);
        await w.shot?.(`team-files-${step}-${size}-${theme}.png`);
      }
    }
  }
  await b.viewport();
} catch (e) { await w.done(e); }
await w.done();
