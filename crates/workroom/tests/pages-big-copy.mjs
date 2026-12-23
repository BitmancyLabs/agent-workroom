// seconds: 12
// A task whose copy of the project has grown too big for a sandbox, as a person meets it: a message goes through once
// Workroom has moved the old build files out of it, and the conversation says which and puts them back. Where that is not enough the message comes
// back into the box, and the conversation says what is big, with a button for each part that is in no commit; pressed,
// it asks first, deletes the part, and the message goes through.
//   node pages-big-copy.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { git, startWorkroom, waitFor } from "./kitpage.mjs";

const MB = 1 << 20;
const w = await startWorkroom("pages-big-copy", { env: { WORKROOM_TEST_COPY_BYTES: String(8 * MB) } });
const { b, ok, get, post } = w;
const ED = "#followup [contenteditable]";

try {
  fs.writeFileSync(`${w.repo}/.gitignore`, "target/\nnode_modules/\nrecordings/\n");
  fs.writeFileSync(`${w.repo}/pom.xml`, "<project/>\n");
  git(w.repo, "add", "-A"); git(w.repo, "commit", "-q", "-m", "a project that is built");
  const t = (await post("/api/tasks", { project_id: w.project.id, title: "Builds a lot", prompt: "say ready" })).id;
  await post(`/api/tasks/${t}/start`);
  const view = () => get(`/api/tasks/${t}`);
  await waitFor(async () => (await view()).task.state === "idle", "the first turn to end");
  const wt = (await view()).task.worktree;
  const put = (file, mb) => { fs.mkdirSync(`${wt}/${file}`.replace(/\/[^/]*$/, ""), { recursive: true }); fs.writeFileSync(`${wt}/${file}`, Buffer.alloc(mb * MB)); };
  const send = async (text) => { await b.write(ED, text); await b.click("#followup-send"); };

  // Old builds fill the copy; a restart is why the next message needs a new sandbox.
  await w.restart(() => { put("target/app.jar", 5); put("recordings/talk.wav", 4); });
  await b.goto(`${w.url}#task-${t}`);
  await b.wait(ED, 20000);
  await send("say after the build");
  await waitFor(async () => { const v = await view(); return v.task.state === "idle" && v.turns.length === 2; }, "the message's turn to end", 30000);
  await b.until("/moved old build files out of it: target\\/ \\(5 MB\\)/.test(document.querySelector('.set-aside')?.innerText ?? '')", "the conversation to say what was moved", 10000);
  ok(!fs.existsSync(`${wt}/target`) && !await b.evaluate("!!document.querySelector('.too-big')"), "the message went through, the build files are out of the copy, and nothing is asked");
  await w.shot("big-copy-cleared.png");
  const PUT = "Put target/ back (5 MB)";
  await w.press(PUT, ".put-back");
  await b.until("/too big for the agent again/.test(document.querySelector('#toast')?.textContent ?? '')", "the refusal", 10000);
  ok(!fs.existsSync(`${wt}/target`) && await b.evaluate("!!document.querySelector('.put-back')"), "put back while there is no room for it, it says so and changes nothing", await b.text("#toast"));
  fs.rmSync(`${wt}/recordings`, { recursive: true });
  await w.press(PUT, ".put-back");
  await b.until("!document.querySelector('.put-back')", "the button to go", 10000);
  ok(fs.statSync(`${wt}/target/app.jar`).size === 5 * MB && /You put target\/ \(5 MB\) back/.test(await b.text("#stream")), "with room for it, it is back, and the conversation says so", await b.text("#stream"));
  fs.rmSync(`${wt}/target`, { recursive: true });

  // Too big with nothing a build makes again.
  await w.restart(() => { put("recordings/talk.wav", 6); put("node_modules/p/i.js", 4); });
  await b.reload();
  await b.wait(ED, 20000);
  await send("say once more");
  await b.wait(".too-big .too-big-delete", 20000);
  const names = () => b.evaluate("[...document.querySelectorAll('.too-big-delete')].map((e) => e.innerText)");
  ok(JSON.stringify(await names()) === JSON.stringify(["Remove recordings/ (6 MB) from this task's copy", "Remove node_modules/ (4 MB) from this task's copy"])
    && /too big\. It is 10 MB, and 8 MB is the most an agent can work with\. None of your own files were changed/.test(await b.text(".too-big")),
    "the conversation says what is big, the biggest first, each with a button", await b.text(".too-big"));
  ok(JSON.stringify((await b.text(".too-big-why")).split("\n")) === JSON.stringify(["not known what made it", "holds downloaded files"]), "and beside each why it was not cleared", await b.text(".too-big-why"));
  await b.until(`document.querySelector(${JSON.stringify(ED)}).innerText.trim() === "say once more"`, "the message to be back in the box", 10000);
  ok(fs.existsSync(`${wt}/recordings/talk.wav`), "nothing was deleted by itself");
  await w.shot("big-copy-asks.png");
  await b.send("Emulation.setDeviceMetricsOverride", { width: 390, height: 844, deviceScaleFactor: 2, mobile: false });
  await b.settle();
  ok(await w.fits(), "on a phone's width it fits too");
  await b.send("Emulation.clearDeviceMetricsOverride", {});

  await w.press("Remove recordings/ (6 MB) from this task's copy", ".too-big-delete");
  await b.wait('[role="alertdialog"]', 10000);
  ok(/Workroom cannot tell what made it/.test(await b.text('[role="alertdialog"]')) && /cannot be brought back from here/.test(await b.text('[role="alertdialog"]')),
    "it asks first, and says that nothing brings it back", await b.text('[role="alertdialog"]'));
  await w.answer("Keep it");
  ok(fs.existsSync(`${wt}/recordings/talk.wav`), "kept, it stays");
  await w.press("Remove node_modules/ (4 MB) from this task's copy", ".too-big-delete");
  await b.wait('[role="alertdialog"]', 10000);
  ok(/downloaded or installed/.test(await b.text('[role="alertdialog"]')), "installed packages are said to be that", await b.text('[role="alertdialog"]'));
  await w.answer("Remove it");
  await b.until("!document.querySelector('.too-big-delete')", "the buttons to go once the copy fits", 10000);
  ok(!fs.existsSync(`${wt}/node_modules`) && fs.existsSync(`${wt}/recordings/talk.wav`) && /You removed node_modules\/ \(4 MB\)/.test(await b.text("#stream")),
    "what was pressed is deleted and nothing else, and the conversation says so", await b.text("#stream"));
  const turns = (await view()).turns.length;
  await b.evaluate(`document.querySelector(${JSON.stringify(ED)}).focus()`);
  await b.click("#followup-send");
  await waitFor(async () => { const v = await view(); return v.task.state === "idle" && v.turns.length === turns + 1; }, "the message to go through", 30000);
  ok((await view()).turns.at(-1).state === "done", "the message, sent again from the box, goes through");

  // Somebody with a folder of videos and no code: the words are theirs, at a desktop's and a phone's width, and what
  // they are told to do works when they do it.
  const STRANGE = /\b(git|commit\w*|branch|merge\w*|repository|worktree|sandbox\w*|cache\w*|build output)\b/i;
  const folder = `${w.base}/Spring campaign`;
  const film = (file, mb) => { fs.mkdirSync(`${folder}/${file}`.replace(/\/[^/]*$/, ""), { recursive: true }); fs.writeFileSync(`${folder}/${file}`, Buffer.alloc(mb * MB, file)); };
  film("Videos/launch.mp4", 6); film("build/clip.mov", 2); film("bin/voice.wav", 1); film("target/audience.pdf", 1);
  const theirs = ["build/clip.mov", "bin/voice.wav", "target/audience.pdf"];
  const pid = (await post("/api/projects", { path: folder, keep_history: true })).id;
  const c = (await post("/api/tasks", { project_id: pid, title: "Plan the campaign", prompt: "say ready" })).id;
  const task = () => get(`/api/tasks/${c}`);
  const words = async (sel, what) => {
    for (const [width, height, name] of [[950, 800, "desktop"], [390, 844, "phone"]]) {
      await b.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 2, mobile: false });
      await b.settle();
      const said = await b.text(sel);
      ok(said.length > 40 && !STRANGE.test(said) && !said.includes(`${w.base}/data`) && await w.fits(), `${what}, at a ${name}'s width: everyday words, and it fits`, said);
      await w.shot(`big-folder-${sel.includes("dialog") ? "question" : "says"}-${name}.png`);
    }
    await b.send("Emulation.clearDeviceMetricsOverride", {});
    await b.settle();
  };
  await b.goto(`${w.url}#task-${c}`);
  await b.wait(`#t-key[data-id="${c}"]`, 20000);
  await b.click("#act-start");
  await b.wait(".too-big .too-big-ways", 20000);
  const first = await b.text(".too-big");
  ok(/^The agent could not start/.test(first) && /It is 10 MB, and 8 MB is the most/.test(first) && /None of your own files were changed/.test(first)
    && /Move big files this task does not need out of your project folder, then press “Start the agent” again\. The biggest: Videos\/ \(6 MB\), build\/ \(2 MB\)/.test(first)
    && !/\d files/.test(first) && !await b.evaluate("!!document.querySelector('.too-big-delete')"),
    "a folder that is too big: what happened, what to do, and no button on the person's own files", first);
  ok(await b.evaluate("document.querySelector('.too-big details')?.open === false"), "what is technical is folded under Details");
  await words(".too-big", "the message");
  ok(!STRANGE.test(await b.text("#toast")), "and what is said beside it", await b.text("#toast"));
  fs.renameSync(`${folder}/Videos`, `${w.base}/Videos`);
  await b.click("#act-start");
  await waitFor(async () => (await task()).task.state === "idle", "the agent to start once the videos are moved out", 30000);
  ok((await task()).turns.at(-1).state === "done", "with the videos moved out, Start the agent works");

  // The agent makes a film of its own; then the person adds photos and brings them in.
  const copy = (await task()).task.worktree;
  fs.mkdirSync(`${copy}/film`); fs.writeFileSync(`${copy}/film/cut.mov`, Buffer.alloc(3 * MB));
  film("photos/team.raw", 3);
  await post(`/api/tasks/${c}/update`);
  await b.reload();
  await b.wait(ED, 20000);
  await send("say hello");
  await b.wait(".too-big .too-big-delete", 20000);
  await words(".too-big", "with something to remove");
  await w.press("Remove film/ (3 MB) from this task's copy", ".too-big-delete");
  await b.wait('[role="alertdialog"]', 10000);
  const asks = await b.text('[role="alertdialog"]');
  ok(/It was made in this task/.test(asks) && /cannot be brought back from here/.test(asks) && !/those stay/.test(asks), "what the agent made is said to be nowhere else", asks);
  await words('[role="alertdialog"]', "the question");
  await w.answer("Remove it");
  await b.until("!document.querySelector('.too-big-delete')", "the button to go", 10000);
  await b.until("/You removed film\\/ \\(3 MB\\)/.test(document.querySelector('#stream').innerText)", "the removal to be said", 10000);
  await b.evaluate(`document.querySelector(${JSON.stringify(ED)}).focus()`);
  await b.click("#followup-send");
  await waitFor(async () => { const v = await task(); return v.task.state === "idle" && v.turns.length === 2; }, "the message to go through", 30000);
  ok(theirs.every((f) => fs.existsSync(`${folder}/${f}`)) && fs.statSync(`${folder}/photos/team.raw`).size === 3 * MB
    && fs.statSync(`${w.base}/Videos/launch.mp4`).size === 6 * MB, "the message goes through, and the person's folder has all its files");
} catch (e) { await w.done(e); }
await w.done();
