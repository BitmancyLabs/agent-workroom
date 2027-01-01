// Setting up work that is not code, as a person who runs a small shop's marketing does it: adding a project starts on
// a new folder, not on a list of code repositories, and opens the project's page at its top; the Files tab shows the
// Word and Excel files put in the folder with the person's own programs, opens one and hands one over; an agent half written is
// still there after a look at another page, and what it runs as says which choice is the model on this computer.
//   node pages-everyday-work.mjs WORKROOM [PICTURE-FOLDER]
// seconds: 12
// fits: crates/workroom/web-app/src/pages/ProjectFiles.tsx crates/workroom/web-app/src/pages/AgentPanel.tsx crates/workroom/web-app/src/pages/Agents.tsx crates/workroom/web-app/src/lib/agentDraft.ts crates/workroom/web-app/src/lib/agentRuns.ts crates/workroom/web-app/src/views/AddProject.tsx
import { docx, xlsx } from "./documents.mjs";
import { startWorkroom } from "./kitpage.mjs";
import fs from "node:fs";
import http from "node:http";

// A model server of the person's own, as far as an account's check asks.
const server = http.createServer((req, res) => { res.writeHead(200, { "content-type": "application/json" }); res.end('{"data":[{"id":"qwen"}]}'); });
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const w = await startWorkroom("pages-everyday-work");
const { b, ok, get, post } = w;
const text = (css) => b.evaluate(`document.querySelector(${JSON.stringify(css)})?.innerText ?? ""`);
try {
  // Another organization than the one with the code project, scrolled down on a long page before.
  const org = (await post("/api/orgs", { name: "Candle shop", example: "small-business" })).org?.id ?? "candle-shop";
  await w.open("orgs");
  await b.evaluate(`localStorage.setItem("workroom.org", ${JSON.stringify(org)})`);
  await b.reload(); await w.open("agents"); await b.wait("#ag-new", 15000);

  // An agent half written, a look at Accounts for what a choice is, and back.
  await b.click("#ag-new"); await b.wait("#ag-form #ag-name", 10000);
  await b.type("#ag-name", "Copywriter"); await b.type("#ag-about", "Writes emails and posts");
  await b.evaluate("location.hash = 'accounts'"); await b.wait("#account-list", 15000);
  await b.evaluate(`location.hash = 'agents'`); await b.wait("#ag-form #ag-name", 10000);
  const back = await b.evaluate("[document.querySelector('#ag-name').value, document.querySelector('#ag-about').value].join('|')");
  ok(back === "Copywriter|Writes emails and posts", "a half-written agent is still there after a look at another page", back);
  ok(/waits here/.test(await text("#ag-form")), "and the page says it waits", await text("#ag-form"));

  // What it runs as: the model on this computer is under a heading of its own and says where it is.
  const port = server.address().port;
  await post("/api/accounts", { id: "shop-model", label: "Shop model", kind: "model", base_url: `http://127.0.0.1:${port}`, model: "qwen" });
  await b.evaluate("location.hash = 'accounts'"); await b.wait("#account-list", 15000);
  await b.evaluate(`location.hash = 'agents'`); await b.wait("#ag-runs button", 10000);
  await b.until("!!document.querySelector('#ag-runs button')", "the choice to be drawn");
  await b.click("#ag-runs button"); await b.wait("[cmdk-item]", 5000);
  const menu = await b.evaluate("[...document.querySelectorAll('[cmdk-group]')].map((g) => g.textContent).find((t) => /Shop model/.test(t)) ?? ''");
  ok(/Your own models/.test(menu) && /On this computer, uses no plan/.test(menu), "the model on this computer says so where an agent's program is picked", menu);
  await w.shot("everyday-runs-as.png");
  await b.key("Escape");
  await b.evaluate("[...document.querySelectorAll('#ag-form button')].find((x) => x.textContent === 'Cancel').click()");
  await b.until("!document.querySelector('#ag-form')", "Cancel to close the new agent");
  await b.evaluate("location.hash = 'accounts'"); await b.wait("#account-list", 15000);
  await b.evaluate(`location.hash = 'agents'`); await b.wait("#ag-new", 10000);
  ok(!(await b.evaluate("!!document.querySelector('#ag-form')")), "Cancel lets what was written go: it does not come back");

  // An agent that is there: looked at with nothing typed, the panel shows its file as it is when it opens again; with one
  // line changed, that line waits and stands on the newer file.
  const [writer] = (await get(`/api/orgs/${org}/agents`)).agents;
  const fields = { name: writer.name, about: writer.about, kind: writer.kind, account: writer.account ?? "", model: "", effort: "", mode: writer.mode ?? "", tools: [], instructions: "Second version" };
  const away = async (meanwhile) => { await b.evaluate("location.hash = 'accounts'"); await b.wait("#account-list", 15000); await meanwhile(); await b.evaluate(`location.hash = 'agents/${org}/${writer.id}'`); await b.wait("#ag-form #ag-name", 10000); };
  const now = () => b.evaluate("[document.querySelector('#ag-about').value, document.querySelector('#ag-instructions').value, /Not saved yet/.test(document.querySelector('#ag-form').textContent)].join('|')");
  await b.evaluate(`location.hash = 'agents/${org}/${writer.id}'`); await b.wait("#ag-form #ag-name", 10000);
  await away(() => post(`/api/orgs/${org}/agents/${writer.id}`, fields));
  await b.until("document.querySelector('#ag-instructions').value === 'Second version'", "the newer file to show").catch(() => {});
  ok(await now() === `${writer.about}|Second version|false`, "an agent only looked at shows its file as it is now, with nothing to save", await now());
  await b.type("#ag-about", "Writes the shop's emails");
  await away(() => post(`/api/orgs/${org}/agents/${writer.id}`, { ...fields, instructions: "Third version" }));
  await b.until("document.querySelector('#ag-instructions').value === 'Third version'", "the newest file to show").catch(() => {});
  ok(await now() === "Writes the shop's emails|Third version|true", "a line changed and not saved waits, on the newest file", await now());
  // The same where the page left behind still waits for its list of agents, read before the change.
  const hold = `(() => { const real = window.fetch; const held = []; let free = false;
    window.letListsGo = () => { free = true; held.forEach((go) => go()); };
    window.fetch = async (...a) => { const r = await real(...a);
      if (!free && String(a[0]?.url ?? a[0]).endsWith("/api/orgs/${org}/agents")) await new Promise((go) => { held.push(go); window.listRead = true; });
      return r; }; })()`;
  await b.evaluate(hold);
  await away(async () => { await b.until("window.listRead", "the list to be read"); await post(`/api/orgs/${org}/agents/${writer.id}`, { ...fields, instructions: "Fourth version" }); });
  await b.evaluate("window.letListsGo()");
  await b.until("document.querySelector('#ag-instructions').value === 'Fourth version'", "the file as it is to show").catch(() => {});
  ok(await now() === "Writes the shop's emails|Fourth version|true", "a list asked for before the change is not taken for the newest", await now());
  await b.click("#ag-form .ag-close"); await b.until("!document.querySelector('#ag-form')", "the panel to close");
  // And where that read is the page's very first of the list, with nothing to show until it is there.
  await b.evaluate("location.hash = 'accounts'"); await b.wait("#account-list", 15000);
  const first = await b.send("Page.addScriptToEvaluateOnNewDocument", { source: hold });
  await b.reload(); await b.wait("#account-list", 15000); await b.until("window.listRead", "the first list to be read");
  await post(`/api/orgs/${org}/agents/${writer.id}`, { ...fields, instructions: "Fifth version" });
  await b.evaluate(`location.hash = 'agents/${org}/${writer.id}'`); await b.until("!document.querySelector('#account-list')", "the Agents page to open");
  await b.evaluate("window.letListsGo()");
  await b.wait("#ag-form #ag-name", 10000);
  await b.until("document.querySelector('#ag-instructions').value === 'Fifth version'", "the first list to be read again").catch(() => {});
  ok(/\|Fifth version\|/.test(await now()), "nor is the very first list, asked for before the change", await now());
  await b.click("#ag-form .ag-close"); await b.until("!document.querySelector('#ag-form')", "the panel to close");
  await b.send("Page.removeScriptToEvaluateOnNewDocument", { identifier: (first.result ?? first).identifier });
  await b.reload(); await b.wait("#ag-new", 15000);

  // On a phone the panel is a sheet: closing it lets what was written go, as Cancel does.
  await b.viewport(390, 844);
  await b.evaluate("location.hash = 'agents'"); await b.wait("#ag-new", 10000);
  await b.click("#ag-new"); await b.wait("[data-slot=sheet-content] #ag-name", 10000);
  await b.type("#ag-name", "Half an agent");
  await b.evaluate("[...document.querySelectorAll('[data-slot=sheet-content] button')].filter((x) => /^close$/i.test(x.getAttribute('aria-label') ?? x.textContent.trim())).pop().click()");
  await b.until("!document.querySelector('#ag-form')", "the sheet to close");
  await b.evaluate("location.hash = 'accounts'"); await b.wait("#account-list", 15000);
  await b.evaluate("location.hash = 'agents'"); await b.wait("#ag-new", 10000);
  ok(!(await b.evaluate("!!document.querySelector('#ag-form')")), "on a phone, a closed new agent does not come back over the page");
  await b.viewport(0);

  // A project for the shop: the dialog starts on a new folder, the code repositories one press away.
  await b.evaluate("document.querySelector('#main').scrollTop = 400");
  await b.click("#project-new"); await b.wait("#project-picker [data-pick=new][aria-selected=true]", 5000);
  ok(!/repositor|node_modules|branch|\bgit\b/i.test(await text("#project-dialog")), "adding a project where there is no code project starts on a new folder, with no word of code repositories", await text("#project-dialog"));
  await w.shot("everyday-add-project.png");
  await b.type("#project-picker [data-role=name]", "Refill launch"); await b.type("#project-picker [data-role=parent]", w.base);
  await b.click("#project-picker [data-role=create]"); await b.wait("#project-check:not([hidden]) [data-check=folder]", 10000);
  await b.click("#pc-add"); await b.wait("#pp-say-text", 15000);
  const p = (await get("/api/state")).projects.find((x) => x.name === "Refill launch");
  ok(await b.evaluate("location.hash") === `#project/${p.id}` && p.org === org, "the project's own page opens once it is added, in the organization that is open", JSON.stringify([await b.evaluate("location.hash"), p.org]));
  ok(await b.evaluate("document.querySelector('#main').scrollTop") === 0, "and it opens at its top, not as far down as the page before", String(await b.evaluate("document.querySelector('#main').scrollTop")));

  // Files put into the folder with other programs show, a system leftover does not, and one is handed over.
  await b.click("#pp-tab-files"); await b.wait("#pp-folder", 10000);
  await b.until("/The folder is empty so far/.test(document.querySelector('#pp-folder').textContent)", "the empty folder to be said");
  fs.mkdirSync(`${p.path}/Old`);
  fs.writeFileSync(`${p.path}/Launch brief.docx`, docx(["Launch brief", "Price: $34"]));
  fs.writeFileSync(`${p.path}/Old/Prices #1.xlsx`, xlsx([["Pot", 36, "A long note on where the pots are bought, and from whom, and why there"], ["Order by", { day: 46392 }]]));
  fs.writeFileSync(`${p.path}/.DS_Store`, "x");
  await b.click("#pp-tab-tasks"); await b.click("#pp-tab-files");
  await b.wait('#pp-folder [data-folder-file="Launch brief.docx"]', 10000);
  const shown = await b.evaluate("[...document.querySelectorAll('#pp-folder [data-folder-file]')].map((x) => x.dataset.folderFile).sort().join('|')");
  ok(shown === "Launch brief.docx|Old/Prices #1.xlsx", "the Files tab shows what the person put in the folder, also in a folder in it, and no system leftover", shown);
  await w.shot("everyday-files.png");
  await b.evaluate(`window.__downloaded = null; document.addEventListener('click', (e) => { const a = e.target.closest && e.target.closest('a[download]'); if (a) { window.__downloaded = a.download; e.preventDefault(); } }, true)`);
  await b.click('#pp-folder [data-folder-file="Old/Prices #1.xlsx"] .pp-folder-download');
  await b.until("window.__downloaded === 'Prices #1.xlsx'", "the download", 10000);
  ok(true, "Download hands a file of the folder over by its name");

  // Pressed, a file opens and says what is in it: from the folder, and one kept beside it.
  await b.click('#pp-folder [data-folder-file="Launch brief.docx"] .pp-file-open'); await b.wait("#pp-open-file .preview-doc", 10000);
  ok(/Launch brief\s+Price: \$34/.test(await text("#pp-open-file #preview")), "a press on a Word file of the folder opens what it says", await text("#pp-open-file"));
  await w.shot("everyday-open-word.png");
  await b.key("Escape"); await b.gone("#pp-open-file", 5000);
  await b.tap('#pp-folder [data-folder-file="Old/Prices #1.xlsx"]'); await b.wait("#pp-open-file [data-sheet=Budget] table", 10000);
  ok(/Pot\s+36/.test(await text("#pp-open-file #preview")) && /2027-01-05/.test(await text("#pp-open-file #preview")), "anywhere on the row of an Excel file opens it, a day in it as a day", await text("#pp-open-file"));
  await b.evaluate("window.__downloaded = null"); await b.click("#pp-open-download"); await b.until("window.__downloaded === 'Prices #1.xlsx'", "the download", 10000);
  await b.key("Escape"); await b.gone("#pp-open-file", 5000);
  await post(`/api/projects/${p.id}/files`, { name: "notes.md", data: Buffer.from("# Ask first\n\nThe wax is late.\n").toString("base64") });
  await b.wait('#pp-files [data-file="notes.md"]', 10000); await b.click('#pp-files [data-file="notes.md"] .pp-file-open'); await b.wait("#pp-open-file .preview-md", 10000);
  ok(/Ask first/.test(await text("#pp-open-file .preview-md h1, #pp-open-file .preview-md [role=heading]") || await text("#pp-open-file .preview-md")), "and one kept beside the folder opens the same way");
  await b.key("Escape"); await b.gone("#pp-open-file", 5000);
  // On a phone the window fits, and only the wide table in it moves to the side.
  for (const dark of [false, true]) {
    await b.viewport(390, 664); await b.evaluate(`localStorage.setItem('workroom.theme', '${dark ? "dark" : "light"}')`); await b.reload(); await b.wait('#pp-folder [data-folder-file="Old/Prices #1.xlsx"]', 15000);
    await b.click('#pp-folder [data-folder-file="Old/Prices #1.xlsx"] .pp-file-open'); await b.wait("#pp-open-file [data-sheet=Budget] table", 10000); await b.settle();
    const fit = await b.evaluate("(() => { const r = document.querySelector('#pp-open-file').getBoundingClientRect(), t = document.querySelector('#pp-open-file .preview-table'); return [r.left >= 0 && r.right <= innerWidth && r.bottom <= innerHeight, t.scrollWidth > t.clientWidth, getComputedStyle(t).backgroundImage.includes('gradient')]; })()");
    ok(fit.every(Boolean), `on a phone, ${dark ? "dark" : "light"}: the window fits, and a table wider than it says at its side that there is more`, JSON.stringify(fit));
    await w.shot(`everyday-open-phone-${dark ? "dark" : "light"}.png`);
    await b.key("Escape"); await b.gone("#pp-open-file", 5000);
  }
} catch (e) { server.close(); await w.done(e); }
server.close();
await w.done();
