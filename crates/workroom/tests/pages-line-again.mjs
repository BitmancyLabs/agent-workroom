// seconds: 25
// fits: crates/workroom/src/engine/line_again.rs crates/workroom/src/engine/turn_line.rs crates/workroom/src/engine/waits.rs crates/workroom/web-app/src/task/RoomLine.tsx
// A cut turn refused in line still shows "Start it now anyway" and "Take it out of the line" on the task page.
//   node pages-line-again.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-line-again");
const { b, ok, get, post } = w;
const pid = w.project.id;
const task = (id) => get(`/api/tasks/${id}`);
const says = (v) => v.events.filter((e) => e.kind === "say").map((e) => e.data.text);
const open = async (id) => { await b.goto(`${w.url}#task-${id}`); await b.wait(`#t-key[data-id="${id}"]`, 20000); };

const begun = async (title) => {
  const { id } = await post("/api/tasks", { project_id: pid, title, prompt: "say ready", agent: "ada" });
  await post(`/api/tasks/${id}/start`);
  await waitFor(async () => says(await task(id)).includes("ready"), `${title} first turn`);
  await post(`/api/tasks/${id}/prompt`, { text: "say cut-begun\nwaitfor go\nsay cut-ran" });
  await waitFor(async () => says(await task(id)).includes("cut-begun"), `${title} second turn`);
  return id;
};

try {
  await post("/api/orgs/default/agents", { name: "Ada", about: "Works", kind: "claude", instructions: "Work." });
  const one = await begun("Try now"), two = await begun("Take out");
  await post("/api/orgs/default/agents/ada/pause", { how: "stop" });
  for (const id of [one, two]) await waitFor(async () => (await task(id)).task.line?.for === "paused", `${id} paused`);
  await post("/api/budgets", { id: "one", scope: "item", measure: "turns", limit: 1, period: "total" });
  await post("/api/orgs/default/agents/ada/resume", { how: "all" });
  for (const id of [one, two]) await waitFor(async () => (await task(id)).task.line?.for === "refused", `${id} refused`);

  await open(one);
  // The page first draws what its list knew of the task, then what it reads for it: wait for the words themselves.
  await waitFor(() => b.evaluate("/tries again at /i.test(document.querySelector('[data-place-in-line]')?.innerText ?? '')"), "the time of the next try on the page");
  const buttons = await b.evaluate("({ now: !!document.querySelector('[data-line=now]'), out: !!document.querySelector('[data-line=out]'), words: document.querySelector('[data-place-in-line]').innerText })");
  ok(buttons.now && buttons.out && /tries again at /i.test(buttons.words),
    "refused cut turn shows retry time, Start it now anyway, and Take it out of the line", JSON.stringify(buttons));

  await post("/api/budgets/one", { limit: 9 });
  await b.click('[data-line="now"]');
  await waitFor(async () => says(await task(one)).filter((s) => s === "cut-begun").length === 2, "cut turn to restart at once");
  await w.go(one);
  await waitFor(async () => says(await task(one)).includes("cut-ran") && (await task(one)).task.state === "idle", "cut turn to finish");
  ok(says(await task(one)).filter((s) => s === "cut-ran").length === 1, "Start it now anyway runs the cut turn once without waiting");

  await open(two);
  await b.wait('[data-place-in-line] [data-line="out"]', 10000);
  await b.click('[data-line="out"]');
  await waitFor(async () => !(await task(two)).task.line && !(await task(two)).task.waits, "task to leave the line");
  ok(true, "Take it out of the line removes the refused cut turn");
  await w.done();
} catch (e) {
  await w.done(e);
}
