// seconds: 15
// Working without a sandbox, as a person chooses it: a project's own word alone changes nothing and says why; with this
// computer's switch "Before you start" comes back and says first what is given up; then the task's page says that there
// is no sandbox, at every window size. An organization's limit turns it back on.
//   node pages-no-sandbox.mjs WORKROOM [PICTURE-FOLDER]
import { FITS, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-no-sandbox");
const { b, ok, get, post, choose } = w;
const pid = w.project.id;
const OWN = '#ps-body .setting[data-key="agent.sandbox"]';
const SWITCH = '#settings-body .setting[data-key="sandbox.off"]';
const openProject = async () => {
  await b.goto(`${w.url}#tasks`); await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait(`${OWN} button`, 10000);
};

try {
  await b.viewport(1280, 900); await openProject();
  await b.click(`${OWN} .setting-control button`); await choose("Off");
  await b.until(`/does not let agents work without one/.test(document.querySelector('${OWN} .setting-note')?.innerText ?? '')`, "why it is not used", 10000);
  ok((await get("/api/consent")).accepted === true, "a project's own word alone turns nothing off: it says why, and asks nothing again");
  await b.evaluate(`document.querySelector('${OWN}').scrollIntoView({ block: 'center' })`);
  await w.shot("no-sandbox-project.png");
  await b.click("#ps-close");

  await b.goto(`${w.url}#sandbox`); await b.click('#sandbox-all [data-change="rules"]'); await b.wait(`${SWITCH} button`, 10000);
  ok(/Working without a sandbox/.test(await b.text(SWITCH)) && /Never/.test(await b.text(`${SWITCH} .setting-control`)), "this computer's switch is among the rules, at Never", await b.text(SWITCH));
  await b.click(`${SWITCH} .setting-control button`); await choose("Only work you start yourself");
  await b.wait("#settings-consent:not([hidden])", 10000);
  await b.evaluate(`document.querySelector('${SWITCH}').scrollIntoView({ block: 'center' })`);
  await w.shot("no-sandbox-switch.png");
  await b.click("#settings-consent button"); await b.wait("#consent:not([hidden]) #cs-open", 10000);
  const said = await b.text("#consent #cs-open");
  ok(/read, change and delete whatever you can/.test(said) && /connect anywhere/.test(said) && /run as you/.test(said), "\"Before you start\" comes back and says what is given up", said);
  ok(await b.evaluate("!!(document.querySelector('#consent #cs-open').compareDocumentPosition(document.querySelector('#consent .cs-picture')) & 4)"), "before the picture of the sandbox");
  await w.shot("no-sandbox-consent.png");
  await b.viewport(390, 844, true); await b.settle();
  ok(await b.evaluate(FITS), "a phone's width holds it");
  await w.shot("no-sandbox-consent-phone.png");
  await b.viewport(1280, 900, false); await b.settle();
  await b.click("#consent-accept"); await b.until("document.querySelector('#consent').hidden", "it to be accepted", 10000);

  const { id } = await post("/api/tasks", { project_id: pid, title: "Tidy the notes", prompt: "bash touch one.txt", mode: "ask" });
  await post(`/api/tasks/${id}/start`);
  await waitFor(async () => (await get(`/api/tasks/${id}`)).permissions.length, "a command to be asked about", 30000);
  for (const [width, height, phone] of [[1280, 900], [950, 865], [390, 844, true]]) {
    await b.viewport(width, height, !!phone); await b.goto(`${w.url}#task-${id}`); await b.reload(); await b.wait("#asks .note", 20000); await b.settle();
    ok(await b.evaluate("document.querySelector('#t-open')?.checkVisibility() ?? false") && await b.evaluate(FITS), `${width} wide: the task's head says that there is no sandbox`);
    ok(/The sandbox is off: it runs as you/.test(await b.text("#asks")), `${width} wide: so does what it asks`, await b.text("#asks"));
    await w.shot(`no-sandbox-task-${width}.png`);
  }
  await b.goto(`${w.url}#overview`); await b.wait(`.need[data-task="${id}"] .need-allow`, 20000);
  ok(/The sandbox is off: it runs as you/.test(await b.text(`.need[data-task="${id}"]`)), "so does its card on the Overview, beside Allow", await b.text(`.need[data-task="${id}"]`));
  const { id: writes } = await post("/api/tasks", { project_id: pid, title: "Write the notes", prompt: "write two.txt two", mode: "ask" });
  await post(`/api/tasks/${writes}/start`);
  await waitFor(async () => (await get(`/api/tasks/${writes}`)).permissions.length, "a file to be asked about", 30000);
  await b.goto(`${w.url}#task-${writes}`); await b.wait("#asks .note", 20000);
  ok(/The sandbox is off: a file is changed as if you did it yourself, wherever it is/.test(await b.text("#asks .note")), "and a request to write a file", await b.text("#asks"));
  await b.goto(`${w.url}#task-${id}`); await b.wait("#asks .note", 20000);
  await b.viewport(1280, 900, false); await b.reload(); await b.wait("#d-wall", 20000);
  const wall = await b.text("#d-wall");
  ok(/off: its agent runs as you/.test(wall) && /it can connect anywhere/.test(wall), "the task's details claim no wall", wall);
  await b.evaluate("document.querySelector('#d-why').open = true"); await b.wait('#d-why [data-why="agent.sandbox"]', 10000);
  ok(/Off · This project/.test(await b.text('#d-why [data-why="agent.sandbox"]')), "and say who chose it", await b.text("#d-why"));

  // An organization that forbids it holds for the whole computer.
  await b.goto(`${w.url}#orgs`); await b.wait("#orgs-open", 10000);
  ok(/files of every organization/.test(await b.text("#orgs-open")), "the organizations' page says that such work reaches all of them");
  await w.shot("no-sandbox-orgs.png");
  await b.click("[data-org=default] .org-edit"); await b.wait('#org-limits [data-limit="sandbox.off"] button', 10000);
  ok(/whole computer/.test(await b.text('#org-limits [data-limit="sandbox.off"]')), "its limit says that it holds for the whole computer");
  await b.click('#org-limits [data-limit="sandbox.off"] button'); await choose("At most: Never");
  await b.evaluate("document.querySelector('#org-limits').scrollIntoView({ block: 'end' })"); await w.shot("no-sandbox-limit.png");
  await b.click("#org-save"); await b.gone("#orgs-open", 10000);
  await openProject();
  ok(/an organization on this computer requires it/.test(await b.text(OWN)), "and the project's settings say that the sandbox stays on", await b.text(OWN));
} catch (e) { await w.done(e); }
await w.done();
