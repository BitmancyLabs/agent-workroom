// seconds: 12
// fits: crates/workroom/web-app/src/task/TaskView.tsx crates/workroom/web-app/src/task/SessionPane.tsx crates/workroom/web-app/src/task/replyBridge.ts
// A reply that is written and not sent yet stays in its task's box (chat/drafts.ts): through another page, through
// another task (which never shows it) and through a load of the page, with the files added to it while the page is open.
// Sent, it is gone for good; refused after its page was left, it waits in the box; and signing out leaves none behind.
//   node pages-drafts.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";
import fs from "node:fs";

const w = await startWorkroom("pages-drafts");
const { b, ok, get, post } = w;
const ED = "#followup [contenteditable]";
const inBox = () => b.evaluate(`(document.querySelector(${JSON.stringify(ED)})?.innerText ?? "").trim()`);
const chips = () => b.evaluate(`[...document.querySelectorAll("#cm-chips .cm-chip .nm")].map((e) => e.innerText.trim()).join()`);
// Opens a page by its address, as a link to it does; a task is there once its box is.
const page = async (view) => {
  await b.evaluate(`location.hash = ${JSON.stringify(view)}`);
  await b.until(view.startsWith("task-") ? `!!document.querySelector('#t-key[data-id="${view.slice(5)}"]') && !!document.querySelector(${JSON.stringify(ED)})` : `!document.querySelector("#view-${view}")?.hidden && !document.querySelector(${JSON.stringify(ED)})`, `the ${view} page`);
  await b.settle();
};
// What the box holds once it holds these words, or after 3 s.
const boxWith = async (words) => { await b.until(`(document.querySelector(${JSON.stringify(ED)})?.innerText ?? "").includes(${JSON.stringify(words)})`, words, 3000).catch(() => {}); return inBox(); };
const attach = async () => {
  const { root } = await b.send("DOM.getDocument", {});
  const { nodeId } = await b.send("DOM.querySelector", { nodeId: root.nodeId, selector: "#cm-file" });
  await b.send("DOM.setFileInputFiles", { files: [`${w.base}/prices.txt`], nodeId });
  await b.until(`!!document.querySelector("#cm-chips .cm-chip")`, "the file's chip", 5000);
};

try {
  const ids = [];
  for (const title of ["Plan the spring fair", "Thank the volunteers"]) {
    const { id } = await post("/api/tasks", { project_id: w.project.id, title, prompt: "say Ready." });
    await post(`/api/tasks/${id}/start`);
    await waitFor(async () => (await get(`/api/tasks/${id}`)).task.state === "idle", `${title}'s first turn`);
    ids.push(id);
  }
  const [fair, thanks] = ids;
  await b.goto(`${w.url}#task-${fair}`);
  await b.wait(ED, 20000);

  // Another page and back, by the address and by the browser's Back.
  await b.write(ED, "say Book the hall for May");
  await page("usage"); await page(`task-${fair}`);
  ok(await boxWith("hall") === "say Book the hall for May", "a half-written reply is still in the box after another page was opened", await inBox());
  await page("agents"); await b.evaluate("history.back()"); await b.wait(ED, 5000);
  ok(await boxWith("hall") === "say Book the hall for May", "and after the browser's Back", await inBox());

  // Written on from there with the keyboard: the cursor stands after the words.
  await b.evaluate(`document.querySelector(${JSON.stringify(ED)}).focus()`); await b.settle(); await b.send("Input.insertText", { text: ", or June" }); await b.settle();
  // Another task has its own box, and each keeps its own words.
  await page(`task-${thanks}`);
  ok(await inBox() === "", "another task's box does not show them", await inBox());
  await b.write(ED, "say Cards or a cake?");
  await page(`task-${fair}`);
  ok(await boxWith("June") === "say Book the hall for May, or June", "back in the first task its words are there, the added ones too, and only its own", await inBox());

  // A file added to the reply stays with it.
  fs.writeFileSync(`${w.base}/prices.txt`, "hall 40\n");
  await attach();
  // Changed on the disk since: the reply holds it as it was when it was added.
  fs.writeFileSync(`${w.base}/prices.txt`, "hall 400, and a deposit\n");
  await page("overview"); await page(`task-${fair}`);
  await b.until(`!!document.querySelector("#cm-chips .cm-chip")`, "the file's chip again", 3000).catch(() => {});
  ok(await chips() === "prices.txt" && await inBox() === "say Book the hall for May, or June", "a file added to the reply is still on it, once, also when it changed on the disk since", `${await chips()} | ${await inBox()}`);
  await w.shot("draft-kept.png");

  // The page loaded again: the words are there, in each task its own. The file is not, and no chip says it is.
  await b.reload(); await b.wait(ED, 20000);
  ok(await boxWith("June") === "say Book the hall for May, or June" && await chips() === "", "the words are there after the page loads again", `${await chips()} | ${await inBox()}`);
  await page(`task-${thanks}`);
  ok(await boxWith("cake") === "say Cards or a cake?", "in the other task too, its own", await inBox());

  // One that ends in a command half typed opens no list by itself; the list is there again once the person is in the box.
  await b.write(ED, "/com"); const typed = await b.evaluate(`!!document.querySelector("#cm-menu")`);
  await page("usage"); await page(`task-${thanks}`); await boxWith("/com");
  const alone = await b.evaluate(`!!document.querySelector("#cm-menu")`);
  await b.tap(ED); await b.until(`!!document.querySelector("#cm-menu")`, "the list", 3000).catch(() => {});
  ok(typed && !alone && await b.evaluate(`!!document.querySelector("#cm-menu")`), "a half-typed command comes back without its list, which opens once the box is used", JSON.stringify({ typed, alone }));
  await b.key("Escape");

  // Taken out by hand, it stays out.
  await b.write(ED, ""); await page("usage"); await page(`task-${thanks}`);
  ok(await inBox() === "", "words taken out of the box do not come back", await inBox());

  // Sent, it is not in the box any more, now or later, and went as it was written.
  await page(`task-${fair}`); await boxWith("June");
  await b.click("#followup-send");
  await waitFor(async () => (await get(`/api/tasks/${fair}`)).turns.length > 1, "the turn it starts");
  await page("usage"); await page(`task-${fair}`);
  const sent = (await get(`/api/tasks/${fair}`)).events.filter((e) => e.kind === "prompt").map((e) => e.data.text);
  ok(await inBox() === "" && sent.filter((t) => t === "say Book the hall for May, or June").length === 1, "a reply that was sent went once, and does not come back into the box", `${await inBox()} | ${JSON.stringify(sent)}`);

  // Written while the message before it is still on its way: that one goes, and this one stays through a load of the page.
  await b.write(ED, "say Ask the band");
  await b.send("Fetch.enable", { patterns: [{ urlPattern: `*/api/tasks/${fair}/prompt`, requestStage: "Request" }] });
  const leaves = b.next("Fetch.requestPaused");
  await b.click("#followup-send");
  const { requestId: slow } = await leaves;
  await b.settle();
  const held = await b.evaluate(`sessionStorage.getItem("workroom.draft.${fair}")`);
  await b.write(ED, "say And the baker");
  await b.send("Fetch.continueRequest", { requestId: slow });
  await b.send("Fetch.disable");
  await waitFor(async () => (await get(`/api/tasks/${fair}`)).events.some((e) => e.kind === "prompt" && e.data.text === "say Ask the band"), "the message to go");
  await b.settle(); await b.reload(); await b.wait(ED, 20000);
  ok(held === "say Ask the band" && await boxWith("baker") === "say And the baker", "a message on its way is kept until it went, and what was written meanwhile stays", `${held} | ${await inBox()}`);

  // Refused while another page is open, or once the task was opened again: words and file wait in its task's box.
  await page(`task-${thanks}`);
  for (const again of [false, true]) {
    await b.write(ED, "say A cake it is"); if (!again) await attach();
    await b.send("Fetch.enable", { patterns: [{ urlPattern: `*/api/tasks/${thanks}/prompt`, requestStage: "Request" }] });
    const held = b.next("Fetch.requestPaused");
    await b.click("#followup-send");
    const { requestId } = await held;
    await page("usage");
    // Opened again, the person is already typing in another field as the refusal comes.
    if (again) { await page(`task-${thanks}`); await b.evaluate(`document.querySelector("#jump").focus()`); await b.send("Input.insertText", { text: "fa" }); }
    await b.send("Fetch.fulfillRequest", { requestId, responseCode: 409, responseHeaders: [{ name: "content-type", value: "application/json" }],
      body: Buffer.from(JSON.stringify({ error: again ? "refused once more" : "made-up refusal" })).toString("base64") });
    await b.send("Fetch.disable");
    await b.until(`/${again ? "refused once more" : "made-up refusal"}/.test(document.querySelector("#toast")?.innerText ?? "")`, "the refusal said", 5000);
    if (!again) await page(`task-${thanks}`);
    ok(await boxWith("cake") === "say A cake it is" && await chips() === "prices.txt", `a reply refused after its page was left${again ? " and opened again" : ""} waits in its task's box, its file too`, `${await inBox()} | ${await chips()}`);
    if (again) {
      await b.settle(); await b.send("Input.insertText", { text: "ir" });
      const find = await b.evaluate(`document.querySelector("#jump").value`);
      ok(find === "fair" && await inBox() === "say A cake it is", "and what the person types in another field meanwhile stays there", `${find} | ${await inBox()}`);
      await b.type("#jump", ""); await b.evaluate("document.activeElement.blur()");
    }
  }

  // Sign out (offered to a browser that signed in with the page's password) leaves no words behind.
  await b.evaluate(`localStorage.setItem("workroom.signed-in", "1")`);
  await b.reload(); await b.wait(ED, 20000); await boxWith("cake");
  await b.evaluate(`window.__before = 1`);
  await b.tap("#corner-more"); await b.wait("#sign-out", 5000); await b.tap("#sign-out");
  await b.until("window.__before === undefined && document.readyState === 'complete'", "the page to load again", 10000);
  ok(await b.evaluate(`Object.keys(sessionStorage).filter((k) => k.startsWith("workroom.draft")).length`) === 0, "signing out leaves no half-written reply in the browser");
} catch (e) { await w.done(e); }
await w.done();
