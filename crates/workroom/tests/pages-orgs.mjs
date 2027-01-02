// seconds: 21
// The Organizations and Agents pages: an organization made, opened and removed from the page, a project put in it and
// back, and an agent of it made, changed and removed there, each checked against what the API then holds; then both
// pages at a phone's width.
//   node pages-orgs.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { git, startWorkroom, sleep } from "./kitpage.mjs";

const w = await startWorkroom("pages-orgs");
const { b, ok, get, post, answer, fits, pick } = w;
const ORG = "field-notes-desk";
const orgOf = async (id) => (await get("/api/orgs")).orgs.find((o) => o.id === id);
const agentsOf = async () => (await get(`/api/orgs/${ORG}/agents`)).agents;
// Another organization picked in the side column.
const switchTo = async (id, name) => {
  await b.click("#org-switch"); await b.click(`[role=menuitem][data-org=${id}]`, 5000);
  await b.until(`document.querySelector('#org-switch').innerText.includes(${JSON.stringify(name)})`, `${name} to be open`); await b.settle();
};

try {
  // A tool of this machine, so an agent can be given one; "Before you start" is accepted again after it.
  await post("/api/mcp", { id: "notes", command: "/bin/cat" });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });

  // The built-in organization is there, says why it cannot be removed, and has no Remove.
  await w.open("orgs");
  await b.wait("[data-org=default]", 10000);
  ok(!(await b.evaluate("!!document.querySelector('[data-org=default] .org-remove')")) && /Built in, so it can’t be removed/.test(await b.text("[data-org=default]")),
    "the built-in organization has no Remove, and says why it stays", await b.text("[data-org=default]"));
  ok(/what it is for|research desk/.test(await b.text("#view-orgs")), "the page says in plain words what an organization is for");

  // New organization, from its dialog.
  await b.click("#org-new"); await b.wait("#org-form", 5000);
  await b.click("#org-save");
  ok(/Give it a name first/.test(await b.text("#org-form")), "saving with no name says what is missing", await b.text("#org-form"));
  await b.type("#org-name", "Field notes desk"); await b.type("#org-about", "Keeps the notes of each visit"); await b.type("#org-notes", "Write the date first.");
  await b.click("#org-save");
  await b.wait(`[data-org=${ORG}]`, 10000);
  const made = await orgOf(ORG);
  ok(made?.name === "Field notes desk" && made.about === "Keeps the notes of each visit" && made.notes === "Write the date first.", "the new organization is in GET /api/orgs, with its line and notes", JSON.stringify(made));
  // With accounts added, the form asks which of them the new organization may use.
  ok(!(await b.evaluate("!!document.querySelector('#org-logins')")), "with no account added there is none to pick");
  for (const id of ["studio", "press"]) await post("/api/accounts", { id, kind: "claude", label: `The ${id} plan`, login_dir: `~/logins/${id}` });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  await w.open("orgs"); await b.wait("#org-new", 10000);
  await b.click("#org-new"); await b.wait("#org-logins [data-account=press]", 20000);
  ok(/None picked/.test(await b.text("#org-logins")) && await b.evaluate("[...document.querySelectorAll('#org-logins button')].every((x) => x.getAttribute('aria-pressed') === 'false')"),
    "a new organization is given no account that was not picked for it, and the form says so", await b.text("#org-logins"));
  await b.click("#org-logins [data-account=press]"); await b.type("#org-name", "Picked desk"); await b.click("#org-save");
  await b.wait("[data-org=picked-desk]", 10000);
  const orgsOf = Object.fromEntries((await get("/api/accounts")).accounts.map((a) => [a.id, (a.orgs ?? []).join()]));
  ok(orgsOf.press === "" && orgsOf.studio === `default,${ORG}`, "the one picked is its too, and the other stays with the organizations there were", JSON.stringify(orgsOf));
  await post("/api/orgs/picked-desk/remove");
  // The only account there is, for some organizations: given to a new one only when it is picked.
  await post("/api/accounts/press/remove");
  await b.click("#org-new"); await b.wait("#org-logins [data-account=studio]", 20000);
  ok(!(await b.evaluate("!!document.querySelector('#org-logins [data-account=press]')")) && /None picked/.test(await b.text("#org-logins")),
    "the only account comes picked when every organization may use it, not when it is for some", await b.text("#org-logins"));
  await b.key("Escape"); await b.until("!document.querySelector('#org-form')", "the form to close");
  // Added since the list was read, and slow to be told: the form waits for it, rather than make one with every account.
  await post("/api/accounts", { id: "late", kind: "claude", label: "The late plan", login_dir: "~/logins/late" });
  await b.evaluate("(() => { const real = window.fetch; window.fetch = async (u, o) => { if (/api\\/accounts(\\?|$)/.test(String(u?.url ?? u))) await new Promise((r) => setTimeout(r, 2500)); return real(u, o); }; })()");
  await b.click("#org-new"); await b.wait("#org-form", 5000);
  ok(/Reading your accounts/.test(await b.text("#org-save")), "until the accounts are read the form says so and makes nothing", await b.text("#org-save"));
  await b.wait("#org-logins [data-account=late]", 20000);
  ok(/Make it/.test(await b.text("#org-save")), "then it asks for them all, the one just added too", await b.text("#org-logins"));
  for (const id of ["studio", "late"]) await post(`/api/accounts/${id}/remove`);
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  await w.open("orgs"); await b.wait(`[data-org=${ORG}]`, 10000);
  ok(/0\s*agents/.test(await b.text(`[data-org=${ORG}]`)), "its card counts its agents", await b.text(`[data-org=${ORG}]`));

  // Edit it.
  await b.click(`[data-org=${ORG}] .org-edit`); await b.wait("#org-form", 5000);
  await b.type("#org-about", "Keeps the notes of every visit"); await b.click("#org-save");
  await b.until(`fetch('/api/orgs').then((r) => r.json()).then((v) => v.orgs.find((o) => o.id === '${ORG}')?.about === 'Keeps the notes of every visit')`, "the edit to be saved");
  ok(true, "Edit changes its line about it");

  // Put the project in it, from the project's menu. The project names a workflow of the built-in organization for its
  // new tasks, which the new one has not got: the move asks which of the new one's workflows they get, or none (its
  // default), instead of being refused with a command to type.
  const pid = w.project.id;
  await post("/api/orgs/default/workflows", { text: ["schema: 1", "id: check-by-me", "name: Check by me", "start: todo", "", "steps:",
    "  - id: todo", "    name: To do", "    category: backlog", "  - id: done", "    name: Done", "    category: done", ""].join("\n") });
  await post(`/api/projects/${pid}/settings`, { key: "workflow", value: "check-by-me" });
  await b.wait(`[data-project="${pid}"] .project-org button`, 5000);
  await pick(`[data-project="${pid}"] .project-org`, "Field notes desk");
  await b.wait("#org-move-go", 10000); await b.until("/None/.test(document.querySelector('#org-move')?.innerText ?? '')", "its workflows", 10000).catch(() => {});
  const asked = await b.text("#org-move");
  ok(/Move .* to Field notes desk/.test(asked) && /a workflow of their own where it is now/.test(asked) && !/check-by-me/.test(asked) && /None/.test(asked) && (await get("/api/state")).projects.find((p) => p.id === pid)?.org !== ORG,
    "moving a project that names a workflow asks which of the new organization's workflows it gets first, and moves nothing yet", asked);
  await b.click("#org-move-go");
  await b.until(`fetch('/api/state').then((r) => r.json()).then((s) => s.projects.find((p) => p.id === ${pid})?.org === '${ORG}')`, "the project to be in it");
  await b.gone("#org-move", 10000).catch(() => {});
  const moved = await get(`/api/projects/${pid}/settings`);
  ok((await orgOf(ORG)).projects.includes(pid) && moved.workflow === null && moved.org === ORG && !(await b.evaluate("!!document.querySelector('#org-move')")),
    "Move it puts the project in the organization, its new tasks on that organization's default workflow", JSON.stringify({ org: moved.org, workflow: moved.workflow, now: moved.workflow_now }));

  // Limits: the organization holds every project in it to ask before a command, whatever the project allows, and the
  // project's settings say where each value comes from and that the organization held this one back.
  await post(`/api/projects/${pid}/settings`, { key: "rules.commands", value: "allow" });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  const askWords = (await get("/api/settings")).settings.find((r) => r.key === "rules.commands").choice_labels?.ask?.[0] ?? "Ask";
  await b.click(`[data-org=${ORG}] .org-edit`); await b.wait("#org-limits", 5000);
  await pick("#org-limit-rules-commands", `At most: ${askWords}`);
  await b.click("#org-save");
  await b.until(`fetch('/api/orgs').then((r) => r.json()).then((v) => v.orgs.find((o) => o.id === '${ORG}')?.limits?.['rules.commands'] === 'ask')`, "the limit to be saved");
  await b.wait(`[data-org=${ORG}] .org-limits`, 5000);
  ok(/Running a command: at most/.test(await b.text(`[data-org=${ORG}] .org-limits`)) && (await get("/api/state")).projects.find((p) => p.id === pid)?.agent.rules.commands === "ask",
    "an organization's limit is set from its Edit dialog, said on its card, and holds the project's own allow to ask", await b.text(`[data-org=${ORG}]`));
  await w.open("tasks"); await switchTo(ORG, "Field notes desk");
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  const LV = "#ps-levels-list [data-level-key='rules.commands']";
  await b.wait(LV, 10000);
  // Short by default: only what something changed from Workroom's defaults, each with where it comes from; every level
  // of one setting on demand.
  ok(/Held back by Field notes desk/.test(await b.text(LV)) && !(await b.evaluate(`!!document.querySelector("${LV} [data-level]")`))
    && !(await b.evaluate("!!document.querySelector(\"#ps-levels-list [data-level-key='rules.edits']\")")) && /use Workroom's default/.test(await b.text("#ps-levels-defaults summary")),
    "the project's levels list only what is changed from Workroom's defaults, each with where it comes from, and fold the rest", await b.text("#ps-levels"));
  await b.click(`${LV} [data-levels-toggle]`);
  await b.wait(`${LV} [data-level]`, 5000);
  const lv = await b.evaluate(`(() => { const e = document.querySelector("${LV}"); return { from: e.dataset.from, use: e.dataset.inUse,
    on: [...e.querySelectorAll('[data-level]')].filter((c) => c.dataset.on !== undefined).map((c) => c.dataset.level), levels: [...e.querySelectorAll('[data-level]')].map((c) => c.dataset.level) }; })()`);
  ok(lv.from === "org" && lv.use === "ask" && JSON.stringify(lv.on) === '["org"]' && JSON.stringify(lv.levels) === '["builtin","computer","org","project"]'
    && /Field notes desk holds this/.test(await b.text(LV)) && /Field notes desk holds this/.test(await b.text('#project-settings .setting[data-key="rules.commands"]')),
    "the project's settings show each level of a value left to right, mark the organization's limit as the one in use, and say so by the rule", JSON.stringify(lv) + await b.text(LV));
  ok(/^New work runs as .+\./.test(await b.text("#ps-levels [data-level-key='new_work']")),
    "the levels start with which agent new work runs as, and why", await b.text("#ps-levels [data-level-key='new_work']"));
  const RULE = '#project-settings .setting[data-key="rules.commands"]';
  const lock = await b.evaluate(`(() => { const r = document.querySelector('${RULE}'); const btn = (v) => r.querySelector('button[data-value="' + v + '"]');
    return { allow: btn("allow").disabled && btn("allow").dataset.locked !== undefined, ask: btn("ask").disabled, deny: btn("deny").disabled,
      source: r.querySelector('.setting-source')?.dataset.source, here: document.querySelector('#ps-levels-picture [aria-current=step]')?.dataset.step,
      list: document.querySelector('#project-settings .setting[data-key="agent.egress"]')?.textContent ?? "" }; })()`);
  ok(lock.allow && !lock.ask && !lock.deny && lock.source === "project" && lock.here === "project" && /takes its place|take its place/.test(lock.list),
    "under a limit the looser choice is locked, the setting's chip says it is the project's own, the picture marks the project, and a list says it takes the place of this computer's", JSON.stringify(lock));
  await b.evaluate("document.querySelector('#ps-levels')?.scrollIntoView()"); await w.shot("levels.png");
  // Each level opens where it is changed: the organization's chip goes to Organizations.
  await b.click(`${LV} button[data-level="org"]`);
  await b.until("location.hash.startsWith('#orgs') && document.querySelector('#project-settings')?.hidden !== false", "Organizations to open from the organization's level");
  ok(true, "a level of the levels view opens the place where it is changed");
  // A task says why it works as it does: its rule held by the organization, with the level it comes from.
  const held = await post("/api/tasks", { project_id: pid, title: "Why so", prompt: "argv" });
  await b.goto(`${w.url}#task-${held.id}`);
  await b.wait("#d-why summary", 20000);
  await b.evaluate("document.querySelector('#d-why summary').click()");
  await b.wait("#d-why [data-why='rules.commands']", 10000);
  const why = await b.evaluate("(() => { const r = document.querySelector(\"#d-why [data-why='rules.commands']\"); return { from: r.dataset.from, text: r.innerText, agent: document.querySelector(\"#d-why [data-why='agent']\")?.innerText ?? '' }; })()");
  ok(why.from === "org" && /Field notes desk/.test(why.text) && /Runs as/.test(why.agent),
    "a task's Why it works this way says who it runs as and that its organization holds its commands to ask", JSON.stringify(why));
  await post(`/api/orgs/${ORG}`, { limits: { "rules.commands": "" } });
  await post(`/api/projects/${pid}/settings`, { key: "rules.commands", unset: true });
  await w.open("orgs"); await switchTo("default", "Default");

  // Open switches to it and goes to its agents.
  await b.click(`[data-org=${ORG}] .org-open`);
  await b.until(`location.hash === '#agents/${ORG}' && !document.querySelector('#view-agents').hidden`, "the Agents page, of the organization by its address");
  ok(await b.evaluate(`localStorage.getItem('workroom.org') === '${ORG}'`) && /Field notes desk/.test(await b.text("#org-switch")), "Open switches the organization", await b.text("#org-switch"));
  await b.until("/No agents in Field notes desk yet/.test(document.querySelector('#view-agents').innerText)", "the empty state");
  ok(true, "an organization with no agents says how to make one");

  // A new agent, with the four parts of its form.
  await b.click("#ag-new"); await b.wait("#ag-form", 5000);
  const heads = await b.evaluate("[...document.querySelectorAll('#ag-form section h3')].map((h) => h.innerText.trim())");
  ok(JSON.stringify(heads) === JSON.stringify(["Who it is", "How it thinks", "What it can use", "How it works on its own"]), "the agent's form has its four parts, in order", JSON.stringify(heads));
  await b.type("#ag-name", "Weekly writer"); await b.type("#ag-about", "Turns the visit notes into a letter");
  const listed = await b.evaluate("!!document.querySelector('#ag-model button')");
  if (listed) await pick("#ag-model", "Sonnet"); else await b.type("#ag-model-text", "sonnet");
  await pick("#ag-mode", "Plans first");
  await b.click("#ag-tool-notes");
  await b.type("#ag-instructions", "Keep it under a page.");
  // Its decision rights: three headings added to its instructions once, and the offer goes while they are there.
  await b.wait("#ag-rights", 5000);
  await b.click("#ag-rights");
  await b.until("!document.querySelector('#ag-rights')", "the headings to be added");
  const rights = "Keep it under a page.\n\n## Decides alone\n- \n\n## Asks you about\n- \n\n## Never\n- \n";
  ok(await b.evaluate("document.querySelector('#ag-instructions').value") === rights,
    "Add what it decides puts Decides alone, Asks you about and Never under its instructions, and is offered no more", await b.evaluate("document.querySelector('#ag-instructions').value"));
  await b.click("#ag-save");
  await b.until(`fetch('/api/orgs/${ORG}/agents').then((r) => r.json()).then((v) => v.agents.some((a) => a.id === 'weekly-writer'))`, "the agent to be made");
  let a = (await agentsOf()).find((x) => x.id === "weekly-writer");
  ok(a?.model === "sonnet" && a.mode === "plan" && a.about === "Turns the visit notes into a letter" && a.instructions === rights.trim() && JSON.stringify(a.tools) === '["notes"]',
    "the agent made on the page is in its organization's agents, with its model, mode, tool and instructions", JSON.stringify(a));
  ok(!(await get("/api/orgs/default/agents")).agents.some((x) => x.id === "weekly-writer"), "and not in the built-in organization's");
  await b.wait('[data-agent="weekly-writer"]', 5000);
  ok(/Weekly writer/.test(await b.text('[data-agent="weekly-writer"]')) && /sonnet/.test(await b.text('[data-agent="weekly-writer"]')), "its card shows its name and what it runs on", await b.text('[data-agent="weekly-writer"]'));
  await w.shot("orgs-agent.png");
  // The agent open is in the address, and a reload opens it again.
  ok((await b.evaluate("location.hash")) === `#agents/${ORG}/weekly-writer`, "the agent open is in the address", await b.evaluate("location.hash"));
  await b.reload();
  await b.until("document.querySelector('#ag-form #ag-name')?.value === 'Weekly writer'", "the agent after a reload", 20000).catch(() => {});
  ok((await b.evaluate("document.querySelector('#ag-form #ag-name')?.value")) === "Weekly writer" && /Field notes desk/.test(await b.text("#org-switch")),
    "a reload opens the same agent of the same organization", await b.evaluate("location.hash"));

  // Change its model in place.
  await b.wait("#ag-form #ag-who", 5000);
  if (listed) await pick("#ag-model", "Opus"); else await b.type("#ag-model-text", "opus");
  ok(/Not saved yet/.test(await b.text("#ag-form")), "a change says it is not saved yet");
  await b.click("#ag-save");
  await b.until(`fetch('/api/orgs/${ORG}/agents').then((r) => r.json()).then((v) => v.agents.find((a) => a.id === 'weekly-writer')?.model === 'opus')`, "the model to change");
  a = (await agentsOf()).find((x) => x.id === "weekly-writer");
  ok(a.model === "opus" && a.mode === "plan" && JSON.stringify(a.tools) === '["notes"]', "Save changes its model and keeps the rest", JSON.stringify(a));

  // The built-in organization has an agent of the same id. Opened by its address while this one has a change not
  // saved, the panel is that agent's own, not this one's draft over it (which Save would have written into it).
  // Both lists are read once first, so neither is loading when the address changes.
  await post("/api/orgs/default/agents", { name: "Weekly writer", about: "The built-in organization's own", kind: "claude" });
  await b.evaluate("location.hash = '#agents/default'");
  await b.until("/built-in organization's own/.test(document.querySelector('#view-agents [data-agent=\"weekly-writer\"]')?.innerText ?? '')", "the built-in organization's list");
  await b.evaluate(`location.hash = '#agents/${ORG}/weekly-writer'`);
  await b.until("document.querySelector('#ag-form #ag-about')?.value === 'Turns the visit notes into a letter'", "this organization's agent again");
  await b.type("#ag-about", "Words not saved");
  await b.evaluate("location.hash = '#agents/default/weekly-writer'");
  const builtIn = "document.querySelector('#ag-form #ag-about')?.value === \"The built-in organization's own\"";
  await b.until(builtIn, "the built-in organization's agent in the panel").catch(() => {});
  ok(await b.evaluate(builtIn), "an agent of the same id in another organization opens with its own values, not the draft of the one before",
    await b.evaluate("document.querySelector('#ag-form #ag-about')?.value"));
  // A model saved in the agent's file that its program no longer offers is said in amber on its panel.
  if (listed) {
    await post("/api/orgs/default/agents/weekly-writer", { name: "Weekly writer", about: "The built-in organization's own", kind: "claude", model: "retired-model" });
    await b.reload();
    await b.wait("#ag-form #ag-model-missing", 15000).catch(() => {});
    ok(/retired-model is not one of the models Claude Code offers now/.test(await b.text("#ag-form")),
      "an agent's saved model that its program no longer offers is said in amber", await b.text("#ag-thinks"));
  }
  await post("/api/orgs/default/agents/weekly-writer/remove");
  // A new agent's draft closes when another organization is picked in the side column.
  await b.evaluate(`location.hash = '#agents/${ORG}'`);
  await b.click("#ag-new", 10000); await b.wait("#ag-form #ag-name", 5000);
  await b.type("#ag-name", "Draft of the desk");
  await switchTo("default", "Default");
  ok(!(await b.evaluate("!!document.querySelector('#ag-form')")), "a new agent's draft closes when another organization is picked in the side column");
  await b.evaluate(`location.hash = '#agents/${ORG}/weekly-writer'`);
  await b.until("document.querySelector('#ag-form #ag-about')?.value === 'Turns the visit notes into a letter'", "the organization's own agent again");

  // New task as this agent goes in the organization's own project, with the agent picked from that organization's list.
  await b.wait("#ag-form .ag-task:not([disabled])", 5000);
  await b.click("#ag-form .ag-task"); await b.wait("#task-dialog:not([hidden])", 5000);
  await b.until(`document.querySelector('#task-project')?.dataset.value === '${pid}' && document.querySelector('#task-named')?.dataset.value === 'weekly-writer'`, "the form to take the agent and its project");
  ok(/Weekly writer's instructions/.test(await b.text("#task-named-note")), "New task from an organization's agent picks a project of that organization and the agent", await b.text("#task-form"));
  await b.click("#task-cancel"); await b.until("document.querySelector('#task-dialog').hidden", "the form to close");

  // At a phone's width: the list, the agent in a sheet, and the organizations, none running off the side.
  await b.viewport(390, 844);
  await w.open("agents"); await b.wait('[data-agent="weekly-writer"] .ag-open', 10000);
  ok(await fits(), "the Agents page fits a phone's width", await b.evaluate("`${document.scrollingElement.scrollWidth} > ${innerWidth}`"));
  await b.click('[data-agent="weekly-writer"] .ag-open'); await b.wait("[data-slot=sheet-content] #ag-form", 5000);
  ok(await fits() && await b.evaluate("document.querySelector('[data-slot=sheet-content]').scrollWidth <= innerWidth"), "an agent opens in a sheet that fits a phone's width");
  await b.key("Escape");
  await w.open("orgs"); await b.wait(`[data-org=${ORG}]`, 10000);
  ok(await fits(), "the Organizations page fits a phone's width", await b.evaluate("`${document.scrollingElement.scrollWidth} > ${innerWidth}`"));
  await w.shot("orgs-phone.png");
  await b.viewport();

  // Remove the agent, after the confirm.
  await w.open("agents"); await b.wait('[data-agent="weekly-writer"] .ag-open', 10000);
  await b.click('[data-agent="weekly-writer"] .ag-open'); await b.wait("#ag-form .ag-remove", 5000);
  await b.click("#ag-form .ag-remove"); await answer("Keep it");
  ok((await agentsOf()).some((x) => x.id === "weekly-writer"), "Keep it keeps the agent");
  await b.click("#ag-form .ag-remove"); await answer("Remove it");
  await b.until(`fetch('/api/orgs/${ORG}/agents').then((r) => r.json()).then((v) => v.agents.length === 0)`, "the agent to go");
  ok(!(await b.evaluate("!!document.querySelector('[data-agent=\"weekly-writer\"]')")), "Remove takes the agent away, on the page and in the API");

  // New agent opened before this machine's programs have answered: once they do, it runs the machine's default
  // program, not the "claude" it was drawn with. The answer is held back in the page, and says another program is
  // the default, as a machine whose default is not Claude Code says it.
  const other = (await get("/api/agent-programs")).agents.find((p) => p.kind !== "claude");
  const otherName = (await get(`/api/orgs/${ORG}/agents`)).kinds.find((k) => k.kind === other.kind).name;
  await b.goto(w.url);
  await b.evaluate(`(() => {
    const real = window.fetch;
    let go; const gate = new Promise((r) => (go = r));
    window.__programsGo = go;
    window.fetch = async (url, init) => {
      const r = await real(url, init);
      if (!String(url).startsWith('/api/agent-programs')) return r;
      const v = await r.json(); await gate;
      for (const p of v.agents) p.default = p.kind === ${JSON.stringify(other.kind)};
      return new Response(JSON.stringify(v), { status: 200, headers: { 'content-type': 'application/json' } });
    };
  })()`);
  await b.evaluate(`location.hash = '#agents/${ORG}'`);
  await b.click("#ag-new", 20000); await b.wait("#ag-form #ag-runs button", 5000);
  const drawn = await b.text("#ag-runs button");
  await b.evaluate("window.__programsGo()");
  await b.wait("#agent-programs [data-program]", 10000); await b.settle();
  ok((await b.text("#ag-runs button")).includes(otherName) && !/Not saved yet/.test(await b.text("#ag-form")),
    "a new agent opened before the programs answered takes the machine's default program once they do", `${drawn} -> ${await b.text("#ag-runs button")}`);
  // The accounts, and what the form takes while they are read: Claude Code is not signed in, so the form stands at a
  // second login of it ("work"), and nothing counts as changed. Then Claude Code is signed in and the accounts are
  // read again: the form goes back to Claude Code's own login, and still nothing counts as changed.
  await post("/api/accounts", { id: "work", kind: "claude", label: "The work plan", login_dir: "~/logins/work" });
  await b.goto(w.url);
  await b.evaluate(`(() => {
    const real = window.fetch;
    let signedIn = false;
    window.fetch = async (url, init) => {
      const r = await real(url, init);
      if (!String(url).startsWith('/api/accounts')) return r;
      window.__acctHits = (window.__acctHits ?? 0) + 1;
      const v = await r.json();
      const claude = v.accounts.find((a) => a.default);
      claude.signed_in = signedIn ? 'yes' : 'no';
      const work = v.accounts.find((a) => a.id === 'work');
      if (work) { work.signed_in = 'yes'; work.offered = true; }
      return new Response(JSON.stringify(v), { status: r.status, headers: { 'content-type': 'application/json' } });
    };
    window.__signIn = () => { signedIn = true; };
  })()`);
  await b.evaluate(`location.hash = '#agents/${ORG}'`);
  await b.click("#ag-new", 20000); await b.wait("#ag-form #ag-runs button", 5000);
  await b.until("document.querySelector('#ag-runs')?.dataset.account === 'work'", "the form at the login new work runs as", 15000);
  ok(!/Not added yet/.test(await b.text("#ag-form")), "the form at the login new work runs as counts as no change");
  // Claude Code is signed in after all, and "Check again" reads the accounts again: the form goes back to Claude
  // Code's own login, and still nothing counts as changed.
  await b.evaluate("window.__signIn()");
  await b.click("#ag-check", 20000);
  const own = `document.querySelector('#ag-runs')?.dataset.kind === 'claude' && document.querySelector('#ag-runs')?.dataset.account === ''`;
  await b.until(own, "the form back at Claude Code's own login", 15000);
  ok(!/Not added yet/.test(await b.text("#ag-form")), "going back to the default program's own login counts as no change");
  // A login the person picks under "Runs as" themselves stays, also once Claude Code is signed in and read again.
  const planItem = `[...document.querySelectorAll('[data-slot=popover-content] [data-slot=command-item]')].find((e) => e.innerText.split('\\n')[0].trim() === 'The work plan')`;
  await b.click("#ag-runs button"); await b.wait("[cmdk-item]", 5000);
  const menu = await b.evaluate(`[...document.querySelectorAll('[cmdk-group] [cmdk-item]')].map((i) => i.innerText.split('\\n')[0].trim())`);
  ok(menu.includes("The work plan"), "The work plan in the Runs as menu", JSON.stringify(menu));
  await b.evaluate(`${planItem}.click()`);
  await b.until("document.querySelector('#ag-runs')?.dataset.account === 'work'", "the form at the picked login");
  await b.click("#ag-check", 20000);
  await b.until("window.__acctHits >= 3", "the accounts read again", 15000);
  await b.settle();
  ok(await b.evaluate("document.querySelector('#ag-runs')?.dataset.account === 'work'"),
    "a login the person picked under Runs as stays", await b.text("#ag-runs button"));
  await b.evaluate("[...document.querySelectorAll('#ag-form button')].find((x) => x.innerText.trim() === 'Cancel').click()");
  await b.gone("#ag-form", 5000);
  await post("/api/accounts/work/remove", { anyway: true });

  // A program that cannot start says why in a few plain words, and what it printed is folded away under them.
  await b.goto(w.url);
  await b.evaluate(`(() => {
    const real = window.fetch;
    window.fetch = async (url, init) => {
      const r = await real(url, init);
      if (!String(url).startsWith('/api/agent-programs')) return r;
      const v = await r.json();
      const p = v.agents.find((x) => x.found);
      Object.assign(p, { version: null, version_error: 'Hermes Agent could not start: a file it needs is missing',
        version_output: '~/.local/bin/hermes: line 4: ~/.hermes/venv/bin/python: No such file or directory' });
      window.__broken = p.kind;
      return new Response(JSON.stringify(v), { status: 200, headers: { 'content-type': 'application/json' } });
    };
  })()`);
  await b.evaluate(`location.hash = '#agents/${ORG}'`);
  await b.wait("#agent-programs .ag-start-error", 10000);
  const broken = await b.evaluate("window.__broken");
  const card = `#agent-programs [data-program="${broken}"]`;
  ok((await b.text(`${card} .ag-start-error`)) === "Hermes Agent could not start: a file it needs is missing"
    && await b.evaluate(`!document.querySelector('${card} .ag-start-output').open && /No such file or directory/.test(document.querySelector('${card} .ag-start-output pre').textContent)`),
    "a program that cannot start shows a short plain reason, with what it printed folded away", await b.text(card));

  // A browser that has chosen no organization opens where the work is, worked out once for the visit: a turn that
  // ends in another organization's project meanwhile does not move the page, nor close a new agent half written.
  const repo2 = `${w.base}/repo2`;
  fs.mkdirSync(repo2); git(repo2, "init", "-q", "-b", "main"); fs.writeFileSync(`${repo2}/README.md`, "# two\n"); git(repo2, "add", "-A"); git(repo2, "commit", "-q", "-m", "first");
  const p2 = (await post("/api/projects", { path: repo2, start_tracking: false })).id;
  const turnIn = async (project, title) => {
    const t = (await post("/api/tasks", { project_id: project, title, prompt: "say done" })).id;
    await post(`/api/tasks/${t}/start`);
    for (let i = 0; i < 200 && (await get(`/api/tasks/${t}`)).task.state !== "idle"; i++) await sleep(150);
  };
  await turnIn(pid, "Note the visit");
  await b.goto(w.url);
  await b.evaluate("localStorage.removeItem('workroom.org')");
  await b.reload();
  await b.evaluate("location.hash = '#agents'");
  await b.until("/Field notes desk/.test(document.querySelector('#org-switch')?.innerText ?? '')", "the organization where the work is", 15000).catch(() => {});
  ok(/Field notes desk/.test(await b.text("#org-switch")), "with none chosen, the page opens on the organization of the project worked on last", await b.text("#org-switch"));
  await b.click("#ag-new"); await b.wait("#ag-form", 5000);
  await b.type("#ag-name", "Half written");
  await turnIn(p2, "Tidy the other readme");
  // That nothing changes is the check: the time the page takes to hear of the turn's end, and more.
  await sleep(1500);
  ok(await b.evaluate("document.querySelector('#ag-form #ag-name')?.value === 'Half written'") && /Field notes desk/.test(await b.text("#org-switch")),
    "a turn ending in another organization's project leaves the organization and the half-written agent as they were", await b.text("#org-switch"));
  await b.evaluate("[...document.querySelectorAll('#ag-form button')].find((x) => x.innerText.trim() === 'Cancel')?.click()");
  await b.gone("#ag-form", 5000).catch(() => {});

  // Removing the organization while the project is in it is refused in words; once the project is back, it goes.
  await w.open("orgs"); await b.wait(`[data-org=${ORG}] .org-remove`, 10000);
  await b.click(`[data-org=${ORG}] .org-remove`);
  ok(/Put each in another organization first/.test(await b.text("[data-slot=alert-dialog-content]")), "the confirm says the project must leave first", await b.text("[data-slot=alert-dialog-content]"));
  await answer("Remove it");
  ok(!!(await orgOf(ORG)), "an organization with a project is not removed");
  await pick(`[data-project="${pid}"] .project-org`, "Default");
  await b.until(`fetch('/api/state').then((r) => r.json()).then((s) => s.projects.find((p) => p.id === ${pid})?.org === 'default')`, "the project to be back");
  await b.click(`[data-org=${ORG}] .org-remove`); await answer("Remove it");
  await b.until(`fetch('/api/orgs').then((r) => r.json()).then((v) => !v.orgs.some((o) => o.id === '${ORG}'))`, "the organization to go");
  await b.until(`!document.querySelector('[data-org=${ORG}]')`, "its card to go");
  await b.gone("#org-switch", 5000).catch(() => {});
  ok(await b.evaluate("localStorage.getItem('workroom.org') === 'default' && !document.querySelector('#org-switch')"),
    "removing the open organization goes back to the built-in one, and with it alone there is nothing to switch", await b.evaluate("localStorage.getItem('workroom.org')"));

  // Someone new to all of it starts from an example: Household fills the form in plain words, and the organization
  // comes with example workflows and their agents, which they can change or remove.
  await b.click("#org-new"); await b.wait("#org-start [data-start=household]", 5000);
  await b.click("#org-start [data-start=household]");
  ok(await b.evaluate("document.querySelector('#org-name').value === 'Household' && /Never send/.test(document.querySelector('#org-notes').value)"),
    "choosing Household fills in its name and standing notes, which the person can change", await b.evaluate("document.querySelector('#org-notes').value"));
  await w.shot("org-from-example.png");
  await b.click("#org-start [data-start=none]");
  ok(await b.evaluate("document.querySelector('#org-name').value === ''"), "choosing Nothing empties the form again");
  await b.click("#org-start [data-start=household]");
  await b.type("#org-name", "Our family");
  await b.click("#org-save");
  await b.wait("[data-org=our-family]", 10000);
  const wfs = (await get("/api/orgs/our-family/workflows")).workflows.map((x) => x.id);
  ok(wfs.includes("draft-and-approve") && wfs.includes("research-and-decide") && /Never send/.test((await orgOf("our-family"))?.notes ?? ""),
    "made from the example, the organization has its notes and two example workflows to start from", JSON.stringify(wfs));
} catch (e) { await w.done(e); }
await w.done();
