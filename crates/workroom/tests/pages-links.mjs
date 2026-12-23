// Links between tasks on the page: a link made from a task's Details, from that task's side, checked against what the
// API then holds; the Overview's list of work that waits on other tasks and the board's mark; the link taken away; the
// goal a task is in, said in its Details; a task that starts by itself after another.
//   node pages-links.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom } from "./kitpage.mjs";

const w = await startWorkroom("pages-links");
const { b, ok, get, post, pick } = w;
const linksOf = async (id) => (await get(`/api/tasks/${id}/links`)).links;

try {
  const pid = w.project.id;
  await post("/api/orgs/default/goals", { name: "Ship it" });
  const schema = await post("/api/tasks", { project_id: pid, title: "Schema", prompt: "say a" });
  const page = await post("/api/tasks", { project_id: pid, title: "Page", prompt: "say b", goal: "ship-it" });

  // The task's Details: its goal, and no links yet.
  await b.goto(`${w.url}#task-${page.id}`);
  await b.wait("#d-links #link-as", 20000);
  // The goal and the links are read after the Details first show: wait for both, not for the first box alone.
  const goalAndNoLinks = "/No links/.test(document.querySelector('#d-links')?.textContent ?? '') && document.querySelector('#d-goal')?.textContent === 'Ship it'";
  await b.until(goalAndNoLinks, "the Details to show the goal and no links", 10000).catch(() => {});
  ok(await b.evaluate(goalAndNoLinks), "a task's Details says its goal, and that it has no links yet", await b.text("#details"));

  // Waits on: from this task's side, the other task picked by its title.
  ok(await b.evaluate("document.querySelector('#link-as').dataset.value === 'blocked_by'"), "a new link starts as Waits on");
  await pick("#link-task", "Schema");
  await b.click("#link-add");
  await b.wait(`#d-links [data-as=blocked_by] [data-task="${schema.id}"]`, 10000);
  const made = await linksOf(page.id);
  ok(made.length === 1 && made[0].as === "blocked_by" && made[0].task.id === schema.id && (await linksOf(schema.id))[0].as === "blocks",
    "Link makes the link from this task's side: it waits on the other, which blocks it", JSON.stringify(made));
  ok(/Waits on\s*Schema/.test(await b.text("#d-links")), "the Details list the link in words", await b.text("#d-links"));

  // The Overview lists what waits, and the board marks it.
  await w.open("overview");
  await b.wait(`#overview-waiting [data-task="${page.id}"]`, 10000);
  ok(/Page/.test(await b.text("#overview-waiting")) && /waits on “Schema”/.test(await b.text("#overview-waiting")),
    "the Overview lists a task that waits on another, with what it waits on", await b.text("#overview-waiting"));
  ok(/waits on a task/.test(await b.text(`#board [data-task="${page.id}"]`)), "the board marks a card that waits on a task", await b.text(`#board [data-task="${page.id}"]`));
  await w.shot("links-overview.png");

  // The link taken away with its ×: the Overview lists nothing then.
  await b.goto(`${w.url}#task-${page.id}`);
  await b.wait("#d-links .link-remove", 10000);
  await w.shot("links-details.png");
  await b.click("#d-links .link-remove");
  await b.until("/No links/.test(document.querySelector('#d-links').innerText)", "the link to be gone");
  ok((await linksOf(page.id)).length === 0 && (await get("/api/record?limit=1000")).entries.some((e) => e.action === "link.remove"),
    "× takes the link away, and the record says so");
  await w.open("overview");
  ok(!(await b.evaluate("!!document.querySelector('#overview-waiting')")), "with nothing waiting, the Overview shows no such list");

  // Starts after: only while the task has not started, and only for tasks of its project. The task then says what it
  // waits for where a task in line does, and can be started without waiting.
  await b.goto(`${w.url}#task-${page.id}`);
  await b.wait("#d-links #link-as", 20000);
  await pick("#link-as", "Starts after");
  await pick("#link-task", "Schema");
  await b.click("#link-add");
  await b.wait("[data-place-in-line] [data-line=now]", 10000);
  ok(/Starts when “Schema” is finished/.test(await b.text("[data-place-in-line]")) && /Starts after\s*Schema/.test(await b.text("#d-links"))
    && /Starts when “Schema” is finished/.test(await b.text("#t-state")) && !(await b.evaluate("!!document.querySelector('#t-start')")),
    "Starts after makes the task wait for the other, and it says so", `${await b.text("[data-place-in-line]")} | ${await b.text("#d-links")}`);
  await w.shot("links-starts-after.png");
  await b.viewport(390, 800);
  await b.wait("[data-place-in-line] [data-line=now]", 10000);
  ok(await b.evaluate("(() => { const r = document.querySelector('[data-place-in-line] [data-line=now]').getBoundingClientRect(); return r.width > 0 && r.right <= innerWidth && r.bottom <= innerHeight; })()"),
    "on a phone the same line and its button are there");
  await w.shot("links-starts-after-phone.png");
  await b.click("[data-place-in-line] [data-line=now]");
  await b.until("!document.querySelector('[data-place-in-line]')", "the task to start", 20000);
  ok((await get(`/api/tasks/${page.id}`)).turns.length === 1 && (await linksOf(page.id))[0].starts === false, "Start it now starts it without waiting");
} catch (e) { await w.done(e); }
await w.done();
