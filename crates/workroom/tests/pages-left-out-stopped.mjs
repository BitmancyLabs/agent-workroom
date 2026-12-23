// seconds: 6
// fits: crates/worktree/src/left_out.rs crates/workroom/src/engine/kept.rs crates/workroom/web-app/src/pages/Project.tsx
// The project's page of a folder too big to look through in a few seconds: the card on what is not in agents' copies says
// that Workroom stopped looking, at a desktop's and a phone's width.
//   node pages-left-out-stopped.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { startWorkroom } from "./kitpage.mjs";

const w = await startWorkroom("pages-left-out-stopped", { env: { WORKROOM_TEST_LOOK_MS: "0" } });
const { b, ok, get } = w;

try {
  const folder = `${w.base}/Archive`;
  fs.mkdirSync(`${folder}/letters`, { recursive: true }); fs.writeFileSync(`${folder}/letters/one.txt`, "one\n");
  await w.open("tasks");
  await b.type("#project-path", folder); await b.click("#project-add");
  await b.wait("#project-check:not([hidden]) #pc-body tr", 10000);
  await b.click("#pc-add");
  await b.until("document.querySelector('#project-check').hidden", "the project to be added", 20000);
  const p = (await get("/api/state")).projects.find((x) => x.path.endsWith("/Archive"));
  await b.goto(`${w.url}#project/${p.id}`);
  await b.wait("#pp-left-out-cut", 15000);
  for (const [width, height, name] of [[950, 800, "desktop"], [390, 844, "phone"]]) {
    await b.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 2, mobile: false });
    await b.settle();
    const said = await b.text("#pp-left-out");
    ok(/Workroom stopped looking after a few seconds\. Some parts of it may be left out of agents' copies\./.test(said) && await w.fits(),
      `a look that stopped early says that there may be more, at a ${name}'s width`, said);
    await b.evaluate("document.querySelector('#pp-left-out').scrollIntoView({ block: 'center' })");
    await w.shot(`left-out-stopped-${name}.png`);
  }
  await w.done();
} catch (e) { await w.done(e); }
