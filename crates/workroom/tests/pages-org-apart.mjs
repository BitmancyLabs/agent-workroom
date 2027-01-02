// seconds: 60
// fits: crates/workroom/web-app/src/lib/here.ts crates/workroom/web-app/src/components/app/scope.tsx crates/workroom/src/engine/placing.rs
// Nothing of one organization shows while another is open. Two organizations have the same things, one of each kind that
// Workroom keeps, and every one of them carries its organization's word: "garden" or "quokka". With either open, every
// page, the bell, the search, the forms and the settings are searched for the other's word, in what is written and in
// what an element says of itself. A page that is new or gets a new list is held to it without a line here.
// The word may stand in three places: the Organizations page, the open menu that switches, and "Before you start",
// which is about the whole computer and is never cut (the Sandbox page and the record's entry of it quote it).
// The same for what the page is sent, shown or not: every answer and every live event the browser gets the whole way
// through, by the organization it was asked for. What is not sent can't show through a mistake of the page.
// Then what the server gives when it is asked for one organization (`?org=ID`), and what it refuses across two.
//   node pages-org-apart.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import path from "node:path";
import { git, MENU_ITEM, startWorkroom, waitFor } from "./kitpage.mjs";
import { startServices, tool } from "./services.mjs";

const services = await startServices("garden.example.com", "quokka.example.com");
const w = await startWorkroom("pages-org-apart", { env: services.env });
const { b, ok, get, post, fits } = w;
const LAB = "quokka-lab";
const has = (css) => b.evaluate(`!!document.querySelector(${JSON.stringify(css)})`);
const accept = async () => post("/api/consent", { hash: (await get("/api/consent")).hash });
const view = (id) => get(`/api/tasks/${id}`);
const refused = async (p, body) => { try { await post(p, body); return ""; } catch (e) { return e.message; } };

// One of each kind, in organization `org`: each carries `word`.
async function settle(org, word, project) {
  const W = word[0].toUpperCase() + word.slice(1);
  // A program of its own: two accounts of one program and one login folder are the same login.
  const program = `${w.base}/${word}-agent.py`;
  fs.copyFileSync(path.join(import.meta.dirname, "fake_acp.py"), program); fs.chmodSync(program, 0o755);
  await post("/api/accounts", { id: `${word}-login`, label: `${W} login`, kind: "acp", program, args: "acp", egress: "", offer: true, orgs: [org] });
  await post("/api/accounts", { id: `${word}-key`, label: `${W} key`, kind: "claude", api: "anthropic", orgs: [org] });
  for (const name of ["scribe", "critic"]) await post(`/api/orgs/${org}/agents`, { name: `${W} ${name}`, kind: "claude", instructions: `${word} rule` });
  await post(`/api/orgs/${org}/agents/${word}-scribe/notes`, { text: `Mind the ${word}.` });
  await post(`/api/orgs/${org}/agents/${word}-scribe/skills`, { name: `${word}-list`, text: `Counts the ${word}.\n\nStep by step.` });
  await post("/api/mcp", { id: `${word}-tool`, command: "/bin/cat" });
  await post(`/api/mcp/${word}-tool/users`, { agents: [{ org, id: `${word}-scribe` }] });
  await services.set(`${word}.example.com`, { tools: [tool("find", `Finds ${word} papers`)] });
  await post("/api/mcp", { name: `${W} papers`, id: `${word}-papers`, url: `https://${word}.example.com/mcp`, users: { agents: [{ org, id: `${word}-scribe` }] } });
  await post(`/api/mcp/${word}-papers/look`);
  await post(`/api/mcp/${word}-papers/choice`, { tool: "find", choice: "off" });
  await post(`/api/orgs/${org}/goals`, { name: `${W} launch` });
  // Both have a workspace of one id, each with its own words.
  await post(`/api/orgs/${org}/workspaces`, { id: "marketing", name: `${W} marketing`, about: `${word} campaigns` });
  await post(`/api/projects/${project}/settings`, { key: "workspace", value: "marketing" });
  await post(`/api/projects/${project}/settings`, { key: "rules.edits", value: "ask" });
  await post("/api/budgets", { id: `${word}-month`, scope: `org:${org}`, measure: "turns", limit: 100, period: "month" });
  // The page calls a budget by what it counts: this one by the workspace's name.
  await post("/api/budgets", { scope: `workspace:${org}/marketing`, measure: "turns", limit: 90, period: "month" });
}
async function work(org, word, project, place) {
  const W = word[0].toUpperCase() + word.slice(1);
  await post(`/api/orgs/${org}/workflows`, { text: `schema: 1\nid: ${word}-flow\nname: ${W} flow\nstart: todo\nschedules:\n  - id: morning\n    cron: "0 9 * * 1-5"\n    tz: Europe/Berlin\n    title: ${W} morning\n    prompt: ${word}.\n    project: ${place}\nsteps:\n  - id: todo\n    name: To do\n    category: backlog\n  - id: done\n    name: Done\n    category: done\n` });
  await post("/api/hooks", { id: `${word}-hook`, project_id: project });
  const made = async (title, prompt, more = {}) => (await post("/api/tasks", { project_id: project, title: `${W} ${title}`, prompt, ...more })).id;
  const start = async (...a) => { const id = await made(...a); await post(`/api/tasks/${id}/start`); return id; };
  const rest = (id) => waitFor(async () => { const v = await view(id); return v.task.state === "idle" && v.turns.length > 0; }, `${word}'s task ${id} to rest`);
  await made("plan", "say x");
  const [asks, letter, failed, one, two] = [await start("asks", `write ${word}.txt come`), await start("letter", `say ${word} said`, { goal: `${word}-launch` }), await start("broken", "fail"),
    await start("one", "say ready"), await start("two", "say ready")];
  const idea = await start("ideas", `wr propose_task ${JSON.stringify({ title: `${W} idea`, prompt: word })}`);
  const folder = await start("folder", `wr ask_for_folder {"what": "the ${word} folder", "why": "${word} why"}`);
  const lesson = (text) => `wr suggest_note ${JSON.stringify({ action: "add", text: `${text} ${word}.`, why: `${word} was missing.`, happened: `${word} failed.` })}`;
  const howTo = `wr suggest_skill ${JSON.stringify({ action: "add", name: `${word}-count`, description: `For the ${word}.`, text: `Look at the ${word}.`, why: `${word} was missing.`, happened: `${word} failed.` })}`;
  const learns = await start("learns", `${lesson("Look for")}\n${howTo}`, { agent: `${word}-scribe` });
  const chat = (await post("/api/chats", { org, title: `${W} small talk`, prompt: `say ${word} hi` })).id;
  const room = (await post("/api/rooms", { org, name: `${W} round table`, agents: [`${word}-scribe`, `${word}-critic`] })).room.id;
  await post(`/api/rooms/${room}/say`, { text: `@${word}-scribe say ${word} round` });
  await post(`/api/tasks/${asks}/links`, { task: letter, as: "blocked_by" });
  await Promise.all([letter, one, two, idea, folder, learns, chat].map(rest));
  // Two agents that answer each other until Workroom holds the message for the person.
  await post(`/api/tasks/${one}/prompt`, { text: `wr send_message {"to": ${two}, "text": "bounce", "needs_reply": true}` });
  const mine = (list, key) => list.some((x) => [one, two, idea, folder, learns].includes(x[key]));
  await waitFor(async () => (await view(asks)).permissions?.length && (await view(failed)).turns.at(-1)?.state === "failed", `${word}'s ask and its failed task`, 20000);
  await waitFor(async () => { const st = await get("/api/state"); return mine(st.held_messages, "to_task") && mine(st.proposals, "from_task") && mine(st.shares, "task_id") && mine(st.suggestions, "from_task"); }, `what waits in ${org}`, 30000);
  return { asks, letter, failed, chat, room };
}

// Where `word` is on the page now: the words and the attributes of every element, shown or not.
// The note of what the person did last, and what is read out of it, are left out once it is gone from view.
const look = (word) => b.evaluate(`(() => {
  const word = new RegExp(${JSON.stringify(word)}, "i"), out = new Set();
  const near = (e) => { const ids = []; for (let p = e; p && ids.length < 2; p = p.parentElement) if (p.id) ids.push('#' + p.id); return ids.join(' in '); };
  for (const e of document.querySelectorAll('body *')) {
    if (['SCRIPT', 'STYLE'].includes(e.tagName) || e.closest('#consent, #sandbox-all, #toast[hidden], #toast-say, [data-action="consent.accept"]')) continue;
    const own = [...e.childNodes].filter((n) => n.nodeType === 3).map((n) => n.data).join(' ');
    if (word.test(own)) out.add(near(e) + ': ' + own.trim().slice(0, 90));
    for (const a of e.attributes) if (word.test(a.value)) out.add(near(e) + ': ' + a.name + '=' + a.value.slice(0, 70));
  }
  return [...out].slice(0, 8);
})()`);

// What the browser is sent, once both organizations have their things and until one goes over to the other: an answer's
// address and organization, and its text, and each live event.
const sent = [], asked = new Map(), reading = new Set();
const orgOf = (url, headers) => new URL(url).searchParams.get("org") ?? headers["workroom-org"] ?? "none";
b.listen(({ method, params }) => {
  if (method === "Network.requestWillBeSent" && params.request.url.includes("/api/")) asked.set(params.requestId, { what: `${params.request.method} ${new URL(params.request.url).pathname}`, org: orgOf(params.request.url, params.request.headers) });
  const ask = asked.get(params?.requestId);
  if (method === "Network.eventSourceMessageReceived" && ask) sent.push({ ...ask, text: params.data });
  if (method === "Network.loadingFinished" && ask) {
    // An answer to a page that was left meanwhile can no longer be read.
    const read = b.send("Network.getResponseBody", { requestId: params.requestId }).then((v) => { sent.push({ ...ask, text: v.body }); }, () => {});
    reading.add(read); void read.finally(() => reading.delete(read));
  }
});
// What of the other organization is in what was sent for one. Its name and id may be: the menu that switches has them,
// and an account says who may use it. So may "Before you start", and `agent.kinds`, this computer's setting, which holds
// a word for each account (`agent_choices` says which of them are the other's).
const spilled = (org, word) => {
  const cut = (text) => { try { return JSON.stringify(JSON.parse(text, (k, v) => (v?.key === "agent.kinds" || v?.action === "consent.accept" || (v?.elsewhere && v.word) ? null : v))); } catch { return text; } };
  const found = new Map();
  for (const x of sent.filter((x) => x.org === org && !x.what.endsWith("/api/consent"))) {
    const text = cut(x.text).replace(/quokka[ -]lab/gi, ""), at = text.search(new RegExp(word, "i"));
    if (at >= 0) found.set(x.what, text.slice(Math.max(0, at - 120), at + 60));
  }
  return [...found].map(([what, text]) => `${what}: ${text}`).slice(0, 8);
};

try {
  await b.send("Network.enable", { maxTotalBufferSize: 100_000_000, maxResourceBufferSize: 20_000_000 });
  const home = w.project.id;
  await post("/api/orgs", { name: "Quokka lab", about: "quokka about" });
  const dir = `${w.base}/quokka-press`;
  fs.mkdirSync(dir); git(dir, "init", "-q", "-b", "main"); fs.writeFileSync(`${dir}/README.md`, "# x\n"); git(dir, "add", "-A"); git(dir, "commit", "-q", "-m", "first");
  const press = (await post("/api/projects", { path: dir, start_tracking: false, org: LAB })).id;
  await settle("default", "garden", home); await settle(LAB, "quokka", press); await accept();
  const OF = { default: { word: "garden", other: "quokka", name: "Default", project: home }, [LAB]: { word: "quokka", other: "garden", name: "Quokka lab", project: press } };
  [OF.default.has, OF[LAB].has] = await Promise.all([work("default", "garden", home, w.project.name), work(LAB, "quokka", press, "quokka-press")]);
  await accept();
  await Promise.all(reading); sent.length = 0;

  // ------------------------------------------------------------------------------------------------- the pages
  // Each page shows the open one's own things (so the search is of a page that is filled), and nothing of the other.
  const PAGES = ["overview", "needs", "tasks", "goals", "agents", "workflows", "triggers", "accounts", "usage", "tools", "team", "record"];
  const apart = async (org, at, phone = false) => {
    const { word, other, project, has: its } = OF[org];
    const clean = async (where) => { const found = await look(other); ok(!found.length, `${at}, with ${OF[org].name} open, ${where} names nothing of the other`, found.join(" | ")); };
    const own = (css, what) => b.until(`/${word}/i.test(document.querySelector(${JSON.stringify(css)})?.innerText ?? '')`, `${what} to show ${word}'s own`, 15000);
    await b.evaluate(`localStorage.setItem('workroom.org', ${JSON.stringify(org)})`);
    // The same page at every width: a phone is walked where it lays things out anew.
    for (const v of phone ? ["overview", "needs", "tasks", "accounts", "tools"] : [...PAGES, `agents/${org}/${word}-scribe`, `board?project=${project}`, `project/${project}`, `task-${its.letter}`, `task-${its.chat}`, "sandbox"]) {
      await b.goto(`${w.url}#${v}`); await b.reload();
      const css = v.startsWith("task-") ? "#app" : `#view-${v.split(/[?/]/)[0]}`;
      if (v === "sandbox") await b.wait("#view-sandbox .sandbox-project", 15000); else await own(css, v);
      if (v.startsWith("agents/")) { await own("#ag-notes", "an agent's notes"); await own("#ag-skills", "an agent's skills"); }
      if (v === "needs") await own("#view-needs .suggestion", "what an agent suggests");
      await b.settle();
      if (v === `task-${its.letter}`) {
        await b.click("[data-tab=record]"); await b.wait("#record-all", 10000); await b.click("#record-all");
        await b.until("document.querySelectorAll('#record-body tbody tr').length > 60", "every entry", 10000); await b.settle();
        await clean("a task's Record tab with every entry");
      }
      await clean(v.startsWith("task-") ? (v.endsWith(its.chat) ? "a quick chat" : "a task") : v.split(/[?/]/)[0]);
      if (["needs", "accounts"].includes(v)) { ok(await fits(), `${at}, ${v} fits`); await w.shot(`apart-${org}-${v}-${at.replace(/\W+/g, "-")}.png`); }
    }
    await w.open("overview");
    if (phone) await b.click("#tab-more"); else await b.click("#bell");
    await b.wait(phone ? "#projects .project" : "#notices [data-notice]", 10000); await b.settle();
    await clean(phone ? "More" : "the bell");
    const heads = await b.evaluate(`[...document.querySelectorAll('#projects .workspace-name')].map((e) => e.innerText)`);
    ok(heads.length === 1 && new RegExp(`^${word} marketing$`, "i").test(heads[0]), `${at}, the side column has the workspace of ${OF[org].name} and no other`, JSON.stringify(heads));
    if (!phone) ok(/\d+ unread in other organizations/.test(await b.text("#notices")), `${at}, which says only how many are unread elsewhere`, await b.text("#notices"));
    await b.key("Escape");
  };
  await apart("default", "on a desktop"); await apart(LAB, "on a desktop");
  await b.viewport(390, 844); await apart("default", "on a phone", true); await b.viewport();

  // A suggestion of the other counts with what waits there, and nothing here moves when it is decided.
  await b.evaluate("localStorage.setItem('workroom.org', 'default')");
  await w.open("needs"); await b.reload(); await b.wait("#needs-elsewhere", 15000); await b.wait("#view-needs .suggestion", 10000); await b.settle();
  const counts = () => b.evaluate("[document.querySelectorAll('#view-needs .suggestion').length, ...['#needs-count', '#needs-elsewhere .wb-num'].map((c) => Number(document.querySelector(c)?.textContent))]");
  const waited = await counts();
  const theirIdea = (await get(`/api/state?org=${LAB}`)).suggestions.find((s) => s.org === LAB);
  await post(`/api/suggestions/${theirIdea.id}/dismiss`);
  await b.until(`Number(document.querySelector('#needs-elsewhere .wb-num')?.textContent) === ${waited[2] - 1}`, "the other's number to drop", 10000).catch(() => {});
  const after = await counts();
  ok(waited[0] === 2 && after.join() === [waited[0], waited[1], waited[2] - 1].join(), "a suggestion in the other organization is one more in its number, and in no card and no count here", `${waited} > ${after}`);

  // ------------------------------------------------------------------------------------------------- what is opened
  await b.evaluate("localStorage.setItem('workroom.org', 'default')");
  await w.open("overview"); await b.reload(); await b.wait("#board [data-task], #board a", 15000); await b.settle();
  const clean = async (where) => { const found = await look("quokka"); ok(!found.length, `${where} names nothing of the other`, found.join(" | ")); };
  await b.type("#jump", "letter"); await b.wait("#jump-menu [data-task]", 5000);
  ok(/Garden letter/.test(await b.text("#jump-menu")), "the search finds the open organization's task", await b.text("#jump-menu")); await clean("the search");
  await b.type("#jump", "said"); await b.wait("#jump-menu [data-said]", 10000);
  ok(/garden said/.test(await b.text("#jump-menu")), "and what was said in it", await b.text("#jump-menu")); await clean("the search of what was said");
  await b.key("Escape"); await b.key("Escape");
  await b.click("#task-new"); await b.wait("#task-dialog:not([hidden]) #task-form", 5000); await b.settle(); await clean("New task");
  await b.click("#task-cancel");
  await b.click("#settings-open"); await b.wait("#settings:not([hidden]) #settings-find", 10000);
  await b.wait("#kinds-garden-login", 10000); await clean("Settings");
  ok(/2 more accounts are only for other organizations/.test(await b.text("[data-kinds-elsewhere]")), "which says that another organization has an account of its own", await b.text("[data-kinds-elsewhere]"));

  await b.click("#settings [data-section=changes]"); await b.wait("#settings-changes [data-action]", 10000); await b.settle(); await clean("Settings, Changes");
  ok(/garden-login/.test(await b.text("#settings-changes")) && /[1-9]\d* more in other organizations/.test(await b.text("#settings-changes")), "which has its own changes and says how many the others have", (await b.text("#settings-changes")).slice(0, 300));
  await b.click("#settings-changes-scope"); await b.until("/quokka-login/.test(document.querySelector('#settings-changes').innerText)", "every organization's changes", 10000);
  ok(true, "and shows them when asked");
  await b.click("#settings-changes-scope"); await b.until("!/quokka/.test(document.querySelector('#settings-changes').innerText)", "its own changes again", 10000);

  // A restart that waits for a check in both, by the open one's title and the other's number. Of the tasks at work that
  // it does not wait for it says only how many, whichever organization they are in.
  const letters = [OF.default, OF[LAB]].map((o) => o.has.letter);
  for (const o of [OF.default, OF[LAB]]) await post(`/api/projects/${o.project}/check-command`, { command: w.GATE });
  // Each answer comes when its check has ended.
  const checked = letters.map((t) => post(`/api/tasks/${t}/check`).catch((e) => e));
  for (const t of letters) await w.atGate(t);
  await post("/api/restart"); await b.wait("#restart-for", 15000); await b.evaluate("document.querySelector('#settings-close')?.click()"); await b.settle();
  ok(/Garden letter \(the project's check runs\), and 1 task in another organization\./.test(await b.text("#restart-for")), "a restart that waits names the open organization's task and counts the other's", await b.text("#restart-for"));
  ok(/It does not wait for \d+ other tasks that are at work/.test(await b.text("#restart-cuts")), "and counts the tasks at work that it does not wait for", await b.text("#restart-cuts"));
  await clean("the line of a restart that waits");
  await post("/api/restart/cancel"); await b.gone("#restart-for", 10000);
  for (const t of letters) await w.openGate(t);
  await Promise.all(checked);
  for (const o of [OF.default, OF[LAB]]) await post(`/api/projects/${o.project}/check-command`, { command: "" });

  // A team chat of the other, opened by its address: its organization opens first, and it never shows inside this one.
  await b.evaluate(`(() => { window.__wrong = 0; new MutationObserver(() => { const s = document.querySelector('#org-switch')?.innerText ?? ''; if (document.querySelector('#room') && /Default/.test(s)) window.__wrong++; }).observe(document.body, { subtree: true, childList: true, characterData: true }); location.hash = 'team/${OF[LAB].has.room}'; })()`);
  await b.wait("#room", 15000); await b.settle();
  ok(await b.evaluate("window.__wrong") === 0 && /Quokka lab/.test(await b.text("#org-switch")), "a team chat's address opens its organization before the team chat shows", String(await b.evaluate("window.__wrong")));
  await b.evaluate("localStorage.setItem('workroom.org', 'default')");

  // What is done there with another organization's things, which the server refuses to a request that names this one.
  const across = {
    triggers: async () => {
      await b.click("[data-make-key=quokka-hook]"); await b.wait("#hook-secret-value", 10000).catch(() => {});
      ok(await has("#hook-secret-value"), "a webhook of the other gets its key there", await b.text("#toast")); await b.key("Escape"); await b.gone("#hook-secret", 5000);
    },
    usage: async () => {
      await b.click('#budget-list li[data-budget=quokka-month] button[aria-label^="More for "]'); await b.wait("#budget-edit-quokka-month", 5000); await b.settle(); await b.click("#budget-edit-quokka-month");
      await b.wait("#budget-form", 5000); await b.settle(); await b.type("#budget-form [name=limit]", "70"); await b.click("#budget-form [type=submit]"); await b.gone("#budget-form", 10000).catch(() => {});
      const its = (await get("/api/budgets")).budgets.find((x) => x.id === "quokka-month");
      ok(its.limit === 70 && !(await has("#budget-form")), "a budget of the other is changed there", JSON.stringify(its.limit));
      await b.until("document.querySelector('#toast').hidden", "the note of it to go", 15000);
    },
  };
  // A page about the whole computer says it shows a part, and shows the rest on the person's word, until they switch.
  for (const [v, line] of [["accounts", "#accounts-scope"], ["tools", "#tools-scope"], ["triggers", "#triggers-scope"], ["usage", "#usage-scope"], ["record", "#record-scope"]]) {
    await w.open(v); await b.reload(); await b.wait(line, 15000); await b.settle();
    await b.click(line);
    await b.until(`/quokka/i.test(document.querySelector('#view-${v}').innerText)`, `${v} to show all`, 10000).catch(() => {});
    ok(/quokka/i.test(await b.text(`#view-${v}`)), `${v} shows every organization's when asked`);
    await across[v]?.();
    await b.until(`document.querySelector(${JSON.stringify(line)})?.innerText.startsWith('Only')`, "the way back", 5000);
    await b.click(line); await b.until(`!/quokka/i.test(document.querySelector('#view-${v}').innerText)`, `${v} to show its own`, 10000).catch(() => {});
    await clean(`${v}, set back,`);
  }

  // The Organizations page has both, each at its own.
  await w.open("orgs"); await b.wait(`[data-org="${LAB}"] [data-workspace=marketing]`, 10000);
  ok(/Garden marketing/.test(await b.text("[data-org=default] .org-workspaces")) && /Quokka marketing/.test(await b.text(`[data-org="${LAB}"] .org-workspaces`)), "the Organizations page shows each one's workspace on its own card");

  // Its project's settings open in it.
  await b.click("#settings-open"); await b.wait("#settings-projects-scope", 10000); await b.click("#settings-projects-scope");
  const theirs = OF[LAB].project; await b.wait(`#settings [data-open-project="${theirs}"]`, 5000); await b.click(`#settings [data-open-project="${theirs}"]`);
  await b.wait("#project-settings:not([hidden]) #ps-title", 10000).catch(() => {}); await b.settle();
  ok(/quokka/i.test(await b.text("#ps-title")) && /Quokka lab/.test(await b.text("#org-switch")), "the settings of a project of the other open with its organization", `${await b.text("#ps-title")} ${await b.text("#org-switch")} ${await b.text("#toast")}`);
  await b.click("#ps-close");
  // ------------------------------------------------------------------------------------------------- what the page was sent
  await Promise.all(reading);
  for (const [org, { name, other }] of Object.entries(OF)) {
    const its = sent.filter((x) => x.org === org), events = its.filter((x) => x.what.endsWith("/api/events")), found = spilled(org, other);
    ok(its.length > 100 && events.length > 0 && its.some((x) => x.what.endsWith("/api/state")), `the page with ${name} open was sent answers and live events`, `${its.length} ${events.length}`);
    ok(!found.length, `and none of them holds a word of the other`, found.join("\n"));
  }
  const wrong = (await get("/api/places")).not.filter((x) => x.from === "page" && x.why === "in another organization");
  ok(!wrong.length, "nor did the page ask for a thing of another organization than the one it named", JSON.stringify(wrong));
  ok(!sent.some((x) => x.org === "none"), "every request of the page says which organization it is for", [...new Set(sent.filter((x) => x.org === "none").map((x) => x.what))].join(" "));

  // ------------------------------------------------------------------------------------------------- what goes over
  // A task that is open while its project goes to another organization takes the page along, and is still read.
  await b.goto(`${w.url}#task-${OF[LAB].has.letter}`); await b.wait("#task #composer", 10000);
  await post(`/api/projects/${theirs}/settings`, { key: "org", value: "default" }); await b.until("/Default/.test(document.querySelector('#org-switch')?.innerText)", "the page to follow", 10000).catch(() => {});
  await b.settle();
  ok(/Default/.test(await b.text("#org-switch")) && /quokka said/.test(await b.text("#task")), "an open task whose project moves takes the page along", `${await b.text("#org-switch")} ${await b.text("#toast")}`);
  // The workspace it was in there is not named here.
  await w.open("record"); await b.until("/Garden marketing/.test(document.querySelector('#record-all-body')?.innerText)", "the record", 10000); await b.settle();
  const record = await b.text("#record-all-body");
  ok(!/Quokka marketing/.test(record), "the record of the organization a project moved to does not name the workspace it left", record.match(/.*Quokka marketing.*/)?.[0]);
  await post(`/api/projects/${theirs}/settings`, { key: "org", value: LAB });
  await b.evaluate("localStorage.setItem('workroom.org', 'default')");

  // ------------------------------------------------------------------------------------------------- what the server gives
  // Asked for one organization, an answer holds nothing of the other, and says only how much there is. Some have no word
  // of their own here: Default's project is not called after it, and the other's left its workspace when it moved.
  // The usage ones ask from 2020-01-01, so that a turn made before the first of this month is still in the answer. The
  // two lists below are built from this one helper on purpose: the check lets an answer without the organization's word
  // stand only when `plain` holds the very address it was asked with.
  const usage = (by) => `usage?by=${by}&since=2020-01-01`;
  const plain = ["org", "account", "project", "workspace"].map(usage);
  for (const org of ["default", LAB]) {
    const { word, other, name } = OF[org];
    for (const p of ["notices", "record?limit=2000", "budgets", usage("item"), usage("org"), usage("account"), usage("project"), usage("workspace"), "find?q=said"]) {
      const answer = await get(`/api/${p}${p.includes("?") ? "&" : "?"}org=${org}`);
      if (answer.entries) answer.entries = answer.entries.filter((e) => e.action !== "consent.accept");
      const said = JSON.stringify(answer), at = said.search(new RegExp(other, "i"));
      ok(at < 0 && (new RegExp(word, "i").test(said) || plain.includes(p)), `/api/${p} for ${name} holds its own and nothing of the other`, said.slice(Math.max(0, at - 150), at + 80));
    }
  }
  sent.length = 0;
  for (const org of ["default", LAB]) {
    for (const p of ["state", "tasks", "rooms", "goals", "schedules", "hooks", "mcp", "accounts", `accounts/${OF[org].word}-login/users`, "orgs", "requests", "settings", "agent-programs", "program-runs", "abilities", "track-record", "restart", "doctor", "notices", "budgets", "usage?by=item&since=2020-01-01", "record?limit=2000"])
      sent.push({ what: `/api/${p}`, org, text: JSON.stringify(await get(`/api/${p}${p.includes("?") ? "&" : "?"}org=${org}`)) });
    const found = spilled(org, OF[org].other);
    ok(!found.length, `nor does any list for ${OF[org].name}, asked for by a program`, found.join("\n"));
  }
  const all = await get("/api/notices"), mine = await get("/api/notices?org=default"), its = await get(`/api/notices?org=${LAB}`);
  ok(mine.elsewhere > 0 && mine.elsewhere === its.unread && mine.unread + its.unread === all.unread, "a notice is one organization's or the other's, and each says how many the other has", JSON.stringify([mine.unread, mine.elsewhere, its.unread, all.unread]));
  await post("/api/notices/read?org=default", { all: true });
  ok((await get("/api/notices?org=default")).unread === 0 && (await get(`/api/notices?org=${LAB}`)).unread === its.unread, "marking all read in one leaves the other's unread");
  ok((await get("/api/notices?org=nowhere")).notices.length === (await get("/api/notices?org=default")).notices.length, "a page left open on an organization that was removed gets the built-in one's");

  // ------------------------------------------------------------------------------------------------- what it refuses
  const link = await refused(`/api/tasks/${OF.default.has.letter}/links`, { task: OF[LAB].has.letter, as: "blocked_by" });
  ok(/409/.test(link) && !/quokka/i.test(link), "a task is not linked to one of another organization, and the refusal does not name it", link);
  for (const [org, login] of [["default", "quokka-login"], [LAB, "garden-login"]]) {
    const chat = await refused("/api/chats", { org, title: "Hi", prompt: "say hi", kind: login });
    ok(/ 40[09] /.test(chat), `a quick chat of ${OF[org].name} does not run as ${login}, which only the other may use`, chat);
  }
  // What new work runs as is the other's alone: the form offers it there and not here, where nothing runs unasked.
  await post("/api/settings", { key: "agent.default", value: "quokka-login" }); await accept();
  const chatForm = async (org) => {
    await b.evaluate(`localStorage.setItem('workroom.org', ${JSON.stringify(org)})`);
    await w.open("overview"); await b.reload(); await b.click("#chat-new"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 10000);
    await b.type("#task-prompt", "say from the form"); await b.click("#task-kind button"); await b.wait(MENU_ITEM, 5000);
    return b.evaluate(`[...document.querySelectorAll(${JSON.stringify(MENU_ITEM)})].map((e) => e.innerText).join(" | ")`);
  };
  const there = await chatForm(LAB), here = await chatForm("default");
  ok(/^Quokka login/.test(there) && /^Choose who runs it/.test(here) && !/garden/i.test(there) && /Garden login/.test(here) && !/quokka/i.test(here), "a new quick chat offers the accounts its organization may use, one for it alone too", `${there} -- ${here}`);
  const chats = async () => (await get("/api/state?org=default")).tasks.filter((t) => t.chat).length, before = await chats();
  await b.key("Escape"); await b.gone("[data-slot=popover-content]", 5000); await b.click("#task-create"); await b.until("/choose who runs it/.test(document.querySelector('#task-dialog')?.innerText + document.querySelector('#toast')?.innerText)", "the reason", 10000);
  ok(await chats() === before, "with nobody chosen it is refused, and says to choose");
  await b.click("#task-kind button"); await b.wait(MENU_ITEM, 5000); await b.click(`${MENU_ITEM}:nth-of-type(2)`); await b.click("#task-create");
  await waitFor(async () => await chats() === before + 1, "the chat that was chosen for", 15000);
  ok(await b.evaluate("document.querySelector('#task-dialog')?.hidden !== false"), "and the first of the list runs once it is picked");
  // The same for a task on a project here, which has no choice of its own (the form keeps what was picked last: read anew).
  await b.reload(); await b.click("#task-new"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 10000); await b.type("#task-prompt", "say from the task form");
  ok((await b.evaluate("document.querySelector('#task-kind')?.dataset.value")) === "" && /Choose who runs it/.test(await b.text("#task-kind")), "a new task there says that nobody is chosen", await b.text("#task-kind"));
  await b.click("#task-kind button"); await b.wait(MENU_ITEM, 5000); await b.click(`${MENU_ITEM}:nth-of-type(2)`);
  const tasksNow = async () => (await get("/api/state?org=default")).tasks.length, had = await tasksNow();
  await b.click("#task-create"); await waitFor(async () => await tasksNow() === had + 1, "the task that was chosen for", 15000);
  ok(true, "and is made once the first of the list is picked");
  // The one account a chat runs as becomes the other's: its page says so, with another to pick.
  const lent = `${w.base}/lent-agent.py`;
  fs.copyFileSync(path.join(import.meta.dirname, "fake_acp.py"), lent); fs.chmodSync(lent, 0o755);
  await post("/api/accounts", { id: "lent", label: "Lent login", kind: "acp", program: lent, args: "acp", egress: "", offer: true }); await accept();
  const chat = (await post("/api/chats", { org: "default", title: "On a lent one", prompt: "say hi", kind: "lent" })).id;
  await waitFor(async () => { const v = await view(chat); return v.task.state === "idle" && v.turns.length > 0; }, "the chat to rest");
  await post("/api/accounts/lent", { orgs: [LAB] });
  await b.evaluate(`location.hash = 'task-${chat}'`); await b.wait("#agent-off", 15000);
  const off = await b.text("#agent-off");
  ok(/Lent login can't be used in this organization, so this chat can't take a turn/.test(off) && !/turned off|Settings/.test(off) && await has("#agent-off-accounts"), "a chat whose account only another organization may use now says so, and where that is set", off);
  ok(/Lent login \(for other organizations only\)/.test(await b.text("#d-facts")), "and so do its details", await b.text("#d-facts"));
  if (process.argv[3]) await w.shot("agent-off-elsewhere.png");
  await b.click("#agent-off-move"); await b.until("!document.querySelector('#agent-off')", "the chat to run as the one picked", 15000);
  ok((await view(chat)).task.kind !== "lent", "and goes on as another, picked there");
  ok(!(await has("[role=menuitem][data-org]")), "and no menu that names organizations was left open");
} catch (e) { await w.done(e); }
await w.done();
