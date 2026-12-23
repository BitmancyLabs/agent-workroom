// seconds: 20
// fits: crates/workroom/src/engine/ready.rs crates/workroom/web-app/src/views/settings/ProjectCheck.tsx
// A build made ready for new tasks, as a person sets it up and sees it: the command in the project's settings, how the
// build went (one that fails, then one that works), and what a new task says of it.
//   node pages-ready-build.mjs WORKROOM [PICTURE-FOLDER]
import { execFileSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-ready-build");
const { b, ok, get, post } = w;
const pid = w.project.id;
const project = async () => (await get("/api/state")).projects.find((x) => x.id === pid);

try {
  const git = (...words) => execFileSync("git", ["-C", w.project.path, "-c", "user.name=t", "-c", "user.email=t@example.invalid", ...words]);
  writeFileSync(`${w.project.path}/.gitignore`, "out/\n");
  git("add", ".gitignore"); git("commit", "-qm", "what is built is left out");

  await w.open("tasks");
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait("#ps-check-ready", 10000);
  ok(/The check above never uses it/.test(await b.text("#ps-check")) && !(await b.evaluate(`!!document.querySelector("#ps-check-ready-said")`)),
    "the settings say what it is for, and nothing of a build where none is asked for", await b.text("#ps-check"));
  await b.type("#ps-check-ready", "echo no such luck; exit 3");
  await b.click("#ps-check-save");
  await b.until(`/^Nothing is built yet: agents run tests of their own only/.test(document.querySelector("#ps-check-ready-said")?.textContent ?? "")`, "what it is still missing", 10000);
  ok(!(await project()).ready_said, "with no check nothing would use it, so nothing is built and the settings say so");
  await b.type("#ps-check-quick", "true");
  await b.click("#ps-check-save");
  await b.until(`/^The last build did not work: it ended with 3/.test(document.querySelector("#ps-check-ready-said")?.textContent ?? "")`, "the build that failed", 40000);
  ok(await b.evaluate(`(() => { const d = document.querySelector("#ps-check-ready-said details"); return !d.open && /no such luck/.test(d.querySelector("pre").textContent); })()`),
    "a build that fails says so in the open settings by itself, with what it printed folded under it", await b.text("#ps-check-ready-said"));
  await w.shot("ready-build-failed.png");

  await b.type("#ps-check-ready", "mkdir -p out && echo built > out/all");
  await b.click("#ps-check-save");
  await b.until(`/^Ready: built .* in \\d+ s, 1 MB\\. New tasks start from a copy of it\\.$/.test(document.querySelector("#ps-check-ready-said")?.textContent ?? "")`, "the build", 40000);
  ok((await project()).quick_check === "true", "one that works says when it was built, how long it took and its size, and the other fields stay as they were");
  await w.shot("ready-build-made.png");

  const id = (await post("/api/tasks", { project_id: pid, title: "Uses it", prompt: 'wr run_check {"command": "cat out/all"}', mode: "accept-edits" })).id;
  await post(`/api/tasks/${id}/start`);
  await b.goto(`${w.url}#task-${id}`);
  await b.until(`/test runs start from a copy of the project's ready-made build/.test(document.querySelector("#stream")?.textContent ?? "")`, "the task to say so", 40000);
  await waitFor(async () => (await get(`/api/tasks/${id}`)).task.state === "idle", "the turn to end");
  ok((await get(`/api/tasks/${id}`)).events.some((e) => e.kind === "say" && /passed/.test(e.data.text) && /built/.test(e.data.text)), "a new task's conversation says that its test runs start from a copy, and they do");
  await w.shot("ready-build-task.png");
} catch (e) { await w.done(e); }
await w.done();
