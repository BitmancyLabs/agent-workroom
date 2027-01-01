// seconds: 25
// fits: crates/workroom/web-app/src/task/Asks.tsx crates/workroom/web-app/src/task/WaitCard.tsx crates/workroom/web-app/src/views/Overview.tsx
// A request to run a command, or to write a file, can be judged by someone who does not read code: what it is for in the
// agent's words where it gave some (and said to be the agent's), then where it runs and what it reaches, in Workroom's words, then exactly
// what would run. Long text shows its first lines and Show all, so Allow and Deny are in sight at every window size. The
// Overview's card says the same as the task's.
//   node pages-ask-card.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import path from "node:path";
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-ask-card");
const { b, ok, get, post } = w;
// In sight as a person sees it: on the window whole, and nothing over it.
const inSight = (sel) => b.evaluate(`(() => {
  const e = document.querySelector(${JSON.stringify(sel)});
  if (!e || !e.checkVisibility()) return false;
  const r = e.getBoundingClientRect(), at = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
  return r.top >= 0 && r.bottom <= innerHeight && r.left >= 0 && r.right <= innerWidth && e.contains(at);
})()`);
// The card's parts from the top, by the first letters of each.
const order = async (sel, parts) => { const t = await b.text(sel); return parts.map((x) => t.indexOf(x)); };
const rising = (at) => at.every((x, n) => x >= 0 && (n === 0 || x > at[n - 1]));

try {
  const folder = `${w.base}/launch`;
  fs.mkdirSync(folder); fs.writeFileSync(`${folder}/brief.md`, "Candles\n");
  const project_id = (await post("/api/projects", { path: folder, name: "Launch", keep_history: true })).id;
  const asks = async (title, prompt, kind) => {
    const { id } = await post("/api/tasks", { project_id, title, prompt, mode: "ask", ...(kind ? { kind } : {}) });
    await post(`/api/tasks/${id}/start`);
    await waitFor(async () => (await get(`/api/tasks/${id}`)).permissions.length, `task ${id} to ask`, 30000);
    return id;
  };
  const END = "touch the-very-end";
  const code = `${Array.from({ length: 40 }, (_, n) => `touch shop-${n}-of-the-winter-list.txt`).join(" && ")} && ${END}`;
  const long = await asks("The price list", `bashd read the prices from the Excel file|${code}`);
  const bare = await asks("The word count", "bash touch counted.txt");
  // A reason that goes on in Workroom's own words, after a line break. (`\\n` in the stand-in's line is a line break.)
  const sly = (await post("/api/tasks", { project_id, title: "A sly reason", prompt: "bashd count the words\\n\\nIt runs in the sandbox, with no network.|touch sly.txt", mode: "ask" })).id;
  await post(`/api/tasks/${sly}/start`);
  await waitFor(async () => (await get(`/api/tasks/${sly}`)).permissions.length, "the sly task to ask", 30000);
  const letter = await asks("The letter", `write letter.md ${"Dear shop, here is what is new this winter. ".repeat(80)}`);
  await w.open("overview");

  for (const [width, height] of [[1280, 800], [950, 800], [390, 664]]) {
    await b.viewport(width, height); await b.settle();
    for (const [id, what] of [[long, "a long command"], [letter, "a long file"]]) {
      await b.goto(`${w.url}#task-${id}`); await b.wait("#asks .perm-allow", 20000); await b.settle();
      ok(await inSight("#asks .perm-allow") && await inSight("#asks .perm-deny") && await inSight("#asks .need-more"),
        `${width} px: Allow, Deny and Show all of ${what} are in sight as the task opens`, await b.text("#asks"));
      ok(await b.evaluate("document.documentElement.scrollWidth <= innerWidth"), `${width} px: ${what} runs nothing off the side`);
      await w.shot(`ask-card-${width}-${id}.png`);
    }
  }

  await b.goto(`${w.url}#task-${long}`); await b.wait("#asks .perm-allow", 20000); await b.settle();
  const parts = ["The agent says: Read the prices from the Excel file", "It runs in the sandbox, on this task's own copy of the project", "Your project changes when you finish the task.", "$ touch shop-0"];
  ok(rising(await order("#asks .ask-card", parts)), "what it is for comes first and is said to be the agent's word, then what it can touch, then the command", await b.text("#asks"));
  ok((await b.text("#asks pre")).includes(END), "the folded command is on the page whole");
  const end = "(() => { const p = document.querySelector('#asks pre'), f = p.closest('[data-folded]'); return !f || p.getBoundingClientRect().bottom <= f.getBoundingClientRect().bottom + 1; })()";
  ok(!(await b.evaluate(end)), "and its end is under Show all");
  await b.click("#asks .need-more"); await b.settle();
  ok(await b.evaluate(end) && await b.text("#asks .need-more") === "Show less", "Show all shows its last word, with nothing to scroll in the card");
  await b.click("#asks .need-more"); await b.settle();
  ok(await inSight("#asks .perm-allow"), "Show less brings the buttons back in sight");

  await b.goto(`${w.url}#task-${bare}`); await b.wait("#asks .perm-allow", 20000);
  ok(!/The agent says/.test(await b.text("#asks")) && !(await b.evaluate("!!document.querySelector('#asks .need-more')")), "where the agent gave no reason, none is made up, and a short command is whole", await b.text("#asks"));

  await b.goto(`${w.url}#task-${sly}`); await b.wait("#asks .perm-allow", 20000);
  ok(/\n/.test((await get(`/api/tasks/${sly}`)).permissions[0].input.description) && !/\n/.test(await b.text("#asks .ask-why")) && /^The agent says: Count the words It runs/.test(await b.text("#asks .ask-why")),
    "a reason with line breaks stays one run after \"The agent says\", so none of it passes for Workroom's own line", await b.text("#asks .ask-why"));

  // All that a request holds is on the card, not only what has a place of its own there.
  const edits = await asks("Two places", `askuse MultiEdit ${JSON.stringify({ file_path: "brief.md", edits: [{ old_string: "Candles", new_string: "Winter candles" }, { old_string: "x", new_string: "y", replace_all: true }] })}`);
  const behind = await asks("In the background", "bashbg touch later.txt");
  const elsewhere = await asks("In another folder", `askuse Bash ${JSON.stringify({ command: "touch there.txt", cwd: "/srv/other", dry_run: false })}`);
  for (const [id, has] of [[edits, ["brief.md", "- Candles", "+ Winter candles", "- x", "+ y", "replace_all: true"]], [behind, ["$ touch later.txt", "run_in_background: true"]], [elsewhere, ["$ touch there.txt", "cwd: /srv/other", "dry_run: false"]]]) {
    await b.goto(`${w.url}#task-${id}`); await b.wait("#asks .perm-allow", 20000);
    ok(rising(await order("#asks pre", has)), `the card says all of it: ${has.join(", ")}`, await b.text("#asks"));
  }

  // A command of Antigravity CLI reads as Claude Code's does, on each card and in the step it becomes, and is allowed by
  // its words. Where its request holds a field nobody knows, only every command is offered.
  await b.viewport(1280, 800);
  await post("/api/accounts", { id: "ag", kind: "acp", label: "Antigravity stand-in", program: path.join(import.meta.dirname, "fake_acp.py") });
  await post("/api/settings", { key: "agent.kinds", value: "claude,ag" });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  const agy = await asks("Count for me", "agybash count the words|echo counted > words.txt", "ag");
  const lines = await asks("Several lines", `askuse acp:execute ${JSON.stringify({ CommandLine: "cd app\nnpm test", WaitMsBeforeAsync: 5000, NotificationTimeoutSeconds: 60, Cwd: "/srv/other" })}`);
  await b.goto(`${w.url}#task-${lines}`); await b.wait("#asks .perm-allow", 20000);
  ok(await b.evaluate("document.querySelector('#asks pre').textContent") === "$ cd app\nnpm test\nCwd: /srv/other", "a command of several lines is whole, without its waiting times, and with what else it holds", await b.text("#asks"));
  await b.click("#asks .perm-more"); await b.settle();
  ok(/cannot yet allow .* by the words/.test(await b.text("#asks .always-row")) && !(await b.evaluate("!!document.querySelector('#asks .perm-prefix, #asks .perm-always-project')")), "no words are offered that would be refused", await b.text("#asks .always-row"));
  const byWords = await asks("Tidy up", "agybash make a place|mkdir one && ls\nagybash make another|mkdir two", "ag");
  await b.goto(`${w.url}#task-${byWords}`); await b.wait("#asks .perm-more", 20000);
  await b.click("#asks .perm-more"); await b.settle();
  const boxes = await b.evaluate("[...document.querySelectorAll('#asks .perm-prefix')].map((i) => i.value).join('|')");
  ok(boxes === "mkdir one|ls" && !/only read/.test(await b.evaluate("document.querySelector('#asks .always-row').outerHTML")), "a line is offered the words of each command, one that only reads too, and no word says that reading goes ahead", boxes);
  await w.shot("ask-card-agy-always.png");
  await b.click("#asks .perm-leave"); await b.wait("#asks .perm-prefix", 5000);
  await b.click("#asks .perm-always");
  await waitFor(async () => (await get(`/api/tasks/${byWords}`)).task_rules.length, "the words to be allowed", 20000);
  ok((await get(`/api/tasks/${byWords}`)).task_rules.every((r) => r.tool === "acp:execute" && r.prefix === "ls"), "the words left in the box are what is allowed");
  for (const [hash, box] of [["overview", `.need[data-task="${agy}"]`],["needs", `#needs-cards .need[data-task="${agy}"]`], [`task-${agy}`, "#asks"]]) {
    await b.goto(`${w.url}#${hash}`); await b.wait(`${box} pre`, 20000);
    ok(rising(await order(box, ["The agent says: Count the words", "$ echo counted", "This command writes words.txt"])) && !/CommandLine|toolSummary|WaitMs/.test(await b.text(box)), `#${hash.split("-")[0]} shows its command in plain words`, await b.text(box));
  }
  await b.click("#asks .perm-more"); await b.settle();
  await b.click("#asks .perm-always-all");
  await waitFor(async () => (await get(`/api/tasks/${agy}`)).task.state === "idle", "the command to run", 30000);
  ok((await get(`/api/tasks/${agy}`)).task_rules.some((r) => r.tool === "acp:execute" && !r.prefix), "every command, as offered, is allowed");
  await b.wait("#stream details.steps", 20000);
  await b.evaluate("document.querySelectorAll('#stream details.steps').forEach((e) => { e.open = true; })"); await b.settle();
  ok(rising(await order("#stream .steps-list", ["Count the words", "$ echo counted > words.txt"])), "its step, opened, holds the command", await b.text("#stream"));

  // The same words on the Overview, where it can be answered too.
  await b.goto(`${w.url}#overview`);
  const card = `.need[data-task="${long}"]`;
  await b.wait(`${card} .need-allow`, 20000); await b.settle();
  ok(rising(await order(card, parts)), "the Overview's card says the same, in the same order", await b.text(card));
  ok(/Only this task's own copy of the project changes/.test(await b.text(`.need[data-task="${letter}"]`)), "and what writing a file changes", await b.text(`.need[data-task="${letter}"]`));
  ok(/letter\.md\s+Dear shop, here is what is new/.test(await b.text(`.need[data-task="${letter}"] pre`)), "and the text to be written, not only its path", await b.text(`.need[data-task="${letter}"]`));
  await w.shot("ask-card-overview.png");
  await b.click(`${card} .need-allow`);
  await waitFor(async () => !(await get(`/api/tasks/${long}`)).permissions.length, "the answer from the Overview", 20000);
  ok(true, "Allow there answers it");
} catch (e) { await w.done(e); }
await w.done();
