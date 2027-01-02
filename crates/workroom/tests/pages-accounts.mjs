// seconds: 35
// The Accounts, Usage and budgets, and Tools pages: add an account of each way through the page and find it in the
// API, see a refusal in the server's own words, keep a key that no page then shows, add a budget, add and remove a
// tool, and a phone's width with nothing pushed out sideways.
//   node pages-accounts.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import http from "node:http";
import { startWorkroom, sleep, waitFor } from "./kitpage.mjs";
import { standIn } from "./server-form.mjs";

// Three sections, side by side, each in a Workroom of its own: this file runs the first, accounts added, changed and
// removed; pages-account-programs.mjs (a program's own sign-in and update) and pages-usage-tools.mjs (usage, budgets and
// tools) run the others by setting ACCOUNTS_PART.
const PART = process.env.ACCOUNTS_PART ?? "";
if (!["", "account-programs", "usage-tools"].includes(PART)) throw new Error(`pages-accounts.mjs has no part ${PART}`);
const w = await startWorkroom(PART ? `pages-${PART}` : "pages-accounts");
const { b, ok, get, post, answer, choose, dialogText, noDialog, press } = w;
// A button by the words on it, inside what `within` names (the open dialog by default).
// The menu's Allow more turns, by its words.
const ALLOW_ITEM = "[...document.querySelectorAll('[role=menuitem]')].find((e) => e.innerText.trim() === 'Allow more turns')";
// A key typed in an account's form while it changes its program: it goes to the account that is saved, after it.
const TYPED_KEY = "kk-page-typed";
// The row menu of a budget, opened as a finger opens it.
const budgetMenu = async (id) => {
  await b.evaluate(`document.querySelector('#budget-list li[data-budget=${id}]').scrollIntoView({ block: 'center' })`); await b.settle();
  await b.tap(`#budget-list li[data-budget=${id}] button[aria-label^='More for']`);
  await b.wait(`#budget-edit-${id}`, 5000);
};
try {
  if (PART === "usage-tools") {
  // A budget of each item, before any turn has run: there is no item to let past it, so its menu offers no "Allow
  // more turns" (which could only have sent item 0).
  await post("/api/budgets", { id: "each-item", scope: "item", measure: "turns", limit: "5", period: "total" });
  await w.open("usage");
  await b.wait("#budget-list li[data-budget=each-item]", 20000);
  await budgetMenu("each-item");
  ok(!(await b.evaluate(`!!${ALLOW_ITEM}`)), "a budget of each item with no item counted yet offers no Allow more turns", await b.text("[role=menu]"));
  await b.key("Escape");
  }

  // ---------------------------------------------------------------------------------------------- accounts
  if (PART === "") {
  await w.open("accounts");
  await b.wait("#account-list li[data-account=claude]", 20000);
  ok((await b.text("#view-accounts")).startsWith("Accounts"), "the Accounts page opens with its title");
  ok(/Sign-in/i.test(await b.text("#account-list")), "each account says what it is in words (Sign-in)");

  // A turn that the account's usage limit refuses: the account shows that it rests, and until when.
  const cut = await post("/api/tasks", { project_id: w.project.id, title: "Cut by the limit", prompt: "limit 3600" });
  await post(`/api/tasks/${cut.id}/start`);
  for (let i = 0; i < 100 && !(await get("/api/accounts")).accounts.some((a) => a.resting_until); i++) await sleep(200);
  await b.reload(); await w.open("accounts");
  await b.until("/Resting until/.test(document.querySelector('#account-list li[data-account=claude]')?.innerText ?? '')", "the account to show it rests");
  // A time, with its day before it once the rest ends after midnight (restEnds): "1:20 AM" or "Fri, Dec 18 1:20 AM".
  ok(/Resting until (\d|[A-Z][a-z]{2}, [A-Z][a-z]{2} \d+ \d)/.test(await b.text("#account-list li[data-account=claude]")), "an account that reached its usage limit shows until when it rests", await b.text("#account-list li[data-account=claude]"));

  // A model server on this machine, with a refusal first.
  await b.click("#account-add");
  await b.wait("#account-form");
  await b.click("[data-way=server]");
  await b.type("#account-form input[name=label]", "Llama on this machine");
  await b.click("#account-form-save");
  ok(/Give the server’s address/.test(await dialogText()), "a missing address is said before anything is sent");
  await b.type("#account-form input[name=base_url]", "http://127.0.0.1:8011/llm");
  await b.type("#account-form input[name=model]", "llama-3.3-70b");
  await b.type("#account-form input[name=context_tokens]", "65536");
  await b.click("#account-form-save");
  await b.until("/behind a path/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the server's refusal in the dialog");
  ok(/behind a path/.test(await dialogText()), "the server's refusal of an address with a path is shown in its own words", await dialogText());
  await b.type("#account-form input[name=base_url]", "http://127.0.0.1:8011");
  await b.click("#account-form-save");
  await b.until("/Account added/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the account to be added");
  // It is saved already: nothing is left to cancel, so Done is the one way on.
  const addedButtons = await b.evaluate("[...document.querySelectorAll('[data-slot=dialog-content] form button')].map((x) => x.innerText.trim()).filter(Boolean)");
  ok(!addedButtons.includes("Cancel") && addedButtons.includes("Done"), "Account added offers Done, not Cancel", JSON.stringify(addedButtons));
  await press("Done"); await noDialog();
  let acc = (await get("/api/accounts")).accounts.find((a) => a.id === "llama-on-this-machine");
  ok(acc && acc.base_url === "http://127.0.0.1:8011" && acc.model === "llama-3.3-70b" && acc.context_tokens === 65536 && acc.signed_in === "none",
    "a model server added through the page is in GET /api/accounts with its address, model and context size", JSON.stringify(acc));
  await b.wait("#account-list li[data-account=llama-on-this-machine]");
  ok(/Your own model server/i.test(await b.text("#account-list")), "it is listed as a model server of the person's own");
  // Offering it asks "Before you start" again: the page says so at once, with no reload.
  await b.until("!document.querySelector('#consent-banner').hidden", "the Before you start banner");
  ok((await get("/api/state")).consent_needed === true && /No agent starts until you read/.test(await b.text("#consent-banner")),
    "after an account is offered, the page shows that Before you start waits to be read, without a reload");

  // Agents here get no sign-in of Claude Code's own login (agent.login_file is none), so the new server was made what
  // new work runs as; the list says which one is, and another offered one can be made it with one press.
  ok(acc.new_work_default === true && (await get("/api/accounts")).accounts.find((a) => a.id === "claude").sign_in_hidden === true,
    "a server added while the agents' sign-in is none is made what new work runs as", JSON.stringify(acc));
  await b.until("!!document.querySelector('#account-list li[data-account=llama-on-this-machine] [data-new-work=yes]')", "the row to say new work runs as it");
  ok((await get("/api/accounts")).accounts.find((a) => a.id === "claude").signed_in === "no" && !/claude auth login/.test(await b.text("#account-list li[data-account=claude]")),
    "the login agents are given none of is not called signed in, and no sign-in command is offered for it");
  // With new work on the server, the default login's row does not say every project runs it: it runs where a task or a
  // project chooses it. The default login is not signed in, and is not called ready either.
  const claudeRow = () => b.text("#account-list li[data-account=claude]");
  ok(/Default login: runs only where a task or project chooses it/.test(await claudeRow()) && !/Every project runs it/.test(await claudeRow()),
    "the default login's row says it runs only where a task or project chooses it, not that every project runs it", await claudeRow());
  const kindsNow = (await get("/api/state")).projects.find((p) => p.id === w.project.id).kinds;
  ok(kindsNow[0].word === "llama-on-this-machine" && kindsNow[0].default === true, "a new task lists it first", JSON.stringify(kindsNow));
  await b.click("#account-default-claude");
  await b.until("!!document.querySelector('#account-list li[data-account=claude] [data-new-work=yes]')", "Claude Code's own login to be what new work runs as");
  ok(!(await get("/api/settings")).settings?.some?.((x) => x.key === "agent.default" && x.file_value) && (await get("/api/accounts")).accounts.find((a) => a.id === "claude").new_work_default === true,
    "Use for new work on the default login takes the setting out again");
  ok(/Default login, offered always/.test(await claudeRow()) && /New work runs as it/.test(await claudeRow()), "the default login's row then says new work runs as it", await claudeRow());
  // A new agent runs as the person's default login only when it is signed in: Claude Code's own login is not here, so a
  // new agent takes the first signed-in one, the model server, and not Claude Code because it came first.
  await w.open("agents");
  await b.click("#ag-new", 10000); await b.wait("#ag-form #ag-runs", 10000);
  const runsAs = "document.querySelector('#ag-runs button')?.getAttribute('aria-label') ?? ''";
  await b.until(`/^Runs as: Llama on this machine/.test(${runsAs})`, "the new agent to run as the signed-in model server").catch(() => {});
  ok(/^Runs as: Llama on this machine/.test(await b.evaluate(runsAs)), "a new agent runs as the first signed-in login when the default login is not signed in", await b.evaluate(runsAs));
  await w.open("accounts");
  await b.wait("#account-list li[data-account=llama-on-this-machine]", 20000);

  // An account an item runs as, switched to another program: the dialog says what uses it in plain words and offers a
  // new account beside it, or the switch anyway, whose items start new conversations.
  const editServer = async () => {
    await b.evaluate("document.querySelector('#account-list li[data-account=llama-on-this-machine]').scrollIntoView({ block: 'center' })"); await b.settle();
    await b.tap("#account-list li[data-account=llama-on-this-machine] button[aria-label^='More for']");
    await b.click("#account-edit-llama-on-this-machine");
    await b.wait("#account-form [data-name=server-kind][data-value=pi]");
    await b.click("#account-form [data-name=server-kind][data-value=pi]");
    // The server's key, typed in the same form as the change of program.
    await b.type("#account-form input[name=password]", TYPED_KEY);
    await b.click("#account-form-save");
    await b.wait("#account-in-use", 10000);
  };
  const user = await post("/api/tasks", { project_id: w.project.id, title: "Uses the server", prompt: "say hi", kind: "llama-on-this-machine" });
  await editServer();
  ok(/is in use: item \d+ \("Uses the server"\) runs as it/.test(await b.text("#account-in-use")) && /Switch to Pi anyway/.test(await b.text("#account-in-use"))
    && /Add a new account for Pi/.test(await b.text("#account-in-use")),
    "switching a used account's program says in plain words what uses it and offers two ways on", await b.text("#account-in-use"));
  ok(!(await b.evaluate("[...document.querySelectorAll('[data-sonner-toast], #toast')].some((t) => /is in use/.test(t.innerText))")),
    "the question is in the dialog, not also in a note at the bottom");
  await b.click("#account-add-instead");
  await b.until("/Account added/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the new account to be added");
  await press("Done"); await noDialog();
  let accs = (await get("/api/accounts")).accounts;
  ok(accs.find((a) => a.id === "llama-on-this-machine")?.kind === "claude" && accs.some((a) => a.kind === "pi" && a.label === "Llama on this machine (Pi)" && a.base_url === "http://127.0.0.1:8011"),
    "Add a new account keeps the used one as it was and adds the new program beside it with the same server", JSON.stringify(accs.map((a) => [a.id, a.kind, a.label])));
  const addedCopy = accs.find((a) => a.kind === "pi" && a.label === "Llama on this machine (Pi)");
  ok(addedCopy?.key?.set === true && accs.find((a) => a.id === "llama-on-this-machine")?.key?.set !== true,
    "the key typed with Add a new account is kept for the account that was added, and not for the one that was there",
    JSON.stringify([addedCopy?.key, accs.find((a) => a.id === "llama-on-this-machine")?.key]));
  // Two programs on one model server are shown as that server once, with each program under it, so neither reads as a
  // copy or a leftover of the other.
  const copy = accs.find((a) => a.kind === "pi" && a.base_url === "http://127.0.0.1:8011");
  const server = "#account-list li[data-server='http://127.0.0.1:8011']";
  await b.until(`!!document.querySelector("${server} li[data-account=${copy.id}]")`, "the two programs under one server").catch(() => {});
  ok(await b.evaluate(`!!document.querySelector("${server} li[data-account=llama-on-this-machine]") && !!document.querySelector("${server} li[data-account=${copy.id}]")
    && document.querySelectorAll("#account-list li[data-server]").length === 1`),
    "two accounts on one model server are listed under that server once", await b.text("#account-list"));
  const serverText = await b.text(`${server} > div`);
  const rowsText = await b.evaluate(`[...document.querySelectorAll("${server} li[data-account] > div:first-child")].map((r) => r.innerText).join(" | ")`);
  ok(/127\.0\.0\.1:8011/.test(serverText) && !/127\.0\.0\.1:8011/.test(rowsText) && /Claude Code and Pi each run on it as an account of their own/.test(serverText) && /None of them is a copy/.test(serverText),
    "the server's address is said once, in its heading, which says each program is an account of its own", `${serverText} || ${rowsText}`);
  // The copy is taken out again: two accounts of one program on one server are the same login, which is refused.
  // Removing an account an agent runs as: the dialog names the agent and moves it to another login first, the
  // program on the same server by default, so it is not left unable to run.
  await post("/api/orgs/default/agents", { name: "Pi helper", kind: "pi", account: copy.id, instructions: "Help." });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  await b.reload(); await w.open("accounts");
  await b.wait(`#account-list li[data-account=${copy.id}]`, 20000);
  await b.evaluate(`document.querySelector('#account-list li[data-account=${copy.id}]').scrollIntoView({ block: 'center' })`); await b.settle();
  await b.tap(`#account-list li[data-account=${copy.id}] button[aria-label^='More for']`);
  await b.click(`#account-remove-${copy.id}`);
  await b.wait("#account-remove-form", 10000);
  const removeText = await b.text("#account-remove-form");
  ok(/is in use/.test(removeText) && /the named agent pi-helper/.test(removeText) && /^Move them to: Llama on this machine/.test(await b.evaluate("document.querySelector('#account-move-to button')?.getAttribute('aria-label') ?? ''")),
    "removing an account an agent runs as names the agent, and offers to move it to the other program on the same server", removeText);
  await b.click("#account-remove-move");
  await b.gone("#account-remove-form", 10000);
  const piHelper = (await get("/api/orgs/default/agents")).agents.find((a) => a.id === "pi-helper");
  ok(!(await get("/api/accounts")).accounts.some((a) => a.id === copy.id) && piHelper?.ok && piHelper.kind === "claude" && piHelper.account === "llama-on-this-machine",
    "Move them and remove moves the agent to that login, with its program, and then removes the account", JSON.stringify(piHelper));
  // An agent whose login was removed anyway is mended on its own panel, with one pick of another login.
  await post("/api/accounts", { id: "spare", kind: "claude", label: "Spare plan", login_dir: "~/logins/spare" });
  await post("/api/orgs/default/agents/pi-helper", { ...piHelper, account: "spare" });
  await post("/api/accounts/spare/remove", { anyway: true });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  await w.open("agents");
  await b.wait("[data-agent=pi-helper]", 20000);
  ok(/which is gone/.test(await b.text("[data-agent=pi-helper]")), "the agent's card says the login it runs as is gone", await b.text("[data-agent=pi-helper]"));
  await b.click("[data-agent=pi-helper] .ag-open");
  await b.wait("#ag-mend #ag-mend-runs button", 10000);
  await b.click("#ag-mend-runs button"); await choose("Llama on this machine");
  await b.click("#ag-mend-save");
  await b.until("fetch('/api/orgs/default/agents').then((r) => r.json()).then((v) => v.agents.some((a) => a.id === 'pi-helper' && a.ok && a.account === 'llama-on-this-machine'))", "the agent to be mended").catch(() => {});
  const mended = (await get("/api/orgs/default/agents")).agents.find((a) => a.id === "pi-helper");
  ok(mended?.ok && mended.account === "llama-on-this-machine" && mended.instructions.trim() === "Help.", "one pick of another login mends the agent and keeps the rest of it", JSON.stringify(mended));
  await post("/api/orgs/default/agents/pi-helper/remove");
  await w.open("accounts");
  await b.wait("#account-list li[data-account=llama-on-this-machine]", 20000);
  for (const a of (await get("/api/accounts")).accounts.filter((x) => x.kind === "pi")) await post(`/api/accounts/${a.id}/remove`);
  await editServer();
  await b.click("#account-switch-anyway");
  await b.until("/Account saved/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the switch to be saved");
  await press("Done"); await noDialog();
  ok((await get("/api/accounts")).accounts.find((a) => a.id === "llama-on-this-machine")?.kind === "pi"
    && (await get(`/api/tasks/${user.id}`)).events.some((e) => e.kind === "note" && /now runs Pi/.test(e.data.text ?? "")),
    "Switch anyway changes the program and tells the item its next turn starts a new conversation");
  ok((await get("/api/accounts")).accounts.find((a) => a.id === "llama-on-this-machine")?.key?.set === true,
    "the key typed with Switch anyway is kept for that account, and not thrown away", JSON.stringify((await get("/api/accounts")).accounts.find((a) => a.id === "llama-on-this-machine")?.key));

  // With more than one organization, an account says which of them may use it, and what uses it now.
  const desk = (await post("/api/orgs", { name: "Letters desk" })).org?.id ?? "letters-desk";
  await w.open("accounts");
  await b.wait("#account-list li[data-account=llama-on-this-machine]", 20000);
  await b.evaluate("document.querySelector('#account-list li[data-account=llama-on-this-machine]').scrollIntoView({ block: 'center' })"); await b.settle();
  await b.tap("#account-list li[data-account=llama-on-this-machine] button[aria-label^='More for']");
  await b.click("#account-edit-llama-on-this-machine");
  await b.wait(`#account-orgs button[data-org=${desk}]`, 10000);
  await b.until("!!document.querySelector('#account-used-by')", "what uses the account to be said").catch(() => {});
  ok(/Every organization/.test(await b.text("#account-orgs")) && await b.evaluate("document.querySelector('#account-orgs button[data-org=\"\"]').getAttribute('aria-pressed') === 'true'")
    && /Used now by .*Uses the server/.test(await b.text("#account-orgs")),
    "an account's form offers every organization by default and says what uses it now", await b.text("#account-orgs"));
  await b.click(`#account-orgs button[data-org=${desk}]`);
  await b.click("#account-form-save");
  await noDialog();
  await b.until(`fetch('/api/accounts').then((r) => r.json()).then((v) => v.accounts.find((a) => a.id === 'llama-on-this-machine')?.orgs?.length === 1)`, "the organizations to be saved").catch(() => {});
  ok(JSON.stringify((await get("/api/accounts")).accounts.find((a) => a.id === "llama-on-this-machine")?.orgs) === JSON.stringify([desk]),
    "picking one organization keeps the account for that organization's projects", JSON.stringify((await get("/api/accounts")).accounts.find((a) => a.id === "llama-on-this-machine")));
  await post("/api/accounts/llama-on-this-machine", { orgs: [] });

  // An agent is set to run as that account by its own name, in one menu of every login, under its program's name (a
  // model server of the person's own under "Your own models", which says where it is): no
  // program is picked first, and a program that runs only on a model server is not offered with no server.
  // Read anew: the page still has the account as one of the other organization's, for it was changed behind its back.
  await w.open("agents"); await b.reload();
  await b.click("#ag-new", 20000); await b.wait("#ag-form #ag-runs button", 10000);
  await b.type("#ag-name", "Server helper");
  await b.click("#ag-runs button");
  await b.wait("[cmdk-item]", 5000);
  const menu = await b.evaluate(`[...document.querySelectorAll('[cmdk-group]')].map((g) => [g.querySelector('[cmdk-group-heading]')?.innerText.trim() ?? '',
    [...g.querySelectorAll('[cmdk-item]')].map((i) => i.innerText.split('\\n')[0].trim())])`);
  const listed = (await get("/api/accounts")).accounts;
  ok(listed.every((a) => menu.some(([g, items]) => g === (a.base_url && !a.api ? "Your own models" : a.kind_name) && items.includes(a.label))),
    "Runs as lists every login Accounts lists, each under its program's name, and a model server under Your own models", JSON.stringify(menu));
  ok(menu.some(([g, items]) => g === "Your own models" && items.includes("Llama on this machine")) && !menu.some(([, items]) => items.includes("Pi")),
    "an account of a program that runs only on a model server is offered by its own name, and the program is never offered without one", JSON.stringify(menu));
  await choose("Llama on this machine");
  await b.until("document.querySelector('#ag-runs')?.dataset.kind === 'pi' && document.querySelector('#ag-runs')?.dataset.account === 'llama-on-this-machine'", "the agent to run as the Pi account");
  ok(/It runs Pi/.test(await b.text("#ag-form #ag-thinks")), "the form says which program that account runs", await b.text("#ag-form #ag-thinks"));
  await b.click("#ag-save");
  await b.until("fetch('/api/orgs/default/agents').then((r) => r.json()).then((v) => v.agents.some((a) => a.id === 'server-helper'))", "the agent to be saved");
  const helper = (await get("/api/orgs/default/agents")).agents.find((a) => a.id === "server-helper");
  ok(helper?.ok && helper.kind === "pi" && helper.account === "llama-on-this-machine", "the saved agent's file names the account and its program", JSON.stringify(helper));
  // Back to a program's own login: its program comes with it, and the account is no longer named.
  await b.click("#ag-runs button"); await b.wait("[cmdk-item]", 5000);
  await choose("Claude Code");
  await b.until("document.querySelector('#ag-runs')?.dataset.kind === 'claude' && document.querySelector('#ag-runs')?.dataset.account === ''", "the agent to run as Claude Code's own login");
  await b.click("#ag-save");
  await b.until("fetch('/api/orgs/default/agents').then((r) => r.json()).then((v) => v.agents.some((a) => a.id === 'server-helper' && a.kind === 'claude' && !a.account))", "the change to be saved").catch(() => {});
  const back = (await get("/api/orgs/default/agents")).agents.find((a) => a.id === "server-helper");
  ok(back?.kind === "claude" && !back.account, "picking a program's own login names that program and no account", JSON.stringify(back));
  await post("/api/orgs/default/agents/server-helper/remove");
  await w.open("accounts");
  await b.wait("#account-list li[data-account=llama-on-this-machine]", 20000);
  await post("/api/accounts/llama-on-this-machine", { kind: "claude", fresh: true });

  // Model only: the server's model itself, with no agent program around it.
  await b.click("#account-add"); await b.wait("#account-form");
  await b.click("[data-way=server]");
  await b.wait("#account-form [data-name=server-kind][data-value=model]");
  ok(!(await b.evaluate("!!document.querySelector('#account-model-only')")), "the words about Model only are not shown for an agent program");
  await b.click("#account-form [data-name=server-kind][data-value=model]");
  await b.wait("#account-model-only");
  ok(/No agent program/.test(await b.text("#account-model-only")) && /sandbox/.test(await b.text("#account-model-only")) && /asking you first/.test(await b.text("#account-model-only")),
    "choosing Model only says there is no agent program, and that its tools work in the sandbox and ask first", await b.text("#account-model-only"));
  await b.type("#account-form input[name=label]", "Just the model");
  await b.type("#account-form input[name=base_url]", "http://127.0.0.1:8011");
  await b.type("#account-form input[name=model]", "llama-3.3-70b");
  await b.click("#account-form-save");
  await b.until("/Account added/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the Model only account to be added");
  await press("Done"); await noDialog();
  const plain = (await get("/api/accounts")).accounts.find((a) => a.label === "Just the model");
  ok(plain?.kind === "model" && plain.base_url === "http://127.0.0.1:8011" && plain.model === "llama-3.3-70b" && plain.signed_in === "none",
    "a Model only account added through the page has the server and the model", JSON.stringify(plain));
  await b.wait(`#account-list li[data-account=${plain?.id}]`);
  // The agents here have no sign-in, so it became what new work runs as, as the server above did: that goes back first.
  if ((await get("/api/accounts")).accounts.find((a) => a.id === plain?.id)?.new_work_default) {
    await b.click("#account-default-claude");
    await b.until("!!document.querySelector('#account-list li[data-account=claude] [data-new-work=yes]')", "Claude Code's own login to be what new work runs as again");
  }
  await post(`/api/accounts/${plain?.id}/remove`);

  // A sign-in: the page shows the command and asks for no password.
  await b.click("#account-add"); await b.wait("#account-form");
  ok(await b.evaluate("!document.querySelector('#account-form input[type=password]')"), "a sign-in asks for no password");
  await b.type("#account-form input[name=label]", "Work plan");
  await b.type("#account-form input[name=login_dir]", "~/.claude-work");
  await b.click("#account-form-save");
  await b.until("/Now sign it in/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the sign-in command");
  ok(/CLAUDE_CONFIG_DIR=.*claude-work claude auth login/.test(await dialogText()), "after adding a sign-in the page shows the command to run", await dialogText());
  await press("Done"); await noDialog();
  // Offered, but not signed in: the row says so beside "Offered", so an offered account is not read as one that runs.
  await b.until("/Offered for new tasks/.test(document.querySelector('#account-list li[data-account=work-plan]')?.innerText ?? '')", "the sign-in's row");
  const plan = (await get("/api/accounts")).accounts.find((a) => a.id === "work-plan");
  const planRow = await b.text("#account-list li[data-account=work-plan] [data-offered]");
  ok(plan.offered && plan.signed_in !== "yes" && /Offered for new tasks, though (not signed in|sign-in not known)/.test(planRow),
    "an offered account that is not signed in says so beside Offered", JSON.stringify([plan.offered, plan.signed_in, planRow]));
  ok(/Offered for new tasks, though not answering/.test(await b.text("#account-list li[data-account=llama-on-this-machine] [data-offered]")),
    "nor is an offered server that does not answer called ready", await b.text("#account-list li[data-account=llama-on-this-machine] [data-offered]"));

  // A named profile of an ACP agent Workroom does not know: its program, the words that start it, its network list
  // and its sign-in file, each typed into the form, and each in the account as saved.
  await b.click("#account-add"); await b.wait("#account-form");
  await b.click("#account-form button[aria-label^='Program:']");
  await choose("Another ACP agent");
  await b.wait("#account-form input[name=args]");
  await b.type("#account-form input[name=label]", "Fast local agent");
  await b.type("#account-form input[name=program]", "/bin/sh");
  await b.type("#account-form input[name=args]", "serve --acp --model fast");
  await b.type("#account-form input[name=egress]", "llm.example.com:443");
  await b.type("#account-form input[name=login_file]", "~/.fast-agent/token.json");
  await b.click("#account-form-save");
  await b.until("/Account added/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the ACP profile to be added");
  await press("Done"); await noDialog();
  acc = (await get("/api/accounts")).accounts.find((a) => a.id === "fast-local-agent");
  ok(acc?.kind === "acp" && acc.args === "serve --acp --model fast" && acc.egress === "llm.example.com:443" && /\.fast-agent\/token\.json$/.test(acc.sign_in_file ?? ""),
    "an ACP profile added through the page keeps its own start words, network list and sign-in file", JSON.stringify(acc));
  // Its edit form shows them back, and a change of its words is saved as typed.
  await b.wait("#account-list li[data-account=fast-local-agent]");
  await b.evaluate("document.querySelector('#account-list li[data-account=fast-local-agent]').scrollIntoView({ block: 'center' })"); await b.settle();
  await b.tap("#account-list li[data-account=fast-local-agent] button[aria-label^='More for']");
  await b.click("#account-edit-fast-local-agent");
  await b.wait("#account-form input[name=args]");
  ok((await b.evaluate("document.querySelector('#account-form input[name=args]').value")) === "serve --acp --model fast", "the edit form shows the profile's start words");
  await b.type("#account-form input[name=args]", "serve --acp --model slow");
  await b.click("#account-form-save"); await noDialog();
  acc = (await get("/api/accounts")).accounts.find((a) => a.id === "fast-local-agent");
  ok(acc.args === "serve --acp --model slow" && acc.egress === "llm.example.com:443", "a profile's start words changed through the page are saved, its network kept", JSON.stringify(acc));

  // An API key: kept, and never shown back.
  // Made up as the test runs, so no key-shaped text sits in the repository.
  const secret = ["made", "up", "for", "this", "run", String(Date.now())].join("-");
  await b.click("#account-add"); await b.wait("#account-form");
  await b.click("[data-way=key]");
  await b.type("#account-form input[name=label]", "Claude API");
  ok(await b.evaluate("document.querySelector('#account-form input[name=key]').type === 'password'"), "the key field hides what is typed");
  await b.type("#account-form input[name=key]", secret);
  await b.click("#account-form-save");
  await b.until("/Account added/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the key account to be added");
  await press("Done"); await noDialog();
  acc = (await get("/api/accounts")).accounts.find((a) => a.id === "claude-api");
  ok(acc?.api === "anthropic" && acc.key?.set && acc.key.usable && acc.key.last4 === secret.slice(-4), "the key account is there with its key set", JSON.stringify(acc));
  await b.wait("#account-list li[data-account=claude-api]");
  ok(!(await b.evaluate("document.body.innerHTML")).includes(secret), "the key is nowhere on the page");
  ok(/Key set/.test(await b.text("#account-list li[data-account=claude-api]")), "the row says a key is set");
  const keyOffered = await b.evaluate(`document.querySelector('#account-list li[data-account=claude-api] [data-offered]')?.innerText ?? ''`);
  ok(acc.offered ? keyOffered === "Offered for new tasks" : !/though/.test(keyOffered), "an account that can run a turn adds nothing beside Offered", keyOffered);

  // Remove, with the kit's confirm.
  await b.tap("#account-list li[data-account=work-plan] button[aria-label^='More for']");
  await b.click("#account-remove-work-plan");
  await b.wait("[data-slot=alert-dialog-content]");
  await answer("Remove account");
  await b.until("!document.querySelector('#account-list li[data-account=work-plan]')", "the removed account to go");
  ok(!(await get("/api/accounts")).accounts.some((a) => a.id === "work-plan"), "an account removed through the page is gone from the API");

  // An account turned off while a task runs it: the task says so above its box, who turned it off and when, and
  // Settings lists the change under Changes, newest first.
  await post("/api/accounts", { id: "off-plan", kind: "claude", label: "Off plan", login_dir: "~/logins/off-plan" });
  await post("/api/accounts/off-plan/offer", { offer: true });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  const offTask = await post("/api/tasks", { project_id: w.project.id, title: "Runs off plan", prompt: "argv", kind: "off-plan" });
  await b.goto(`${w.url}#task-${offTask.id}`);
  await b.reload();
  await b.wait(`#t-key[data-id="${offTask.id}"]`, 20000);
  ok(!(await b.evaluate("!!document.querySelector('#agent-off')")), "a task whose agent is on says nothing of it");
  await post("/api/accounts/off-plan/offer", { offer: false });
  await b.reload();
  await b.wait("#agent-off", 20000);
  const offText = await b.text("#agent-off");
  ok(/^Off plan is turned off, so this task can't take a turn\. You turned it off in Settings on .+\.\s+Run this task as\b[\s\S]*Run it as this[\s\S]*Or turn Off plan back on: Open Settings/.test(offText),
    "a task whose agent was turned off says so above its box: who, when, the fix in place, and where it is turned back on", offText);
  const agentCell = await b.evaluate("[...document.querySelectorAll('dt')].find((d) => d.textContent === 'Agent')?.nextElementSibling?.textContent ?? 'no Agent row'");
  ok(agentCell === "Off plan (turned off in Settings)", "the task's details name its agent as turned off, not as the default login", agentCell);
  await b.click("#agent-off-settings");
  await b.wait("#settings-nav [data-section=changes]", 10000);
  ok(await b.evaluate("!document.querySelector('#settings-body section[data-section=agent]').hidden"), "Open Settings opens the agent's section");
  await b.click("#settings-nav [data-section=changes]");
  await b.wait("#settings-changes li[data-key='agent.kinds']", 10000);
  const [first, second] = await b.evaluate("[...document.querySelectorAll('#settings-changes li')].slice(0, 2).map((li) => li.innerText)");
  ok(/You set More agents to choose for a task (to |back to the default)/.test(first) && !/off-plan/.test(first),
    "Settings lists the change that turned it off first, by the setting's label and who made it", first);
  ok(/You set More agents to choose for a task to .*off-plan/.test(second), "and the change that turned it on, below it", second);
  await b.click("#settings-close");
  // The fix in place: the person picks another agent the project offers, and the task runs as it from its next turn.
  await b.goto(`${w.url}#task-${offTask.id}`);
  await b.wait("#agent-off-fix", 20000);
  ok(await b.evaluate("document.querySelector('#agent-off-pick')?.dataset.value") !== "off-plan", "the picker does not offer the agent that is off");
  await b.click("#agent-off-move");
  await b.until("!document.querySelector('#agent-off')", "the task to run as the agent picked", 15000);
  const moved = (await get(`/api/tasks/${offTask.id}`));
  ok(moved.task.kind !== "off-plan" && moved.agent_off === null, "the task runs as the agent picked, and says nothing more of the one that is off", JSON.stringify(moved.task.kind));
  await b.until("/You moved this task to/.test(document.body.innerText)", "the conversation to say the person moved it", 10000);
  await post("/api/accounts/off-plan/remove");

  // A server that will not take the key typed with "Add a new account": the account is added and said with the note,
  // and the question with its two buttons is gone, so it is not added twice. A server of its own, which answers a no
  // to a key it does not take.
  const picky = await standIn(["llama-3.3-70b"], { key: "the-right-key" });
  try {
    await post("/api/accounts", { id: "picky", kind: "claude", label: "Picky server", base_url: `http://127.0.0.1:${picky.address().port}`,
      model: "llama-3.3-70b", wants_password: true, offer: true });
    await post("/api/tasks", { project_id: w.project.id, title: "Uses the picky one", prompt: "say hi", kind: "picky" });
    await w.open("accounts");
    await b.wait("#account-list li[data-account=picky]", 20000); await b.settle();
    await b.click("#account-list li[data-account=picky] button[aria-label^='More for']");
    await b.click("#account-edit-picky");
    await b.wait("#account-form [data-name=server-kind][data-value=pi]");
    await b.click("#account-form [data-name=server-kind][data-value=pi]");
    await b.type("#account-form input[name=password]", "kk-the-wrong-key");
    await b.click("#account-form-save");
    await b.wait("#account-in-use", 10000);
    await b.click("#account-add-instead");
    await b.wait("#account-model-note", 10000);
    const saidNote = await dialogText();
    ok(/Account added/.test(saidNote) && /did not accept/.test(saidNote) && !/no key yet/.test(saidNote)
      && !(await b.evaluate("!!document.querySelector('#account-add-instead')")),
      "an account added with a key the server refuses says the note, with no second Add and no word of a key it has not", saidNote);
    const ofIt = (await get("/api/accounts")).accounts.filter((a) => a.label.startsWith("Picky server (") && a.kind === "pi");
    ok(ofIt.length === 1, "one new account is there, not two", JSON.stringify(ofIt.map((a) => [a.id, a.kind])));
    await press("Done"); await noDialog();
  } finally { picky.closeAllConnections?.(); picky.close(); }

  }

  // ------------------------------------------------ an agent program's own account, and a server that answers little
  if (PART === "account-programs") {
  // A login a project's own agent runs (its agent.kind) is offered there without agent.kinds naming it: its switch
  // says what agent.kinds says, which is what it changes, and the row says the project runs it.
  // A copilot program on the PATH, for a project to run: one that says its version, and nothing more.
  fs.mkdirSync(`${w.base}/bin`, { recursive: true });
  fs.writeFileSync(`${w.base}/bin/copilot`, "#!/bin/sh\necho 0.0.1\n", { mode: 0o755 });
  w.env.PATH = `${w.base}/bin:${w.env.PATH}`;
  await w.restart();
  await post(`/api/projects/${w.project.id}/settings`, { key: "agent.kind", value: "copilot" });
  await w.open("accounts");
  await b.reload();
  await b.wait("#account-list li[data-account=copilot]", 20000);
  const cop = (await get("/api/accounts")).accounts.find((a) => a.id === "copilot");
  ok(cop?.offered === true && cop.in_agent_kinds === false && cop.offer_switch === true, "the API says the login is offered, but not by agent.kinds", JSON.stringify(cop && { offered: cop.offered, in: cop.in_agent_kinds, sw: cop.offer_switch }));
  const copRow = () => b.text("#account-list li[data-account=copilot]");
  ok(/A project’s own settings run it/.test(await copRow()) && await b.evaluate("document.querySelector('#account-list li[data-account=copilot] [data-offered=no] #account-offer-copilot') !== null"),
    "its row says a project's own settings run it, and its switch is off, as agent.kinds does not name it", await copRow());
  const kindsNamed = async () => ((await get("/api/settings")).settings.find((x) => x.key === "agent.kinds")?.value ?? "").split(",").map((x) => x.trim());
  await b.click("#account-offer-copilot");
  await b.until("!!document.querySelector('#account-list li[data-account=copilot] [data-offered=yes]')", "the switch to turn on", 10000).catch(() => {});
  ok((await kindsNamed()).includes("copilot") && await b.evaluate("!!document.querySelector('#account-list li[data-account=copilot] [data-offered=yes]')"),
    "turned on, agent.kinds names it and the switch stays on", JSON.stringify(await kindsNamed()));
  await b.click("#account-offer-copilot");
  await b.until("!!document.querySelector('#account-list li[data-account=copilot] [data-offered=no]')", "the switch to turn off", 10000).catch(() => {});
  ok(!(await kindsNamed()).includes("copilot") && await b.evaluate("!!document.querySelector('#account-list li[data-account=copilot] [data-offered=no]')") && !/is not offered/.test(await b.text("#toast")),
    "turned off again, agent.kinds no longer names it, the switch stays off, and nothing is refused", await b.text("#toast"));

  // Copilot CLI signed in on a machine with no keyring: `copilot login` kept the token in its own config file, which
  // starts with comment lines and holds each token as an object. The row says signed in, and not a character of the
  // token reaches the page or the API.
  const homeBefore = w.env.HOME;
  const home = `${w.base}/home`;
  fs.mkdirSync(`${home}/.copilot`, { recursive: true });
  const copilotState = (signedIn) => fs.writeFileSync(`${home}/.copilot/config.json`, [
    "// User settings belong in settings.json.",
    "// This file is managed automatically.",
    JSON.stringify(signedIn ? {
      firstLaunchAt: "2026-12-01T00:00:00.000Z",
      lastLoggedInUser: { host: "https://github.com", login: "someone" },
      loggedInUsers: [{ host: "https://github.com", kind: "githubDotCom", login: "someone" }],
      authTokens: { "https://github.com:someone": { token: "gho_PAGETESTTOKEN" }, "https://github.com": { token: "gho_PAGETESTTOKEN" } },
    } : { firstLaunchAt: "2026-12-01T00:00:00.000Z", loggedInUsers: [], authTokens: {} }, null, 2),
  ].join("\n"), { mode: 0o600 });
  copilotState(true);
  // Asked how much of its plan is used, as its own SDK asks it: the answer is led by its length, and names the account.
  const quotaSaid = JSON.stringify({ jsonrpc: "2.0", id: "workroom-plan-usage", result: { login: "someone", quotaSnapshots: {
    chat: { isUnlimitedEntitlement: true, entitlementRequests: -1, usedRequests: 0, remainingPercentage: 100 },
    premium_interactions: { isUnlimitedEntitlement: false, entitlementRequests: 300, usedRequests: 120, remainingPercentage: 60, resetDate: "2031-01-01T00:00:00Z" } } } });
  fs.writeFileSync(`${w.base}/bin/copilot`, `#!/bin/sh
case "$1" in
  --headless) [ -e '${w.base}/no-quota' ] && exit 1; read length; printf 'Content-Length: ${quotaSaid.length}\\r\\n\\r\\n%s' '${quotaSaid}'; cat >/dev/null ;;
  *) echo 0.0.1 ;;
esac
`, { mode: 0o755 });
  // Claude Code signed in too: its answer names the weekly limit twice, and one model's own limit only in its list.
  // With the settings' sign-in file `none`, as these checks start, it would not be asked.
  const loginFileBefore = w.env.WORKROOM_AGENT_LOGIN_FILE;
  delete w.env.WORKROOM_AGENT_LOGIN_FILE;
  fs.mkdirSync(`${home}/.claude`, { recursive: true });
  fs.writeFileSync(`${home}/.claude/.credentials.json`, "stand-in sign-in\n");
  w.env.HOME = home;
  await w.restart();
  await w.open("accounts");
  await b.reload();
  await b.wait("#account-list li[data-account=copilot]", 20000);
  const claudeSays = await b.text("#account-list li[data-account=claude]");
  ok(/Weekly limit, Fable\s+3% used/.test(claudeSays) && (claudeSays.match(/Weekly limit\s+85% used/g) ?? []).length === 1 && !/weekly_/.test(claudeSays),
    "Claude Code's row shows every limit it reports, one model's own too, each once and in words", claudeSays);
  fs.rmSync(`${home}/.claude/.credentials.json`);
  const copState = () => b.text("#account-list li[data-account=copilot]");
  ok(/Signed in/.test(await copState()) && !/Sign-in not known/.test(await copState()),
    "Copilot CLI signed in with its token in its own config file shows as signed in", await copState());
  ok(/Monthly allowance\s+40% used/.test(await copState()) && /Chat\s+Unlimited/.test(await copState()) && /Starts again/.test(await copState())
    && !/As of/.test(await copState()), "and shows how much of its plan is used, and when it starts again", await copState());
  // Its maker's server does not answer: the last numbers stay, and say when they are from; the next answer is new again.
  fs.writeFileSync(`${w.base}/no-quota`, "");
  await b.click("#account-check");
  await b.until("/As of/.test(document.querySelector('#account-list li[data-account=copilot]')?.innerText ?? '')", "the row to say when its numbers are from", 15000).catch(() => {});
  ok(/Monthly allowance\s+40% used/.test(await copState()) && /As of [^;]*\d[^;]*; it could not be asked since/.test(await copState()),
    "when it cannot be asked again, its last numbers stay and say when they are from", await copState());
  fs.rmSync(`${w.base}/no-quota`);
  await b.click("#account-check");
  await b.until("!/As of/.test(document.querySelector('#account-list li[data-account=copilot]')?.innerText ?? 'As of')", "the row to have new numbers", 15000).catch(() => {});
  ok(/Monthly allowance\s+40% used/.test(await copState()) && !/As of/.test(await copState()), "and once it answers they are new again", await copState());
  const copApi = (await get("/api/accounts")).accounts.find((a) => a.id === "copilot");
  ok(copApi.signed_in === "yes" && !JSON.stringify(copApi).includes("PAGETESTTOKEN") && !JSON.stringify(copApi).includes("someone")
    && !(await b.text("body")).includes("PAGETESTTOKEN"), "the API and the page carry no character of the token and not the account's name", JSON.stringify(copApi));
  // Signed out in the terminal: "Check again" asks again now, and the row says so with the command to sign in.
  copilotState(false);
  await b.click("#account-check");
  await b.until("/Not signed in/.test(document.querySelector('#account-list li[data-account=copilot]')?.innerText ?? '')", "the row to say not signed in", 15000).catch(() => {});
  ok(/Not signed in/.test(await copState()) && /copilot login/.test(await copState()), "after Check again, a signed-out Copilot CLI says so and shows how to sign in", await copState());

  // Sign in from the page: Workroom runs the program's own device-code sign-in in a terminal of its own. The stand-in
  // prints GitHub's link and a code, asks the plain-text question Copilot asks on a machine with no keyring, and
  // keeps the token in its file only on a yes, as Copilot does.
  fs.writeFileSync(`${w.base}/bin/copilot`, `#!/bin/sh
case "$1 $2" in
  "login --device-code")
    [ -t 0 ] || { echo "no terminal"; exit 1; }
    printf '\\033[1mTo authenticate\\033[0m, visit https://github.com/login/device and enter code ABCD-1234\\r\\n'
    printf 'System keychain unavailable. Store token in plaintext config file? (y/N) '
    read answer
    [ "$answer" = y ] || { echo "Not saved."; exit 1; }
    printf '%s\\n' '// managed' '{"lastLoggedInUser": {"host": "https://github.com", "login": "someone"}, "authTokens": {"https://github.com:someone": {"token": "gho_PAGETESTTOKEN"}}}' > "$HOME/.copilot/config.json"
    echo "Signed in successfully as someone." ;;
  "update ") echo "Already on the newest version, 0.0.1." ;;
  *) echo 0.0.1 ;;
esac
`, { mode: 0o755 });
  await b.until("!!document.querySelector('#account-signin-copilot')", "the Sign in here button", 10000).catch(() => {});
  await b.click("#account-signin-copilot");
  await b.wait("#program-run", 10000);
  await b.until("/\\(y\\/N\\)/.test(document.querySelector('#program-run-output')?.innerText ?? '')", "the program's question", 15000).catch(() => {});
  ok(/visit https:\/\/github.com\/login\/device and enter code ABCD-1234/.test(await b.text("#program-run-output")) && !/\[1m/.test(await b.text("#program-run-output")),
    "Sign in here runs the program's own sign-in in a terminal and shows its link and code, without terminal codes", await b.text("#program-run-output"));
  ok(await b.evaluate("document.querySelector('[data-run-link]')?.getAttribute('href') === 'https://github.com/login/device'"), "the link it printed is a link to open");
  await b.type("#program-run input[name=answer]", "y");
  await b.click("#program-run-save");
  await b.until("document.querySelector('#program-run-state')?.dataset.running === 'no'", "the sign-in to end", 15000).catch(() => {});
  ok(/Done/.test(await b.text("#program-run-state")) && /Signed in successfully/.test(await b.text("#program-run-output")),
    "the answer typed on the page reaches the program, and the run says it is done", await b.text("#program-run"));
  const againAsked = () => b.evaluate("performance.getEntriesByType('resource').map((e) => e.name.split('/api/accounts?')[1]).filter(Boolean)");
  await b.until("performance.getEntriesByType('resource').some((e) => e.name.endsWith('/api/accounts?fresh=programs'))", "the page to ask the programs again", 15000).catch(() => {});
  ok((await againAsked()).at(-1) === "fresh=programs", "when the sign-in ends, the page asks the programs again, and no model server as if a person had", JSON.stringify(await againAsked()));
  await b.click("#program-run-save"); await noDialog();
  await b.until("/Signed in/.test(document.querySelector('#account-list li[data-account=copilot]')?.innerText ?? '')", "the row to say signed in", 15000).catch(() => {});
  ok(/Signed in/.test(await copState()) && !(await b.text("body")).includes("PAGETESTTOKEN"), "after signing in on the page, the row says signed in, and no token is shown", await copState());
  const runs = (await get("/api/record?limit=50")).entries ?? (await get("/api/record?limit=50"));
  ok(JSON.stringify(runs).includes("account.program_run_end") && !JSON.stringify(runs).includes("ABCD-1234"), "the record has that the sign-in ran and ended, and not what it printed");

  // Update from the row's menu: the program's own updater runs, and says what it did.
  // The sign-in now shown to agents makes "Before you start" ask again: read and accepted, as a person does.
  if ((await get("/api/consent")).needed !== false) { await post("/api/consent", { hash: (await get("/api/consent")).hash }); await b.reload(); }
  await b.wait("#account-list li[data-account=copilot]", 20000);
  await b.evaluate("document.querySelector('#account-list li[data-account=copilot]').scrollIntoView({ block: 'center' })"); await b.settle();
  await b.tap("#account-list li[data-account=copilot] button[aria-label^='More for']");
  await b.click("#account-update-copilot");
  await b.wait("#program-run", 10000);
  await b.until("document.querySelector('#program-run-state')?.dataset.running === 'no'", "the update to end", 15000).catch(() => {});
  ok(/Already on the newest version/.test(await b.text("#program-run-output")) && /copilot update/.test(await b.text("#program-run")),
    "Update runs the program's own updater and shows what it said", await b.text("#program-run"));
  await b.click("#program-run-save"); await noDialog();
  // A program not on this machine is listed with its maker's one-line installer to run, or its maker's page.
  const missing = (await get("/api/accounts")).accounts.filter((a) => a.default && !a.found);
  for (const a of missing) {
    const sel = `#account-missing [data-missing=${a.kind}]`;
    ok(a.install_line ? await b.evaluate(`document.querySelector('${sel} #account-install-${a.kind}')?.title === ${JSON.stringify(a.install_line)}`)
      : await b.evaluate(`!!document.querySelector('${sel} a[href^="https://"]')`),
    `${a.kind_name}, not installed, offers ${a.install_line ? "its installer" : "its maker's page"}`, await b.text("#account-missing").catch(() => "none"));
  }
  w.env.HOME = homeBefore;
  w.env.WORKROOM_AGENT_LOGIN_FILE = loginFileBefore;
  await w.restart();
  await post(`/api/projects/${w.project.id}/settings`, { key: "agent.kind", unset: true });

  // What new work runs as cannot run a turn (a model server that does not answer): the Add form starts with "Use it
  // for new work" on, and says why, in the words the account's row uses. A server has no sign-in, so "not signed in"
  // is not the test of it.
  const defaultBefore = (await get("/api/settings")).settings.find((x) => x.key === "agent.default")?.file_value ?? null;
  await post("/api/accounts", { id: "dead-server", kind: "claude", label: "Dead server", base_url: "http://127.0.0.1:9", model: "m", offer: true, default: true });
  await w.open("accounts");
  await b.reload();
  await b.wait("#account-list li[data-account=dead-server] [data-new-work=yes]", 20000);
  await b.click("#account-add"); await b.wait("#account-form");
  await b.wait("#account-default", 5000);
  const useItOn = await b.evaluate("(() => { const s = document.querySelector('label[for=account-default] [role=switch]'); return s?.getAttribute('aria-checked') === 'true'; })()");
  const useItWords = await b.text("label[for=account-default]");
  ok(useItOn && /in place of Dead server, which cannot run a turn yet \((no connection|not answering)\)/.test(useItWords),
    "with new work on an account that cannot run a turn, Add starts with Use it for new work on, and says why", `${useItOn} ${useItWords}`);
  await b.key("Escape"); await noDialog();
  await post("/api/settings", defaultBefore ? { key: "agent.default", value: defaultBefore } : { key: "agent.default", unset: true });
  await post("/api/accounts/dead-server/remove");
  await b.reload();
  await b.wait("#account-list li[data-account=claude]", 20000);

  // An account added here is what new work runs as, since no other can run a turn; such a one is not removed.
  const forget = async (id) => { await post("/api/settings", { key: "agent.default", unset: true }); await post(`/api/accounts/${id}/remove`); };

  // A model the server does not list: said when the account is added, with the models the server offers, and on
  // its row. The account is kept as typed.
  const models = http.createServer((req, res) => {
    res.writeHead(req.url === "/v1/models" ? 200 : 404, { "content-type": "application/json" });
    res.end(JSON.stringify(req.url === "/v1/models" ? { object: "list", data: [{ id: "qwen3-coder" }] } : {}));
  });
  await new Promise((r) => models.listen(0, "127.0.0.1", r));
  await b.click("#account-add");
  await b.wait("#account-form");
  await b.click("[data-way=server]");
  await b.type("#account-form input[name=label]", "Qwen typo");
  await b.type("#account-form input[name=base_url]", `http://127.0.0.1:${models.address().port}`);
  await b.type("#account-form input[name=model]", "qwen-4");
  await b.click("#account-form-save");
  await b.until("!!document.querySelector('#account-model-note')", "the note on the model");
  ok(/does not list qwen-4; it offers qwen3-coder/.test(await b.text("#account-model-note")) && /Account added/.test(await dialogText()),
    "an account whose model its server does not list is added with a note naming the models the server offers", await dialogText());
  await press("Done"); await noDialog();
  await b.until("/Model not listed/.test(document.querySelector('#account-list li[data-account=qwen-typo]')?.innerText ?? '')", "the row to say the model is not listed");
  ok(/it offers qwen3-coder/.test(await b.text("#account-list li[data-account=qwen-typo]")), "its row says the server does not list its model, and what it offers", await b.text("#account-list li[data-account=qwen-typo]"));
  await forget("qwen-typo");
  models.close();

  // A server that answers one agent at a time (llama.cpp's --parallel 1) says so on its row, with the most tokens
  // one conversation may have; an account that says its model takes more than that room is told to make it smaller.
  const slots = http.createServer((req, res) => {
    const body = req.url === "/v1/models" ? { object: "list", data: [{ id: "qwen-4" }] }
      : req.url.startsWith("/props") ? { total_slots: 1, default_generation_settings: { n_ctx: 32768 } } : null;
    res.writeHead(body ? 200 : 404, { "content-type": "application/json" });
    res.end(JSON.stringify(body ?? {}));
  });
  await new Promise((r) => slots.listen(0, "127.0.0.1", r));
  await b.click("#account-add");
  await b.wait("#account-form");
  await b.click("[data-way=server]");
  await b.type("#account-form input[name=label]", "One at a time");
  await b.type("#account-form input[name=base_url]", `http://127.0.0.1:${slots.address().port}`);
  await b.type("#account-form input[name=model]", "qwen-4");
  await b.click("#account-form-save");
  await b.until("/Account added/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the account to be added");
  await press("Done"); await noDialog();
  const oneRow = "#account-list li[data-account=one-at-a-time]";
  await b.until(`/one agent at a time/.test(document.querySelector('${oneRow}')?.innerText ?? '')`, "the row to say how many it answers at once");
  ok(/Answers one agent at a time: other agents and helpers on it wait their turn\. The server takes up to 32,768 tokens in one conversation\./.test(await b.text(oneRow)),
    "a model server's row says it answers one agent at a time, and how long a conversation it takes", await b.text(oneRow));
  await post("/api/accounts/one-at-a-time", { context_tokens: 131072 });
  await b.reload();
  await b.until(`/the server takes 32,768 at most/.test(document.querySelector('${oneRow}')?.innerText ?? '')`, "the row to say the context size is too large");
  ok(/lets a conversation have 131,072 tokens, but the server takes 32,768 at most: set its context size to 32,768/.test(await b.text(oneRow)),
    "an account whose context size is more than the server takes is told to make it smaller", await b.text(oneRow));
  await forget("one-at-a-time");
  slots.close();

  // One that answers four at once, all from one pool (llama.cpp's --kv-unified), under an account that keeps
  // its conversations shorter: the row says what each of the two sizes is, and not that each agent has the whole pool for
  // itself. Its address is the near end of a tunnel, so the person says which computer the model runs on.
  const pool = http.createServer((req, res) => {
    const body = req.url === "/v1/models" ? { object: "list", data: [{ id: "qwen-4" }] }
      : req.url.startsWith("/props") ? { total_slots: 4, default_generation_settings: { n_ctx: 262144 } } : null;
    res.writeHead(body ? 200 : 404, { "content-type": "application/json" });
    res.end(JSON.stringify(body ?? {}));
  });
  await new Promise((r) => pool.listen(0, "127.0.0.1", r));
  const poolAt = `http://127.0.0.1:${pool.address().port}`;
  await post("/api/accounts", { id: "one-pool", kind: "claude", label: "One pool", base_url: poolAt, model: "qwen-4", context_tokens: 131072 });
  await b.reload();
  const poolRow = "#account-list li[data-account=one-pool]";
  await b.until(`/up to 262,144/.test(document.querySelector('${poolRow}')?.innerText ?? '')`, "the row to say what the server takes");
  const sizes = await b.text(poolRow);
  ok(/Answers up to 4 agents at once; more wait their turn\. The server takes up to 262,144 tokens in one conversation; agents at work together may share that room\. Agents of this account keep to 131,072\./.test(sizes)
    && /qwen-4 · up to 131,072 tokens/.test(sizes) && !/[Ee]ach agent gets/.test(sizes),
    "a row with two sizes says which is the server's and which the account's agents keep to", sizes);
  await b.click(`${poolRow} button[aria-haspopup=menu]`);
  await b.click("#account-edit-one-pool");
  await b.type("#account-form input[name=runs_on]", "Workstation");
  await b.click("#account-form-save");
  await b.until(`(document.querySelector('${poolRow}')?.innerText ?? '').includes('On Workstation, through http')`, "the row to say the computer");
  const placed = (await get("/api/accounts")).accounts.find((a) => a.id === "one-pool");
  ok(placed.runs_on === "Workstation" && placed.base_url === poolAt && (await b.text(poolRow)).includes(`On Workstation, through ${poolAt}`),
    "an account can say which computer its model runs on, and its row says it before the address", await b.text(poolRow));
  await forget("one-pool");
  pool.close();

  // vLLM has no /props: it says the room in its list of models, and nothing of how many agents it answers at once.
  const vllm = http.createServer((req, res) => {
    const list = req.url === "/v1/models";
    res.writeHead(list ? 200 : 404, { "content-type": "application/json" });
    res.end(JSON.stringify(list ? { object: "list", data: [{ id: "qwen-4", owned_by: "vllm", max_model_len: 40960 }] } : {}));
  });
  await new Promise((r) => vllm.listen(0, "127.0.0.1", r));
  await post("/api/accounts", { id: "in-its-list", kind: "claude", label: "In its list", base_url: `http://127.0.0.1:${vllm.address().port}`, model: "qwen-4" });
  await b.reload();
  const listRow = "#account-list li[data-account=in-its-list]";
  await b.until(`/up to 40,960/.test(document.querySelector('${listRow}')?.innerText ?? '')`, "the row to say the room");
  ok(/The server takes up to 40,960 tokens in one conversation; agents at work together may share that room\./.test(await b.text(listRow)) && !/Answers/.test(await b.text(listRow)),
    "the row of a server that says only the room says that alone", await b.text(listRow));
  await post("/api/accounts/in-its-list", { context_tokens: 131072 });
  await b.reload();
  await b.until(`/the server takes 40,960 at most/.test(document.querySelector('${listRow}')?.innerText ?? '')`, "the row to say the context size is too large");
  ok(/set its context size to 40,960/.test(await b.text(listRow)), "it warns of a larger context size there too", await b.text(listRow));
  await forget("in-its-list");
  vllm.close();
  }

  // ---------------------------------------------------------------------------------------------- usage
  if (PART === "usage-tools") {
  await post("/api/accounts", { id: "llama-on-this-machine", kind: "claude", label: "Llama on this machine", base_url: "http://127.0.0.1:8011", model: "llama-3.3-70b", offer: true });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  // The one turn there is: the account's usage limit cuts it.
  const cut = await post("/api/tasks", { project_id: w.project.id, title: "Cut by the limit", prompt: "limit 3600" });
  await post(`/api/tasks/${cut.id}/start`);
  await waitFor(async () => (await get("/api/accounts")).accounts.some((a) => a.resting_until), "the limit to cut the turn");
  await b.reload();
  await w.open("usage");
  ok((await b.text("#view-usage")).startsWith("Usage and budgets"), "the Usage page opens with its title");
  // The turn cut by the limit above is the one turn metered, and its program reported nothing above 0: the days say
  // that a turn ran, not that there is no usage yet.
  // From 2020-01-01: without a `since` the server counts from the first of this month, and a turn made the day before
  // would be out of the answer while the page's own days still hold it.
  const metered = (await get("/api/usage?by=day&since=2020-01-01")).usage;
  await b.until("/No usage yet|with nothing to draw/.test(document.querySelector('#view-usage').innerText)", "the days' empty state");
  ok(metered.length === 1 && metered[0].turns === 1 && /1 turn ran in these days/.test(await b.text("#view-usage")) && !/No usage yet/.test(await b.text("#view-usage")),
    "with a turn that reported nothing to draw, the page says the turn ran, not that there is no usage", `${JSON.stringify(metered)} ${await b.text("#view-usage")}`);
  // The days are the browser's own calendar, on the page and in what the server counts: in a zone 14 hours ahead of
  // UTC and in one 11 hours behind (one of which is on another date than UTC at any hour), the turn is on the
  // day it ran by the browser's calendar.
  await post("/api/consent", { hash: (await get("/api/consent")).hash }); // the accounts added above changed it
  const ran = (await get(`/api/tasks/${cut.id}`)).turns[0].started_ts; // its own day, though midnight may have passed there since
  for (const zone of ["Pacific/Kiritimati", "Pacific/Pago_Pago"]) {
    await b.timezone(zone); await b.reload(); await w.open("usage");
    await b.tapWords("#usage-breakdown button", "Group"); // a chip, named by the words on it
    await b.until("[...document.querySelectorAll('[data-slot=command-item]')].some((e) => e.innerText.trim() === 'By day')", "By day in the menu");
    await b.evaluate("[...document.querySelectorAll('[data-slot=command-item]')].find((e) => e.innerText.trim() === 'By day').click()");
    const today = await b.evaluate(`(() => { const d = new Date(${ran} * 1000); return [d.getFullYear(), String(d.getMonth() + 1).padStart(2, '0'), String(d.getDate()).padStart(2, '0')].join('-'); })()`);
    await b.until(`document.querySelector('#usage-breakdown').innerText.includes('${today}')`, "the turn's day").catch(() => {});
    ok((await b.text("#usage-breakdown")).includes(today), `in ${zone}, the turn is counted on the browser's own day`, `${today}: ${await b.text("#usage-breakdown")}`);
  }
  await b.timezone(); await b.reload(); await w.open("usage");
  // By model is by the model of each turn's last answer, and says so: a turn is not split between models.
  await b.tapWords("#usage-breakdown button", "Group"); // a chip, named by the words on it
  await b.until("[...document.querySelectorAll('[data-slot=command-item]')].some((e) => e.innerText.split('\\n')[0].trim() === 'By last model')", "By last model in the menu");
  await b.evaluate("[...document.querySelectorAll('[data-slot=command-item]')].find((e) => e.innerText.split('\\n')[0].trim() === 'By last model').click()");
  await b.until("/Last model/.test(document.querySelector('#usage-breakdown').innerText)", "the grouping by last model").catch(() => {});
  ok(/Last model/.test(await b.text("#usage-breakdown")) && /model of its last answer/.test(await b.text("#usage-breakdown")),
    "the grouping by model is named the last model, and says a turn is not split", await b.text("#usage-breakdown"));
  await b.click("#budget-add"); await b.wait("#budget-form");
  await b.click("[data-name=scope][data-value=org]");
  await b.click("[data-name=measure][data-value=turns]");
  await b.click("[data-name=period][data-value=day]");
  await b.type("#budget-form input[name=limit]", "abc");
  await b.click("#budget-form-save");
  await b.until("/limit is a number/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the budget refusal");
  ok(/limit is a number/.test(await dialogText()), "a limit that is no number is refused in the server's words");
  await b.type("#budget-form input[name=limit]", "25");
  await b.click("#budget-form-save"); await noDialog();
  const bud = (await get("/api/budgets")).budgets.find((x) => x.id === "default-day");
  ok(bud && bud.scope === "org:default" && bud.measure === "turns" && bud.limit === 25 && bud.period === "day", "a budget added through the page is in GET /api/budgets", JSON.stringify(bud));
  await b.wait("#budget-list li[data-budget=default-day]");
  ok(/Within limit/.test(await b.text("#budget-list li[data-budget=default-day]")), "the budget is listed with its meter and state");
  // An account on a model server of one's own reports no cost: choosing it moves the form off dollars, and dollars
  // chosen again says why they cannot count it; the server refuses such a budget in the same words.
  await b.click("#budget-add"); await b.wait("#budget-form");
  await b.click("#budget-form button[aria-label^='Account:']");
  await choose("Llama on this machine");
  await b.until("document.querySelector('[data-name=measure][data-value=turns]')?.getAttribute('aria-checked') === 'true'", "the measure to move to turns");
  ok(!(await b.evaluate("!!document.querySelector('#budget-cannot')")), "for a model-server account the form starts on turns, which always count");
  await b.click("[data-name=measure][data-value=usd]");
  await b.wait("#budget-cannot");
  ok(/cannot be counted in dollars/.test(await b.text("#budget-cannot")) && /model server of your own/.test(await b.text("#budget-cannot")),
    "choosing dollars for it says they cannot count it, and why", await b.text("#budget-cannot"));
  await b.type("#budget-form input[name=limit]", "5");
  await b.click("#budget-form-save");
  await b.until("/could never count a turn/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the server's refusal");
  ok(!(await get("/api/budgets")).budgets.some((x) => x.scope.startsWith("account:llama")), "a dollar budget for it is refused and not saved");
  await press("Cancel"); await noDialog();
  // Allow more turns on a budget of each item: an item must be chosen, and nothing is sent until it is.
  await budgetMenu("each-item");
  await b.until(`!!${ALLOW_ITEM}`, "Allow more turns in the menu");
  await b.evaluate(`${ALLOW_ITEM}.click()`); await b.wait("#allow-form", 5000);
  ok((await dialogText()).includes("Then run the item's step again. Send your message again only if it is back in the box."), "it says how the item goes on then, and does not ask for words that are kept", await dialogText());
  await b.click("#allow-form-save");
  const left = async () => (await get("/api/budgets")).budgets.find((x) => x.id === "each-item").items?.[0]?.allowed_turns_left;
  ok(/Choose the item to let past it/.test(await dialogText()) && (await left()) === 0, "Allow on a budget of each item asks which item first, and allows nothing", await dialogText());
  await b.click("#allow-form button[aria-label^='Item:']");
  await b.until(`[...document.querySelectorAll('[data-slot=command-item]')].some((e) => e.innerText.includes('Item #${cut.id}'))`, "the item in the menu");
  await b.evaluate(`[...document.querySelectorAll('[data-slot=command-item]')].find((e) => e.innerText.includes('Item #${cut.id}')).click()`); await b.settle();
  await b.click("#allow-form-save"); await noDialog();
  ok((await left()) === 3, "with the item chosen, its turns are allowed", String(await left()));

  // ---------------------------------------------------------------------------------------------- tools
  await w.open("tools");
  ok((await b.text("#view-tools")).startsWith("Tools"), "the Tools page opens with its title");
  await b.click("#tool-add"); await b.wait("#tool-form");
  await b.type("#tool-form input[name=name]", "Our documents");
  await b.click("#tool-form [data-value=stdio]");
  await b.type("#tool-form input[name=command]", "/bin/cat");
  await b.click("#tool-more");
  await b.type("#tool-form input[name=id]", "docs");
  await b.type("#tool-form textarea[name=args]", "--root\n/srv/docs");
  await b.type("#tool-form textarea[name=env]", "DOCS_LANG=en");
  await b.click("#tool-form-save");
  // The form itself names “Before you start” too: wait for the note that comes after saving, not for those words.
  await b.until("/asks you again/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the note that Before you start asks again").catch(() => {});
  ok(/asks you again/.test(await dialogText()), "saving a tool says that “Before you start” asks again", await dialogText());
  const savedButtons = await b.evaluate("[...document.querySelectorAll('[data-slot=dialog-content] form button')].map((x) => x.innerText.trim()).filter(Boolean)");
  ok(!savedButtons.includes("Cancel") && savedButtons.includes("Later") && savedButtons.includes("Read it now"), "the tool saved offers Read it now or Later, not Cancel", JSON.stringify(savedButtons));
  await press("Later"); await noDialog();
  const tool = (await get("/api/mcp")).tools.find((t) => t.id === "docs");
  ok(tool?.command === "/bin/cat" && tool.args.join(" ") === "--root /srv/docs" && tool.env.DOCS_LANG === "en", "a tool added through the page is in GET /api/mcp", JSON.stringify(tool));
  await b.wait("#tool-list li[data-tool=docs]");
  await b.evaluate("document.querySelector('#tool-list li[data-tool=docs]').scrollIntoView({ block: 'center' })"); await b.settle();
  await b.tap("#tool-list li[data-tool=docs] button[aria-label^='More for']");
  await b.click("#tool-remove-docs");
  await b.wait("[data-slot=alert-dialog-content]");
  await answer("Remove tool");
  await b.until("!document.querySelector('#tool-list li[data-tool=docs]')", "the removed tool to go");
  ok(!(await get("/api/mcp")).tools.some((t) => t.id === "docs"), "a tool removed through the page is gone from the API");

  // An edit sends only what changed: a tool whose last argument is empty and whose variable has spaces keeps both
  // when only its program is changed; arguments typed on the page are kept as written, empty lines included.
  await post("/api/mcp", { id: "padded", command: "/bin/cat", args: ["--prefix", ""], env: { PAD: " two words " } });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  await b.reload(); await w.open("tools");
  await b.wait("#tool-list li[data-tool=padded]", 10000);
  const editPadded = async () => {
    await b.evaluate("document.querySelector('#tool-list li[data-tool=padded]').scrollIntoView({ block: 'center' })"); await b.settle();
    await b.tap("#tool-list li[data-tool=padded] button[aria-label^='More for']");
    await b.click("#tool-edit-padded"); await b.wait("#tool-form");
  };
  await editPadded();
  await b.type("#tool-form input[name=command]", "/bin/ls");
  await b.click("#tool-form-save");
  await b.until("/Before you start/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '') || !document.querySelector('[data-slot=dialog-content]')", "the tool to be saved");
  if (await b.evaluate("!!document.querySelector('[data-slot=dialog-content]')")) { await press("Later"); await noDialog(); }
  let padded = (await get("/api/mcp")).tools.find((t) => t.id === "padded");
  ok(padded?.command === "/bin/ls" && JSON.stringify(padded.args) === '["--prefix",""]' && padded.env.PAD === " two words ",
    "changing a tool's program on the page keeps its arguments and variables as they were", JSON.stringify(padded));
  await editPadded();
  await b.type("#tool-form textarea[name=args]", "--a\n\n --b");
  await b.click("#tool-form-save");
  await b.until("/Before you start/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '') || !document.querySelector('[data-slot=dialog-content]')", "the tool to be saved");
  if (await b.evaluate("!!document.querySelector('[data-slot=dialog-content]')")) { await press("Later"); await noDialog(); }
  padded = (await get("/api/mcp")).tools.find((t) => t.id === "padded");
  ok(JSON.stringify(padded?.args) === '["--a",""," --b"]' && padded.command === "/bin/ls", "arguments typed on the page are kept as written", JSON.stringify(padded));
  await post("/api/mcp/padded/remove");
  }

  // ---------------------------------------------------------------------------------------------- a phone
  await b.viewport(390, 844);
  if (PART === "") {
    // The page's answers come late here: a form asked for before them opens with the choices it has when it is not.
    const starts = () => b.evaluate("[...document.querySelectorAll('#account-form [aria-checked]')].map((x) => `${x.innerText.trim().split('\\n')[0]}:${x.getAttribute('aria-checked')}`).join(' ')");
    await w.open("accounts"); await b.wait("#account-list li");
    await b.click("#account-add"); await b.wait("#account-form");
    const usual = await starts();
    await press("Cancel"); await noDialog();
    await w.open("overview"); await b.reload();
    await b.evaluate(`(() => {
      const real = window.fetch;
      window.late = new Promise((go) => { window.letGo = go; });
      window.fetch = async (...a) => { const r = await real(...a); if (/\\/api\\/(accounts|agent-programs)/.test(String(a[0]?.url ?? a[0]))) await window.late; return r; };
      location.hash = "#accounts";
    })()`);
    await b.click("#account-add");
    await b.until("/Opening/.test(document.querySelector('#account-add').innerText)", "the button to say that it opens");
    ok(!(await b.evaluate("!!document.querySelector('#account-form')")), "a form asked for before the page knows the accounts waits for them");
    await b.evaluate("window.letGo()");
    await b.wait("#account-form", 10000);
    ok(usual.includes("true") && (await starts()) === usual, "and then starts with the same choices as later", `${await starts()} | ${usual}`);
    await w.shot("account-add-phone.png");
    await press("Cancel"); await noDialog();
  }
  for (const view of { "": ["accounts"], "usage-tools": ["usage", "tools"] }[PART] ?? []) {
    await w.open(view);
    const over = await b.evaluate(`Math.max(document.documentElement.scrollWidth - document.documentElement.clientWidth, document.querySelector('#view-${view}').scrollWidth - document.querySelector('#view-${view}').clientWidth)`);
    ok(over <= 0, `on a phone, the ${view} page is not wider than the screen`, `${over}px too wide`);
    await w.shot(`${view}-phone.png`);
  }
  await b.viewport();
} catch (e) { await w.done(e); }
await w.done();
