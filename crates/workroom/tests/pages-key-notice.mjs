// seconds: 45
// fits: crates/workroom/src/api/key_notice.rs crates/workroom/src/engine/key_sent.rs crates/agent/src/keys.rs
// fits: crates/workroom/web-app/src/lib/keyNotice.ts crates/workroom/web-app/src/shell/KeyNotice.tsx
// A key in what a person writes is noticed before it is sent: in the text of a new task and its attached file, in a
// message, in one that waits, in the answer to a question, a side question, an agent's note and its skill. "Take it out" leaves the rest in the box, nothing sent;
// "Send it anyway" sends it as it is; Escape leaves all as it was. Only an agent program's sign-in links to Accounts. A
// commit number, a checksum and a long name bring no notice.
//   node pages-key-notice.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-key-notice");
const { b, ok, get } = w;
// Put together here, so that no scan of this repository stops on one.
const fake = (head) => head + "q7Zk2Xw9Lm4Rt8Vb3Np6".repeat(2);
const NPM = fake("npm" + "_"), CLAUDE = fake("sk-" + "ant-oat01-"), HEX = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b";
const ED = "#followup [contenteditable]", UP = "#key-notice[open]";
const WORDS = "This looks like a key. If you send it, the agent and the model it works with read it, and it stays in this conversation.";
// A value as a literal of the code the browser runs: characters that could end a script or a line in it are escaped too.
const literal = (value) => JSON.stringify(value).replace(/[<>\/\u2028\u2029]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const RESTS = "['ready for you', 'answer ready to read'].includes(document.querySelector('#t-state')?.textContent)";
const box = () => b.evaluate(`document.querySelector(${literal(ED)}).innerText.trim()`);
const enter = async () => {
  await b.send("Input.dispatchKeyEvent", { type: "keyDown", key: "Enter", code: "Enter", windowsVirtualKeyCode: 13, text: "\r" });
  await b.send("Input.dispatchKeyEvent", { type: "keyUp", key: "Enter", code: "Enter", windowsVirtualKeyCode: 13 });
};
const press = async (value) => { await b.click(`${UP} button[value=${value}]`); await b.gone(UP, 5000); };
const tasks = async () => (await get("/api/tasks?all=1")).tasks;
const said = async (t) => (await get(`/api/tasks/${t}`)).events.filter((e) => e.kind === "prompt").map((e) => e.data.text);
const chosen = async () => (await get("/api/record?limit=2000")).entries.filter((e) => e.action === "prompt.key_anyway");

try {
  // A new task: the key stands in the middle of its text, and in a file dropped on the form.
  await w.open("overview");
  await b.click("#task-new"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 5000);
  await b.type("#task-prompt", `say Use ${NPM} for the upload`);
  await b.evaluate(`(() => {
    const dt = new DataTransfer(); dt.items.add(new File([${literal(`NAME=x\nTOKEN=${NPM}\n`)}], "app.env", { type: "text/plain" }));
    document.querySelector("#task-prompt").dispatchEvent(new DragEvent("drop", { dataTransfer: dt, bubbles: true, cancelable: true }));
  })()`);
  await b.until(`/app\\.env/.test(document.querySelector("#task-chips").innerText)`, "the file's chip", 5000);
  await b.click("#task-create"); await b.wait(UP, 10000);
  const shown = await b.text(UP);
  ok(shown.includes(WORDS) && /app\.env: npm_/.test(shown) && !shown.includes(NPM) && !/Accounts/.test(shown),
    "a new task with a key in it brings the notice, which names the file, not the key, and no other place", shown);
  ok(await b.evaluate("document.activeElement.value === 'out'") && (await tasks()).length === 0, "Take it out is the button at hand, and no task is made yet");
  await w.shot("key-notice.png");
  await b.key("Escape"); await b.gone(UP, 5000);
  ok(await b.evaluate(`!document.querySelector("#task-dialog").hidden && document.querySelector("#task-prompt").value.includes(${literal(NPM)})`)
    && (await tasks()).length === 0, "Escape closes the notice alone: the form and its words are as they were, nothing sent");
  await b.click("#task-create"); await b.wait(UP, 10000);
  await press("out");
  ok(await b.evaluate("document.querySelector('#task-prompt').value") === "say Use  for the upload" && (await tasks()).length === 0,
    "Take it out leaves the rest of the text in the form, and sends nothing", await b.evaluate("document.querySelector('#task-prompt').value"));
  await b.click("#task-create");
  await b.until("document.querySelector('#task-dialog').hidden && !!document.querySelector('#t-key')", "the new task's page", 20000);
  const t = Number(await b.evaluate("document.querySelector('#t-key').dataset.id"));
  const made = JSON.stringify(await get(`/api/tasks/${t}`));
  ok(!made.includes(NPM) && made.includes("app.env"), "the task is then made without a notice, its file without the key too");
  await b.click("#act-start");
  await b.until(RESTS, "the first turn", 40000);

  // Start the task, the form's other button: nothing is made, and nothing started, before the choice.
  const form = () => b.evaluate("({ prompt: document.querySelector('#task-prompt').value, title: document.querySelector('#task-title').value, open: !document.querySelector('#task-dialog').hidden })");
  await b.click("#task-new"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 5000);
  await b.type("#task-prompt", `say Again ${NPM}`); await b.type("#task-title", `With ${NPM}`);
  await b.click("#task-start"); await b.wait(UP, 10000);
  await press("out");
  const rest = await form();
  ok(rest.open && rest.prompt === "say Again " && rest.title === "With " && (await tasks()).length === 1,
    "Start the task brings the notice too: Take it out cleans the text and the title, and nothing is made or started", JSON.stringify(rest));
  await b.evaluate(`(() => {
    const dt = new DataTransfer(); dt.items.add(new File([${literal(`NAME=y\nTOKEN=${NPM}\n`)}], "late.env", { type: "text/plain" }));
    document.querySelector("#task-prompt").dispatchEvent(new DragEvent("drop", { dataTransfer: dt, bubbles: true, cancelable: true }));
  })()`);
  await b.until(`/late\\.env/.test(document.querySelector("#task-chips").innerText)`, "the file's chip", 5000);
  await b.click("#task-start"); await b.wait(UP, 10000);
  const file = await b.text(UP);
  await press("out");
  ok(/late\.env: npm_/.test(file) && (await form()).open && (await tasks()).length === 1, "so does a key in an attached file alone", file);
  await b.click("#task-start");
  await b.until(`document.querySelector('#task-dialog').hidden && document.querySelector('#t-key')?.dataset.id !== "${t}"`, "the started task's page", 20000);
  const t2 = Number(await b.evaluate("document.querySelector('#t-key').dataset.id"));
  await waitFor(async () => { const v = await get(`/api/tasks/${t2}`); return v.turns.length === 1 && v.task.state === "idle"; }, "the turn it starts");
  const begun = JSON.stringify(await get(`/api/tasks/${t2}`));
  ok(!begun.includes(NPM) && begun.includes("late.env") && begun.includes("say Again"), "the task is then made and started, without the key in its text, its title or its file");
  await b.goto(`${w.url}#task-${t}`); await b.wait(`#t-key[data-id="${t}"]`, 20000); await b.wait(ED, 20000);

  // A message: an agent program's own sign-in, which has its place on Accounts.
  await b.write(ED, `say My sign-in is ${CLAUDE}, thanks.`);
  await enter(); await b.wait(UP, 10000);
  ok(/Accounts/.test(await b.text(UP)) && (await said(t)).length === 1, "for a sign-in the notice links to Accounts, and nothing is sent", await b.text(UP));
  await press("out");
  await b.until(`/My sign-in is/.test(document.querySelector(${literal(ED)}).innerText)`, "the message back in the box", 5000);
  ok(await box() === "say My sign-in is , thanks." && (await said(t)).length === 1, "Take it out leaves the rest of the message in the box", await box());
  await b.write(ED, `say My sign-in is ${CLAUDE}, thanks.`);
  await enter(); await b.wait(UP, 10000);
  await press("accounts");
  await b.until("location.hash === '#accounts'", "Accounts", 5000);
  ok((await said(t)).length === 1, "the link opens Accounts, and the message was not sent");

  // Sent anyway: whole to the agent, and the record says that it was chosen, not what the key is.
  await b.goto(`${w.url}#task-${t}`); await b.wait(ED, 20000);
  await b.write(ED, `say Mine: ${NPM}.`);
  await enter(); await b.wait(UP, 10000);
  // Workroom waits for the person here, who is not told that it works. Its 3 seconds begin once it does.
  const still = () => b.evaluate(`(() => { const n = document.querySelector("#toast"); return !!n && !n.hidden && /Still working/.test(n.innerText); })()`);
  await new Promise((go) => setTimeout(go, 4500));
  ok(!(await still()), "no note says that Workroom still works while the notice is up");
  await b.send("Fetch.enable", { patterns: [{ urlPattern: `*/api/tasks/${t}/prompt`, requestStage: "Request" }] });
  const leaves = b.next("Fetch.requestPaused");
  // Both times are taken in the page: a press from here may take a while itself.
  await b.evaluate(`(() => {
    window.took = 0;
    document.querySelector("${UP}").addEventListener("close", () => {
      const chosen = performance.now();
      const look = () => { if (/Still working/.test(document.querySelector("#toast:not([hidden])")?.innerText ?? "")) window.took = performance.now() - chosen; else setTimeout(look, 20); };
      look();
    });
  })()`);
  await press("anyway");
  const { requestId } = await leaves;
  await b.until("window.took > 0", "the note that it still works", 10000);
  const took = await b.evaluate("window.took");
  ok(took > 2900, "it says so 3 seconds after the choice, not at once", `${took} ms`);
  await b.send("Fetch.continueRequest", { requestId }); await b.send("Fetch.disable");
  await waitFor(async () => (await said(t)).length === 2 && (await get(`/api/tasks/${t}`)).task.state === "idle", "the message's turn");
  const one = await chosen();
  ok((await said(t))[1] === `say Mine: ${NPM}.` && one.length === 1 && one[0].subject === `task/${t}` && one[0].detail.begins === "npm_" && one[0].actor === "person",
    "Send it anyway sends it as it was written, and the record holds that it was chosen", JSON.stringify(one));
  ok(!JSON.stringify(await get("/api/record?limit=2000")).includes(NPM), "the key is nowhere in the record, though the message is");

  // No notice for what is only long.
  await b.write(ED, `say See ${HEX}, sha256 ${HEX}${HEX.slice(0, 24)} and npm_config_registry_of_the_team`);
  await enter();
  await waitFor(async () => (await said(t)).length === 3 && (await get(`/api/tasks/${t}`)).task.state === "idle", "a message with a commit number");
  ok(!(await b.evaluate(`!!document.querySelector("${UP}")`)), "a commit number, a checksum and a long name bring no notice");

  // The page loads again while the notice is up: the box was emptied as the message went, and has its words again.
  await b.until(RESTS, "the task to rest", 20000);
  await b.write(ED, `say Not lost: ${NPM}`);
  await enter(); await b.wait(UP, 10000);
  ok(await box() === "", "while the notice is up the box is empty", await box());
  await b.reload(); await b.wait(ED, 20000);
  await b.until(`/Not lost/.test(document.querySelector(${literal(ED)}).innerText)`, "the words in the box", 5000).catch(() => {});
  ok(await box() === `say Not lost: ${NPM}` && (await said(t)).length === 3, "after the page loaded again they are in the box, and nothing was sent", await box());
  await b.click("#followup-send"); await b.wait(UP, 10000); await press("out");
  await b.until(`/Not lost/.test(document.querySelector(${literal(ED)}).innerText)`, "the rest in the box", 5000);
  await b.click("#followup-send");
  await waitFor(async () => (await said(t)).length === 4 && (await get(`/api/tasks/${t}`)).task.state === "idle", "the rest of it sent");
  await b.until(`sessionStorage.getItem("workroom.draft.${t}") === null`, "the draft gone", 5000).catch(() => {});
  ok(await b.evaluate(`sessionStorage.getItem("workroom.draft.${t}")`) === null && (await said(t))[3] === "say Not lost:", "and once sent, no draft of them is left", (await said(t))[3]);

  // A message that waits for the turn to end: noticed as it is written, and as it is changed.
  await b.until(RESTS, "the task to rest", 20000);
  await b.write(ED, "waitfor go\nask Which key?|None");
  await enter();
  await b.until(`!${RESTS}`, "a turn that runs", 20000);
  const waits = async () => (await get(`/api/tasks/${t}`)).queued.map((q) => q.text);
  await b.write(ED, `say Later ${NPM}`);
  await enter(); await b.wait(UP, 10000);
  ok((await waits()).length === 0, "a message to a working agent is noticed before it joins the line");
  await press("out");
  await b.until(`/say Later/.test(document.querySelector(${literal(ED)}).innerText)`, "the rest in the box", 5000);
  await enter();
  await waitFor(async () => (await waits()).length === 1, "the message to wait");
  await b.click("#queue .q-edit"); await b.type("#queue .q-text", `say Changed ${NPM}`);
  await b.click("#queue .q-save"); await b.wait(UP, 10000);
  await press("out");
  ok(await b.evaluate("document.querySelector('#queue .q-text').value") === "say Changed " && /^say Later/.test((await waits())[0]),
    "a waiting message changed to hold a key is noticed too, and stays as it was until it is saved", JSON.stringify(await waits()));
  await b.click("#queue .q-save"); await b.gone("#queue .q-text", 5000);

  // The answer to the agent's question.
  await w.go(t);
  await b.wait(".q-own", 20000);
  await b.type(".q-own", `It is ${NPM}`);
  await b.click(".q-send"); await b.wait(UP, 10000);
  await press("out");
  await b.until("document.querySelector('.q-own').value === 'It is ' && !document.querySelector('.q-send').disabled", "the rest of the answer", 5000);
  ok((await get(`/api/tasks/${t}`)).permissions.some((p) => p.state === "pending"), "an answer with a key is not given, and its rest can be sent at once");
  // The same key written again, and a send that fails for another reason: nobody chose to take it out this time.
  await b.type(".q-own", `It is ${NPM}`);
  await b.evaluate(`window.fetched = window.fetch; window.failed = 0;
    window.fetch = (at, how) => how?.method === "POST" ? (window.failed++, Promise.resolve(new Response('{"error":"not now"}', { status: 500 }))) : window.fetched(at, how); 0`);
  await b.click(".q-send");
  await b.until("window.failed === 1 && !document.querySelector('.q-send').disabled", "the send that fails", 5000);
  const left = await b.evaluate("document.querySelector('.q-own').value");
  ok(left === `It is ${NPM}`, "after a send that failed for another reason the words stay whole", left);
  await b.evaluate("window.fetch = window.fetched; 0");
  await b.click(".q-send"); await b.wait(UP, 10000);
  await press("anyway");
  await waitFor(async () => (await chosen()).length === 2, "the answer's entry in the record");
  const two = (await chosen()).find((e) => e.detail.what === "an answer");
  ok(two?.subject === `task/${t}` && !JSON.stringify(await get("/api/record?limit=2000")).includes(NPM),
    "an answer sent anyway is in the record as chosen, without the key", JSON.stringify(two));

  // A side question, and a note for an agent: each in a box of its own.
  await waitFor(async () => (await get(`/api/tasks/${t}`)).task.state === "idle", "the turns to end");
  await b.click("#t-ask-aside"); await b.wait("#side-text", 10000);
  await b.type("#side-text", `say Is ${NPM} still good?`);
  await b.click("#side-send"); await b.wait(UP, 10000);
  await press("out");
  await b.until("document.querySelector('#side-text').value === 'say Is  still good?'", "the rest of the side question", 5000);
  ok((await get(`/api/tasks/${t}/sides`)).sides.length === 0, "a side question with a key is not asked, and Take it out leaves the rest in its box");
  await w.post("/api/orgs/default/agents", { name: "Ada", about: "Exports", kind: "claude", instructions: "Write plainly." });
  await b.goto(`${w.url}#agents/default/ada`); await b.wait(".note-add", 20000);
  await b.click(".note-add"); await b.type(".note-writing textarea", `Upload with ${NPM} first`);
  await b.click(".note-keep"); await b.wait(UP, 10000);
  await press("out");
  await b.until("document.querySelector('.note-writing textarea').value === 'Upload with  first'", "the rest of the note", 5000);
  ok((await get("/api/orgs/default/agents/ada/notes")).notes.length === 0, "nor is an agent's note with one saved, and its rest stays to be saved");
  const skill = async (text) => {
    await b.click("#ag-skills .note-add"); await b.type("#ag-skills .skill-name", "upload");
    await b.type("#ag-skills .skill-about", "How to upload."); await b.type("#ag-skills .skill-text", text);
    await b.click("#ag-skills .note-keep"); await b.wait(UP, 10000);
  };
  await skill(`1. Use ${NPM} there.`);
  await press("out");
  await b.until("document.querySelector('#ag-skills .skill-text').value === '1. Use  there.'", "the rest of the skill", 5000);
  ok((await get("/api/orgs/default/agents/ada/skills")).skills.length === 0 && await b.evaluate("document.querySelector('#ag-skills .skill-about').value") === "How to upload.",
    "nor is a skill with one in its text, and what it is for and the rest stay to be saved");
  await b.goto(`${w.url}#task-${t}`); await b.wait(ED, 20000);

  // In a phone's width it fits.
  await b.viewport(390, 800);
  await b.write(ED, `say ${CLAUDE}`);
  await b.click("#followup-send"); await b.wait(UP, 10000);
  const at = await b.evaluate(`(() => { const r = document.querySelector("${UP}").getBoundingClientRect(); return { left: r.left, right: innerWidth - r.right, wide: document.querySelector("${UP}").scrollWidth <= r.width }; })()`);
  ok(at.left >= 0 && at.right >= 0 && at.wide, "the notice fits a phone", JSON.stringify(at));
  await w.shot("key-notice-phone.png");
} catch (e) { await w.done(e); }
await w.done();
