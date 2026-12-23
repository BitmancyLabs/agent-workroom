// seconds: 8
// fits: crates/worktree/src/left_out.rs crates/workroom/src/folders.rs crates/workroom/src/first_project.rs crates/workroom/web-app/src/pages/Project.tsx crates/workroom/web-app/src/views/AddProject.tsx
// Adding a plain folder, as somebody who knows nothing of git or builds meets it, at a desktop's and a phone's width: one
// that is too big for an agent is said to be, before anything else, with its biggest parts and what to do; one with a
// real program in it is counted as it is taken in, and the project's page names once what is left out.
//   node pages-left-out.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import path from "node:path";
import { startWorkroom } from "./kitpage.mjs";

const MB = 1 << 20;
const w = await startWorkroom("pages-left-out", { env: { WORKROOM_TEST_COPY_BYTES: String(2 * MB) } });
const { b, ok, get } = w;
const STRANGE = /\b(git|commit\w*|branch|merge\w*|repository|worktree|sandbox\w*|cache\w*|build output|exclude\w*)\b/i;

const put = (top, file, bytes = 10) => { const at = `${w.base}/${top}/${file}`; fs.mkdirSync(path.dirname(at), { recursive: true }); fs.writeFileSync(at, Buffer.alloc(bytes, "x")); };
const both = async (sel, what, picture) => {
  for (const [width, height, name] of [[950, 800, "desktop"], [390, 844, "phone"]]) {
    await b.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 2, mobile: false });
    await b.settle();
    const said = await b.text(sel);
    ok(said.length > 40 && !STRANGE.test(said) && await w.fits(), `${what}, at a ${name}'s width: everyday words, and it fits`, said);
    await b.evaluate(`document.querySelector(${JSON.stringify(sel)}).scrollIntoView({ block: "center" })`);
    await w.shot(`${picture}-${name}.png`);
  }
  await b.send("Emulation.clearDeviceMetricsOverride", {});
  await b.settle();
};
const look = async (folder) => {
  await w.open("tasks");
  await b.type("#project-path", `${w.base}/${folder}`); await b.click("#project-add");
  await b.wait("#project-check:not([hidden]) #pc-body tr", 10000);
};

try {
  // A folder of films: more than an agent can work with.
  put("Films", "Videos/launch.mp4", 3 * MB); put("Films", "Photos/team.jpg", 1000); put("Films", "brief.txt");
  await look("Films");
  const first = await b.text("#pc-body tr:first-child");
  ok(/This folder holds more than 2 MB\. That is the most an agent can work with/.test(first) && /pick one of the folders in it/.test(first) && /Videos \(3 MB\)/.test(first),
    "a folder that is too big: said in the first line, with the biggest part and what to do", first);
  ok(await b.evaluate("!document.querySelector('#pc-add').disabled"), "it is a note: the folder can be added all the same");
  await both("#pc-body", "the note on a folder that is too big", "add-too-big");
  await b.click("#pc-back");
  await b.until("document.querySelector('#project-check').hidden", "Back to lead to picking another folder");
  ok((await get("/api/state")).projects.every((p) => !p.path.endsWith("/Films")), "gone back, nothing was added");

  // A folder with folders of the person's own, named as build tools name theirs, and a real program in it.
  for (const f of ["target/groups.txt", "build/house.txt", "bin/list.txt", "node_modules/letter.txt", "tool/Cargo.toml",
    "tool/target/debug/deps/app-1", "tool/target/debug/.fingerprint/app-1/dep", "tool/node_modules/left/package.json"]) put("Spring", f);
  await look("Spring");
  const files = await b.text("#pc-body [data-check=files]");
  const OWN = /If you keep something of your own in one of these, move it out and agents see it\./;
  ok(/5 files/.test(files) && /Left out: tool\/node_modules, tool\/target \(a program made it and can make it again\)/.test(files) && OWN.test(files),
    "the count is of what is taken in, and what is left out is named, with what to do about a file of one's own in it", files);
  await both("#pc-body", "what the check of a folder says", "add-left-out");
  await b.click("#pc-add");
  await b.until("document.querySelector('#project-check').hidden", "the project to be added", 20000);
  const p = (await get("/api/state")).projects.find((x) => x.path.endsWith("/Spring"));
  await b.goto(`${w.url}#project/${p.id}`);
  await b.wait("#pp-left-out li", 15000);
  const names = await b.evaluate("[...document.querySelectorAll('#pp-left-out li')].map((x) => x.textContent).join()");
  ok(names === "tool/node_modules,tool/target" && /They stay in your folder as they are/.test(await b.text("#pp-left-out")) && OWN.test(await b.text("#pp-left-out")) && !/may be more/.test(await b.text("#pp-left-out")),
    "the project's page names what is left out, once, and none of the person's own folders, with the same advice", await b.text("#pp-left-out"));
  await both("#pp-left-out", "the project's page", "project-left-out");
  // A project of the person's own with git, or a folder with nothing left out, has no such card.
  await b.goto(`${w.url}#project/${w.project.id}`);
  await b.wait(`#project-page[data-project="${w.project.id}"] #pp-check`, 15000);
  await b.settle();
  ok(!await b.evaluate("!!document.querySelector('#pp-left-out')"), "a project with nothing to say of it has no such card");
  await w.done();
} catch (e) { await w.done(e); }
