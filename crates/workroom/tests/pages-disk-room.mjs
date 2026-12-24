// seconds: 12
// fits: crates/workroom/src/engine/disk_room.rs crates/workroom/web-app/src/task/Conversation.tsx
// The disk is short of room as a new task starts: its conversation says how much is free and which tasks hold the most of
// what a build makes again, each with a button. Pressed, the build files there go and all else stays, and the line says so.
//   node pages-disk-room.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import path from "node:path";
import { git, startWorkroom, waitFor } from "./kitpage.mjs";

const MB = 1 << 20;
const clock = path.join(fs.mkdtempSync("/tmp/wr-disk-room-"), "clock");
fs.writeFileSync(clock, "0"); // a look at the disk each second
const w = await startWorkroom("pages-disk-room", { env: { WORKROOM_TEST_CLOCK_FILE: clock, WORKROOM_TEST_MINUTE_SECS: "1",
  WORKROOM_MACHINE_FREE_DISK: "20", WORKROOM_TEST_FREE_BYTES: String(6 * 1024 * MB) } });
const { b, ok, get, post } = w;

try {
  fs.writeFileSync(`${w.repo}/.gitignore`, "target/\n");
  fs.writeFileSync(`${w.repo}/pom.xml`, "<project/>\n");
  git(w.repo, "add", "-A"); git(w.repo, "commit", "-q", "-m", "a project that is built");
  const start = async (title, project = w.project.id) => {
    const t = (await post("/api/tasks", { project_id: project, title, prompt: "say ready" })).id;
    await post(`/api/tasks/${t}/start`);
    await waitFor(async () => (await get(`/api/tasks/${t}`)).task.state === "idle", `${title} to be at rest`);
    return t;
  };
  const other = `${w.base}/fair`;
  fs.mkdirSync(other); git(other, "init", "-q", "-b", "main"); fs.writeFileSync(`${other}/a.txt`, "a\n"); git(other, "add", "-A"); git(other, "commit", "-q", "-m", "a");
  const fair = (await post("/api/projects", { path: other, name: "Autumn fair" })).id;
  const holds = [["Spring catalogue for the shop, with every picture", 24], ["Prices", 12]];
  const wt = {};
  const big = [];
  await w.restart(); // its first look comes once the tasks are there
  for (const [title, mb] of holds) {
    const t = await start(title);
    big.push(t);
    wt[t] = (await get(`/api/tasks/${t}`)).task.worktree;
    fs.mkdirSync(`${wt[t]}/target`);
    fs.writeFileSync(`${wt[t]}/target/app.jar`, Buffer.alloc(mb * MB, 7));
    fs.writeFileSync(`${wt[t]}/letter.txt`, "mine\n");
  }
  await w.restart();
  let fresh = 0;
  await waitFor(async () => {
    fresh = await start("Newest");
    return (await get(`/api/tasks/${fresh}`)).events.some((e) => e.data?.disk_short?.length === 2);
  }, "a new task to say that the disk is short", 40000);
  await b.goto(`${w.url}#task-${fresh}`);
  await b.wait(".disk-short .disk-short-clear", 20000);
  const names = () => b.evaluate("[...document.querySelectorAll('.disk-short-clear')].map((e) => e.innerText)");
  const first = `Remove the build files of “${holds[0][0]}” (24 MB)`, second = "Remove the build files of “Prices” (12 MB)";
  ok(JSON.stringify(await names()) === JSON.stringify([first, second]) && /The disk is nearly full: 6 GB are free, and Workroom tries to keep 20 GB free/.test(await b.text(".disk-short-lead")),
    "a new task says how much is free and which tasks hold the most, the biggest first, each with a button", await b.text(".disk-short"));
  await w.shot("disk-room.png");
  for (const [width, height] of [[950, 865], [710, 865], [390, 844]]) {
    await b.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 2, mobile: false });
    await b.settle();
    ok(await w.fits(), `it fits a window ${width} wide`);
    await w.shot(`disk-room-${width}.png`);
  }
  await b.send("Emulation.clearDeviceMetricsOverride", {});
  await w.press(first, ".disk-short-clear");
  await b.until("/: 24 MB removed/.test(document.querySelector('.disk-short-gone')?.innerText ?? '')", "the line to say what went", 10000);
  ok(!fs.existsSync(`${wt[big[0]]}/target`) && fs.readFileSync(`${wt[big[0]]}/letter.txt`, "utf8") === "mine\n" && fs.existsSync(`${wt[big[1]]}/target/app.jar`)
    && JSON.stringify(await names()) === JSON.stringify([second]), "pressed, that task's build files are gone, its other files and the other task's stay", await b.text(".disk-short"));
  await w.shot("disk-room-pressed.png");
  // Told in another project of the same organization, the task that is left is named with its own.
  await w.restart();
  await waitFor(async () => {
    fresh = await start("Fair", fair);
    return (await get(`/api/tasks/${fresh}`)).events.some((e) => e.data?.disk_short?.length === 1);
  }, "a new task of the other project to say so", 40000);
  await b.goto(`${w.url}#task-${fresh}`); await b.wait(".disk-short .disk-short-clear", 20000);
  ok(JSON.stringify(await names()) === JSON.stringify([`Remove the build files of “Prices” in the project ${w.project.name} (12 MB)`]), "a task of another project is named with its project", String(await names()));
  await b.goto(`${w.url}#task-${big[0]}`);
  await b.until("/You removed this task's build files \\(24 MB\\)/.test(document.querySelector('#stream')?.innerText ?? '')", "that task's conversation to say so", 10000);
} catch (e) { await w.done(e); }
await w.done();
