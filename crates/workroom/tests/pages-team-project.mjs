// The project a team chat is about, and a folder its agents ask for, for a person who plans a launch: the project is picked
// when the team chat is made, stands in its head and on the project's own page, from where a new one begins with it, is offered first for its files, and is changed there; a request to read a
// folder shows in the team chat and is allowed for everyone with one answer. On a desktop and a phone, light and dark.
//   node pages-team-project.mjs WORKROOM [PICTURE-FOLDER]
// seconds: 12
// fits: crates/workroom/src/engine/room_project.rs crates/workroom/web-app/src/pages/Team.tsx crates/workroom/web-app/src/pages/Project.tsx
import { startWorkroom, waitFor } from "./kitpage.mjs";
import fs from "node:fs";
import path from "node:path";

const w = await startWorkroom("pages-team-project");
const { b, ok, get, post } = w;
const text = (css) => b.evaluate(`document.querySelector(${JSON.stringify(css)})?.innerText ?? ""`);
const settled = (v) => v.answering === null && v.next.length === 0 && v.lines.length && v.lines.at(-1).who === "workroom";
// One of a list's choices, by its words. They are looked for here, and only the place of the choice goes to the page.
const choose = async (id, words) => {
  await b.click(`#${id} button`);
  const at = await waitFor(async () => {
    const i = (await b.evaluate("[...document.querySelectorAll('[role=option]')].map((o) => o.innerText)")).findIndex((o) => o.includes(words));
    return i < 0 ? null : { i };
  }, `the choice ${words}`);
  await b.evaluate(`document.querySelectorAll('[role=option]')[${at.i}].setAttribute('data-want', '')`);
  await b.click("[role=option][data-want]");
  await waitFor(async () => (await text(`#${id}`)).includes(words), `${words} chosen`);
};
const wide = () => b.evaluate("document.documentElement.scrollWidth <= innerWidth + 1");

try {
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  for (const name of ["Planner", "Writer"]) await post("/api/orgs/default/agents", { name, kind: "claude" });
  for (const name of ["Another shop", "Refill launch"]) {
    const folder = path.join(w.base, name); fs.mkdirSync(folder); fs.writeFileSync(path.join(folder, "brief.md"), `The brief of ${name}\n`);
    await post("/api/projects", { path: folder, keep_history: true });
  }
  const prices = path.join(w.base, "price list"); fs.mkdirSync(prices); fs.writeFileSync(path.join(prices, "prices.txt"), "24 euro\n");

  // Made with a project.
  await b.goto(`${w.url}#team`); await b.wait("#team-new", 15000); await b.click("#team-new"); await b.wait("#team-agents [data-pick]", 10000);
  ok(/No project/.test(await text("#team-about")) && /read everything in the project.s folder.*change nothing/s.test(await text("#team-form")), "a new team chat has no project unless one is picked, and says what picking one means", await text("#team-form"));
  for (const id of ["planner", "writer"]) await b.click(`#team-agents [data-pick="${id}"]`);
  await choose("team-about", "Refill launch");
  await w.shot?.("team-project-new.png");
  await b.click("#team-make"); await b.wait("#room #room-project", 15000);
  ok(/Project\s*Refill launch/.test(await text("#room-project")), "the team chat's head says what it is about", await text("#room-project"));
  const id = Number(await b.evaluate("document.querySelector('#room').dataset.room"));
  const round = async (say) => {
    const n = (await get(`/api/rooms/${id}`)).lines.length;
    await post(`/api/rooms/${id}/say`, { text: say });
    return waitFor(async () => { const v = await get(`/api/rooms/${id}`); return v.lines.length > n + 1 && settled(v) ? v : null; }, "the round");
  };

  // Its files go there first.
  await round("@planner\nwritenow plan.md Monday");
  await b.wait("#room-files", 15000); await b.click("#room-files"); await b.wait("#chat-files-list", 5000); await b.click("#chat-files-put"); await b.wait("#put-project", 10000);
  ok(/Refill launch/.test(await text("#put-project")), "its files are offered to that project first", await text("#put-project"));
  await b.click("#put-go"); await b.wait("#put-done", 10000); await b.click("#put-close"); await b.gone("#put-done", 5000);
  ok(fs.existsSync(path.join(w.base, "Refill launch", "plan.md")), "and they are in its folder");
  if (await b.evaluate("!!document.querySelector('#chat-files')")) { await b.key("Escape"); await b.gone("#chat-files", 5000); }

  // A folder asked for shows here, and one answer is for the whole team.
  await round(`@writer\nwr ask_for_folder ${JSON.stringify({ what: "the price list", why: "For the prices in the emails", path: prices })}`);
  await b.wait("#room-asks .share-ask", 15000);
  const card = await text("#room-asks");
  ok(/Writer waits for you/.test(card) && /the price list/.test(card) && /Allow for the whole team/.test(card) && /Only for this agent/.test(card), "a request to read a folder shows in the team chat, for the team or for the one that asked", card);
  ok(/asks you/.test(await text('#room-agents [data-agent="writer"]')) && !/waits for you/.test(await text("#room-status")), "the agent is marked, and nobody is said to be answering", await text("#room-status"));
  await w.shot?.("team-project-ask.png");
  await b.click("#room-asks .share-allow-team"); await b.gone("#room-asks .share-ask", 10000);
  const v = await waitFor(async () => { const r = await get(`/api/rooms/${id}`); return settled(r) && r.lines.some((l) => l.who === "person" && /I shared the folder/.test(l.text)) ? r : null; }, "the agent goes on");
  const shown = await Promise.all(v.agents.map(async (a) => (await get(`/api/tasks/${a.task}/shares`)).shares.map((s) => s.at).join()));
  ok(shown.every((s) => /price-list/.test(s)) && v.lines.some((l) => l.agent === "writer" && l.id > v.lines.findLast((x) => x.who === "person").id), "everyone reads it, and the one that asked goes on in the team chat", shown.join(" | "));

  // The project's page lists it, and a new one begins there with the project chosen.
  const about = (await get(`/api/rooms/${id}`)).room.project.id;
  const listed = () => b.evaluate("[...document.querySelectorAll('#pp-team-chats [data-room]')].map((r) => Number(r.dataset.room)).join()");
  await b.goto(`${w.url}#project/${about}`); await b.wait(`#pp-team-chats [data-room="${id}"]`, 15000);
  await w.shot?.("project-team-chats.png");
  await b.click("#pp-team-chats .pp-edit"); await b.wait("#team-about", 10000);
  const offered = await text("#team-about");
  await b.key("Escape"); await b.gone("#team-form", 5000); await b.wait(`#pp-team-chats [data-room="${id}"]`, 10000);
  ok(await b.evaluate("location.hash") === `#project/${about}`, "closed with nothing made, it leads back to the project", await b.evaluate("location.hash"));
  await b.goto(`${w.url}#team`); await b.wait("#team-new", 15000); await b.click("#team-new"); await b.wait("#team-about", 10000);
  ok(/Refill launch/.test(offered) && /No project/.test(await text("#team-about")), "a new team chat from the project's page has that project chosen, and one from the list has none", offered);
  await b.key("Escape"); await b.gone("#team-form", 5000);
  const other = (await get("/api/state")).projects.find((p) => p.name === "Another shop").id;
  await b.goto(`${w.url}#project/${other}`); await b.wait("#pp-team-chats p", 15000);
  const none = await text("#pp-team-chats");
  await post(`/api/rooms/${id}/project`, { project: other });
  await b.wait(`#pp-team-chats [data-room="${id}"]`, 10000);
  await post(`/api/rooms/${id}/project`, { project: about });
  await b.wait("#pp-team-chats p", 10000);
  ok(/None yet/.test(none) && await listed() === "", "a project lists its own team chats alone, and at once as one becomes about it", none);
  await b.viewport(390, 664); await b.goto(`${w.url}#project/${about}`); await b.wait(`#pp-team-chats [data-room="${id}"]`, 15000);
  ok(await wide(), "and on a phone the card fits");
  await b.click(`#pp-team-chats [data-room="${id}"]`); await b.wait("#room #room-project", 15000);
  ok(/Refill launch/.test(await text("#room-project")), "a press opens the team chat");
  await b.viewport(); await b.goto(`${w.url}#team/${id}`); await b.wait("#room #room-project", 15000);

  // Changed, and taken away again.
  await b.click("#room-project"); await b.wait("#team-project-form", 5000); await choose("team-project", "Another shop"); await b.click("#team-project-save"); await b.gone("#team-project-form", 10000);
  await b.until("document.querySelector('#room-project').innerText.includes('Another shop')", "the other project", 10000);
  ok(true, "the project is changed from the head");
  for (const [width, height, phone, dark] of [[1440, 900, false, false], [1440, 900, false, true], [390, 664, true, false], [390, 664, true, true]]) {
    if (phone) await b.viewport(width, height); else await b.viewport();
    await b.evaluate(`localStorage.setItem('workroom.theme', '${dark ? "dark" : "light"}')`); await b.reload(); await b.wait("#room-project", 15000); await b.settle();
    const size = await b.evaluate("(() => { const r = document.querySelector('#room-project').getBoundingClientRect(); return r.height >= 36 && r.right <= innerWidth; })()");
    await b.click("#room-project"); await b.wait("#team-project-form", 5000); await b.settle();
    const fits = await b.evaluate("(() => { const r = document.querySelector('#team-project-form').getBoundingClientRect(); return r.left >= 0 && r.right <= innerWidth && r.bottom <= innerHeight; })()");
    ok(size && fits && await wide(), `${width} wide, ${dark ? "dark" : "light"}: the project and its window fit and can be pressed`, JSON.stringify([size, fits, await wide()]));
    await w.shot?.(`team-project-${phone ? "phone" : "wide"}-${dark ? "dark" : "light"}.png`);
    await b.key("Escape"); await b.gone("#team-project-form", 5000);
  }
  await b.click("#room-project"); await b.wait("#team-project-form", 5000); await choose("team-project", "No project"); await b.click("#team-project-save"); await b.gone("#team-project-form", 10000);
  await b.until("document.querySelector('#room-project').innerText.includes('Pick a project')", "no project", 10000);
  ok((await get(`/api/rooms/${id}`)).room.project === null, "and taken away again");
} catch (e) { await w.done(e); }
await w.done();
