// seconds: 25
// fits: crates/workroom/web-app/src/task/Crossings.tsx crates/workroom/web-app/src/task/AlwaysWhere.tsx crates/workroom/web-app/src/views/settings/ProjectDirections.tsx crates/workroom/src/engine/messages/always.rs
// Messages from one project to another that the person always allows, on the page: the third choice of the card and what is
// read before it counts; the line on a message that went unasked, with the way to where it is set; both projects' settings
// with Stop; and the same at a phone's width.
//   node pages-crossing-always.mjs WORKROOM [PICTURE-FOLDER]
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-crossing-always");
const { b, ok, get, post, turn } = w;
const idle = async (id) => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length > 0; };
const cards = async () => (await get("/api/state")).crossings;
const came = async (id) => (await get(`/api/tasks/${id}/messages`)).messages.filter((m) => m.dir === "in").map((m) => m.text);
const allowed = async (id) => { const d = await get(`/api/projects/${id}/directions`); return [d.out.length, d.in.length].join(); };
const wide = () => b.evaluate("document.documentElement.scrollWidth - document.documentElement.clientWidth");
const has = (css) => b.evaluate(`!!document.querySelector(${JSON.stringify(css)})`);

async function project(name) {
  const repo = `${w.base}/${name}`;
  fs.mkdirSync(repo);
  const git = (...args) => execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", ...args], { cwd: repo, stdio: "ignore" });
  git("init", "-q", "-b", "main"); fs.writeFileSync(`${repo}/README.md`, "# x\n"); git("add", "-A"); git("commit", "-q", "-m", "first");
  return (await post("/api/projects", { path: repo, name, start_tracking: false })).id;
}
async function started(project_id, title) {
  const id = (await post("/api/tasks", { project_id, title, prompt: "say ready" })).id;
  await post(`/api/tasks/${id}/start`);
  await waitFor(() => idle(id), `${title} to start`);
  return id;
}
const send = (task, call) => turn(task, `wr send_message ${JSON.stringify(call)}`);
async function ask(task, call) {
  const had = new Set((await cards()).map((c) => c.id));
  await send(task, call);
  return waitFor(async () => (await cards()).find((c) => !had.has(c.id)), "the card");
}
const at = (c) => `#needs-list .crossing[data-crossing="${c.id}"]`;
const gone = (c) => b.until(`!document.querySelector(${JSON.stringify(at(c))})`, "the card to go", 10000);
const buttons = (c) => b.evaluate(`[...document.querySelectorAll('${at(c)} .need-actions button')].map((x) => [x.className.match(/crossing-[a-z-]+/)[0], x.dataset.variant ?? "", x.innerText.trim()])`);
const settings = async () => { await b.wait("#ps-directions .direction-row, #ps-directions-none", 20000); return b.text("#ps-directions"); };
const shut = async () => { await b.click("#ps-close"); await b.until("document.querySelector('#project-settings').hidden", "the settings to close", 10000); };

try {
  const site = await project("Site"), printer = await project("Printer");
  const plan = await started(site, "Rename the plan"), press = await started(printer, "Clean the press");
  const MEANS = "From now on, messages from Site to Printer go without being shown to you first, also when the agent that writes one has read web pages or other text from outside, while messages from Printer to Site still ask you. You can stop it in the settings of either project.";

  // ------------------------------------------------------------------------ the third choice, read before it counts
  const first = await ask(plan, { project: "Printer", text: "First" });
  await w.open("needs");
  await b.wait(`${at(first)} .crossing-always`, 10000);
  let row = await buttons(first);
  ok(row.map((x) => x[0]).join() === "crossing-allow,crossing-refuse,crossing-always" && row[2][2] === "Always allow from Site to Printer", "the third choice names both projects, and is the last", JSON.stringify(row));
  const paint = (css) => b.evaluate(`getComputedStyle(document.querySelector('${at(first)} ${css}')).backgroundColor`);
  ok(await paint(".crossing-always") === await paint(".crossing-refuse") && await paint(".crossing-always") !== await paint(".crossing-allow"), "it is not the marked button");
  await b.click(`${at(first)} .crossing-always`);
  await b.wait(`${at(first)} .crossing-sure`, 5000);
  ok(await b.text(`${at(first)} .crossing-sure`) === MEANS, "one press says what the person gives up", await b.text(`${at(first)} .crossing-sure`));
  row = await buttons(first);
  ok(row.map((x) => x[0]).join() === "crossing-always-no,crossing-always-yes" && await b.evaluate("document.activeElement.classList.contains('crossing-always-no')"), "the way back is the first and marked button, and has the focus", JSON.stringify(row));
  ok(await allowed(site) === "0,0" && !(await came(press)).length, "nothing counts before it is confirmed");
  await w.shot("crossing-always-sure.png");
  await b.click(`${at(first)} .crossing-always-no`);
  await b.wait(`${at(first)} .crossing-allow`, 5000);
  ok(!(await has(`${at(first)} .crossing-sure`)) && await allowed(site) === "0,0", "Go back leaves the card as it was");
  await b.click(`${at(first)} .crossing-always`);
  await b.click(`${at(first)} .crossing-always-yes`);
  await gone(first);
  ok(await allowed(site) === "1,0" && await allowed(printer) === "0,1" && (await came(press)).join() === "First", "confirmed, the message goes and the direction is allowed");

  // ------------------------------------------------------------------------ one that went unasked says so, and where that is set
  await send(plan, { project: "Printer", text: "Second" });
  ok(!(await cards()).length && (await came(press)).join() === "First,Second", "a later one goes with no card");
  await b.goto(`${w.url}#task-${press}`);
  await b.wait("#stream .always-allowed .always-where", 20000);
  ok(/came from another project without asking you/.test(await b.text("#stream .always-allowed")), "the receiving conversation says so", await b.text("#stream .always-allowed"));
  await b.goto(`${w.url}#task-${plan}`);
  await b.until("/went to another project without asking you/.test(document.querySelector('#stream .always-allowed')?.innerText ?? '')", "the sender's conversation to say so", 20000);
  await b.click("#stream .always-where");
  let words = await settings();
  ok(/Agents of this project can message Printer without asking you/.test(words) && /allowed by you, .*ago/.test(words), "its link opens the sending project's settings, which list it with who and when", words);
  await shut();

  // ------------------------------------------------------------------------ why one asks although it is allowed
  const more = await started(printer, "Order ink");
  const second = await ask(plan, { project: "Printer", text: "Which of you" });
  await w.open("needs");
  await b.wait(at(second), 10000);
  words = await b.text(at(second));
  ok(/Messages from Site to Printer are always allowed, but this one waits for you\. When it was sent: that project has more than one open task it could go to\./.test(words) && !(await has(`${at(second)} .crossing-always`)), "a card in a direction that is allowed says why it asks, and does not offer it again", words);
  await b.click(`${at(second)} .crossing-refuse`);
  await gone(second);
  await post(`/api/tasks/${more}/discard`);

  // ------------------------------------------------------------------------ a phone: the card, the receiving project's settings, Stop
  await b.viewport(390, 844);
  const back = await ask(press, { project: "Site", text: "From the press" });
  await b.wait(`${at(back)} .crossing-always`, 10000);
  const sizes = await b.evaluate(`[...document.querySelectorAll('${at(back)} .need-actions button')].map((x) => { const r = x.getBoundingClientRect(); return [r.left >= 0 && r.right <= innerWidth, r.height >= 40, x.scrollWidth <= x.clientWidth + 1]; }).flat()`);
  ok(sizes.length === 9 && sizes.every(Boolean) && await wide() <= 0 && (await buttons(back))[2][2] === "Always allow from Printer to Site", "on a phone all three choices are whole and big enough, in the same words", JSON.stringify(sizes));
  await w.shot("crossing-always-phone.png");
  await b.click(`${at(back)} .crossing-always`);
  await b.wait(`${at(back)} .crossing-sure`, 5000);
  ok(/messages from Printer to Site go without being shown to you first/.test(await b.text(`${at(back)} .crossing-sure`)) && /while messages from Site to Printer are always allowed already/.test(await b.text(`${at(back)} .crossing-sure`)) && await wide() <= 0,
    "it does not say that the other direction asks when that is allowed too", await b.text(`${at(back)} .crossing-sure`));
  await b.click(`${at(back)} .crossing-always-no`);
  await b.click(`${at(back)} .crossing-refuse`);
  await gone(back);
  await b.goto(`${w.url}#task-${press}`);
  await b.wait("#stream .always-where", 20000);
  await b.click("#stream .always-where");
  words = await settings();
  ok(/Agents of Site can message this project without asking you/.test(words) && await wide() <= 0, "the receiving project's settings show the same line", words);
  await w.shot("crossing-always-settings-phone.png");
  await b.click("#ps-directions .direction-stop");
  await b.wait("#ps-directions-none", 10000);
  ok(await allowed(site) === "0,0" && await allowed(printer) === "0,0", "Stop there ends it for both");
  await b.viewport();
  const third = await ask(plan, { project: "Printer", text: "After Stop" });
  ok(third.asks_why === "" && !(await came(press)).includes("After Stop"), "and the next message asks again");
} catch (e) {
  await w.done(e);
}
await w.done();
