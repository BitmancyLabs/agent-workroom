// seconds: 24
// The network list and the read-only folders, as a person who does not write host:port or SOURCE=WHERE sets them
// (issue 254), in a project's settings: a site typed bare is kept at port 443, a common place is added with one press,
// what commands may reach is a list of its own, and a folder agents may read is picked by looking, the agent seeing it at the same path.
//   node pages-network.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";
import fs from "node:fs";

const w = await startWorkroom("pages-network");
const { b, ok, get } = w;
const pid = w.project.id;
const own = async (key) => (await get(`/api/projects/${pid}/settings`)).settings.find((r) => r.key === key)?.value ?? null;
const EG = '#project-settings [data-key="agent.egress"]';
const CO = '#project-settings [data-key="agent.commands_egress"]';
const RO = '#project-settings [data-key="agent.extra_ro"]';

try {
  const shared = `${w.base}/reference`;
  fs.mkdirSync(`${shared}/papers`, { recursive: true });
  await w.open("tasks");
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait(`${EG} input`, 10000);

  await b.type(`${EG} input`, "example.org");
  await b.click(`${EG} .setting-list button:not(.x)`);
  await waitFor(async () => (await own("agent.egress"))?.includes("example.org:443"), "the site to be saved", 10000);
  ok(true, "a site typed without a port is kept at port 443");
  await b.click(`${EG} [data-preset="Wikipedia"]`);
  const eg = await waitFor(async () => { const v = await own("agent.egress"); return v?.includes("wikipedia") ? v : null; }, "the preset to be saved", 10000);
  ok(eg.split(",").sort().join(",") === "en.wikipedia.org:443,example.org:443", "a common place adds its sites, each at 443, beside what was there", eg);
  await b.until(`document.querySelector('${EG} [data-preset="Wikipedia"]')?.disabled === true`, "the preset to show it is in", 5000);
  ok(true, "a common place already in the list cannot be added twice");

  // What commands may reach is a list of its own: empty until the person fills it, and there the package sites are.
  ok(/only the agent program itself reaches/.test(await b.text(CO)) && !(await b.evaluate(`!!document.querySelector('${EG} [data-preset="Python packages"]')`)),
    "the commands' list says that commands reach nothing, and only it offers the package sites", await b.text(CO));
  await b.click(`${CO} [data-preset="Python packages"]`);
  const co = await waitFor(async () => own("agent.commands_egress"), "the commands' places to be saved", 10000);
  ok(co.split(",").sort().join(",") === "files.pythonhosted.org:443,pypi.org:443" && await own("agent.egress") === eg, "a package site is opened to commands with one press, and the agent's own list stays", co);
  const asks = await get("/api/consent");
  ok(asks.accepted === false && /pypi\.org:443/.test(JSON.stringify(asks.text)), "opening a place to commands asks in Before you start again, and names it there", JSON.stringify(asks.changed));

  await b.click(`${RO} button[id$="-extra-ro-pick"]`);
  await b.wait(`${RO} .folder-pick [data-role=here]`, 10000);
  // Into the folder by looking: typed nowhere. The listing starts at the home folder; the test's folder is reached from /.
  for (const part of shared.split("/").filter(Boolean)) {
    const at = await b.text(`${RO} [data-role=here]`);
    const next = `${at === "/" ? "" : at}/${part}`;
    await b.click(`${RO} .folder-pick [data-folder="${next}"]`).catch(async () => {
      // Not under where the listing is: go up to / first.
      while ((await b.text(`${RO} [data-role=here]`)) !== "/") await b.click(`${RO} [data-role=up]`);
      await b.click(`${RO} .folder-pick [data-folder="/${part}"]`);
    });
    await b.until(`document.querySelector('${RO} [data-role=here]')?.innerText.endsWith(${JSON.stringify(`/${part}`)})`, `${part} to open`, 5000);
  }
  ok(await b.text(`${RO} [data-role=here]`) === shared && /papers/.test(await b.text(`${RO} .folder-pick-list`)), "the picker goes into the folder and lists what is in it", await b.text(`${RO} .folder-pick`));
  await b.click(`${RO} .folder-pick [data-role=use]`);
  const ro = await waitFor(async () => own("agent.extra_ro"), "the folder to be saved", 10000);
  ok(ro === `${shared}=${shared}`, "the folder picked is saved for agents to read, seen at the same path", ro);
  await w.shot("settings-network-and-folders.png");
} catch (e) { await w.done(e); }
await w.done();
