// seconds: 8
// fits: crates/workroom/web-app/src/task/TaskView.tsx crates/workroom/src/engine/standing.rs crates/workroom/src/engine/maker.rs
// An open task whose turn has ended while Workroom is still at what follows it (its check, its workflow, the bell): the
// page says "finishing up", and once that is over whose move it is, with no other event and no reload.
//   node pages-turn-over.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { startWorkroom, waitFor } from "./kitpage.mjs";

// While this file is there, what follows a turn waits at its end (test_hooks.rs).
let hold;
const w = await startWorkroom("pages-turn-over", { env: (base) => { hold = `${base}/hold`; return { WORKROOM_TEST_NOTICE_HOLD: hold }; } });
const { b, ok, get, post } = w;
const pill = () => b.evaluate("document.querySelector('#t-state')?.textContent");
const says = (words) => b.until(`document.querySelector('#t-state')?.textContent === ${JSON.stringify(words)}`, words, 15000).catch(() => {});

let error;
try {
  const id = (await post("/api/tasks", { project_id: w.project.id, title: "Talks back", prompt: "say Ready." })).id;
  await b.evaluate(`location.hash = "task-${id}"`);
  await b.reload();
  await b.wait("#stream", 20000);
  fs.writeFileSync(hold, "");
  await b.click("#act-start");
  await waitFor(async () => fs.readFileSync(hold, "utf8") === "waits", "what follows the turn to begin", 40000);
  await says("finishing up");
  ok(await pill() === "finishing up", "a turn has ended and what follows it goes on: the open task says so", await pill());

  fs.rmSync(hold);
  await waitFor(async () => (await get(`/api/tasks/${id}`)).task.move?.why === "answer", "the server to say that the answer is there", 20000);
  await says("answer ready to read");
  ok(await pill() === "answer ready to read", "once that is over the open task says its answer is there to read", await pill());
} catch (e) { error = e; } finally { await w.done(error); }
