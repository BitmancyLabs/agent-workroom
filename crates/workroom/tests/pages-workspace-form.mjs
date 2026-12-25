// seconds: 40
// fits: crates/workroom/web-app/src/components/app/limits-field.tsx crates/workroom/web-app/src/pages/org-workspaces.tsx crates/workroom/web-app/src/pages/Orgs.tsx crates/workroom/web-app/src/views/settings/controls.tsx crates/workroom/web-app/src/lib/workspaces.ts crates/workroom/web-app/src/lib/levels.ts
// Someone who runs marketing writes its house style and "ask before every command" where the workspace got its name, with
// the keyboard alone. Whoever owns the organization says of one rule that it is the same for everyone: the workspace's form
// and a project's settings then show it as set, and offer to take out a word of their own.
//   node pages-workspace-form.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-workspace-form");
const { b, ok, get, post, fits, pick, press } = w;
const org = async () => (await get("/api/orgs")).orgs[0];
const mine = async () => (await org()).workspaces.find((x) => x.id === "marketing");
const has = (css) => b.evaluate(`!!document.querySelector(${JSON.stringify(css)})`);
const count = (css) => b.evaluate(`document.querySelectorAll(${JSON.stringify(css)}).length`);
const orgForm = async () => { await b.click("[data-org=default] .org-edit"); await b.wait("#org-limits", 5000); await b.settle(); };
const form = async () => { await b.click("[data-workspace=marketing] .workspace-edit"); await b.wait("#workspace-limits", 5000); await b.settle(); };
const limit = (key) => `#workspace-limits [data-limit="${key}"]`;
const project = `/api/projects/${w.project.id}/settings`;
const openSettings = async () => {
  await w.open("tasks"); await b.reload(); await b.click(`#project-table tr[data-project="${w.project.id}"] .project-settings-open`, 10000);
  await b.wait("#ps-levels-list", 10000); await b.settle();
};
// Presses Tab until the focus is on what `css` names, as a person with no mouse does.
const tabTo = async (css) => {
  for (let i = 0; i < 80; i++) {
    if (await b.evaluate(`!!document.activeElement?.matches(${JSON.stringify(css)})`)) return;
    await b.key("Tab");
  }
  throw new Error(`Tab does not lead to ${css}`);
};
// In the open menu, arrows down to the item with these words, and Enter.
const choose = async (words) => {
  await b.wait("[data-slot=popover-content] [data-slot=command-item]", 5000);
  for (let i = 0; i < 10; i++) {
    const at = await b.evaluate("document.querySelector('[data-slot=command-item][data-selected=true]')?.innerText.split('\\n')[0].trim() ?? ''");
    if (at === words) { await b.key("Enter"); await b.gone("[data-slot=popover-content]", 5000); return; }
    await b.key("ArrowDown");
  }
  throw new Error(`the menu has no ${words}`);
};
const type = (text) => b.send("Input.insertText", { text });

try {
  await post(project, { key: "rules.commands", value: "allow" });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  const yes = (await get("/api/consent")).hash;
  await post("/api/orgs/default/workspaces", { name: "Marketing" });
  await post(project, { key: "workspace", value: "marketing" });

  // The workspace's form, from its pencil to Save, with no mouse.
  await w.open("orgs"); await b.reload(); await b.wait("[data-workspace=marketing] .workspace-edit", 10000); await b.settle();
  await b.evaluate("document.querySelector('[data-workspace=marketing] .workspace-edit').focus()");
  await b.key("Enter"); await b.wait("#workspace-limits", 5000); await b.settle();
  ok(/Not set: projects decide/.test(await b.text(limit("rules.commands"))) && await count("#workspace-limits [data-limit]") === 6 && !(await has(limit("sandbox.off"))),
    "a limit that is not set says that projects decide", await b.text("#workspace-limits"));
  const reach = [await b.text(limit("messages.reach")), await b.text(limit("sessions.reach"))];
  ok(reach.every((said) => said.includes("Not set: as in Settings")), "but of reaching other tasks, which no project sets, that it is as in Settings", reach.join(" / "));
  await tabTo("#workspace-notes"); await type("Write as the house style says.");
  await tabTo(`${limit("rules.commands")} button`); await b.key("Enter"); await choose("At most: Ask");
  ok(await b.evaluate(`!!document.activeElement?.closest(${JSON.stringify(limit("rules.commands"))})`), "after a choice the keyboard is where it was");
  await tabTo("#workspace-form-save"); await b.key("Enter"); await b.gone("#workspace-form", 5000);
  const saved = await waitFor(async () => { const it = await mine(); return it.limits["rules.commands"] ? it : null; }, "the limit to be saved", 10000);
  ok(saved.limits["rules.commands"] === "ask" && saved.notes === "Write as the house style says." && saved.name === "Marketing", "the notes and the limit are written with the keyboard alone", JSON.stringify(saved));
  ok((await get("/api/consent")).hash === yes, "\"Before you start\" says nothing new");

  // Two windows on one workspace: this one saves its line, and keeps the notes the other saved meanwhile.
  await form();
  await post("/api/orgs/default/workspaces/marketing", { notes: "Saved by the other window.", limits: { "messages.reach": "off" } });
  await b.type("#workspace-about", "Campaigns"); await b.click("#workspace-form-save"); await b.gone("#workspace-form", 5000);
  const both = await mine();
  ok(both.about === "Campaigns" && both.notes === "Saved by the other window." && both.limits["messages.reach"] === "off", "a save keeps what another window saved meanwhile", JSON.stringify(both));

  // The organization's form: the choice is there only once a limit is set.
  await orgForm();
  ok(await count("#org-limits [data-slot=segment]") === 0, "with no limit set, the organization's form asks nothing new");
  await pick("#org-limit-sandbox-off", "At most: Never");
  ok(await count("#org-limits [data-slot=segment]") === 0, "nor of working without a sandbox, which is the whole computer's");
  await pick("#org-limit-sandbox-off", "No limit");
  await b.evaluate("document.querySelector('#org-limit-rules-commands button').focus()"); await b.key("Enter"); await choose("At most: Ask");
  await b.key("Tab"); await b.key("Tab"); await b.key("Enter");
  ok(await b.evaluate("document.querySelector('[data-name=\"org-only-rules.commands\"][data-value=same]').getAttribute('aria-checked')") === "true", "the keyboard goes from a limit to who may change it");
  await tabTo("#org-save"); await b.key("Enter"); await b.gone("#org-form", 5000);
  const held = await waitFor(async () => { const o = await org(); return o.only ? o : null; }, "the choice to be saved", 10000);
  ok(held.only.join() === "rules.commands" && held.limits["rules.commands"] === "ask", "and one rule is the same for everyone", JSON.stringify(held.only));
  await b.until("/the same for everyone/.test(document.querySelector('[data-org=default] .org-limits')?.innerText ?? '')", "the card to say so", 10000);

  // Beside another limit that each part may still make stricter.
  await post("/api/orgs/default", { limits: { "rules.edits": "ask" } });
  await post("/api/orgs/default", { only: { "rules.commands": false } });
  await post("/api/orgs/default/workspaces/marketing", { limits: { "rules.commands": "deny" } });
  await post(project, { key: "rules.commands", value: "deny" });
  await post("/api/orgs/default", { only: { "rules.commands": true } });
  await b.reload(); await b.wait("[data-workspace=marketing] .workspace-edit", 10000); await b.settle(); await form();
  const commands = await b.text(limit("rules.commands"));
  ok(/Default sets this for everyone: at most Ask/.test(commands) && /a word of its own, Deny\. It is stricter, so it still holds/.test(commands) && !(await has(`${limit("rules.commands")} [aria-haspopup]`)),
    "a rule that is the same for everyone is no choice in the workspace's form, and its stricter word is said to hold", commands);
  ok(/Default holds this to at most Ask/.test(await b.text(limit("rules.edits"))) && /Not set: at most Ask/.test(await b.text(limit("rules.edits"))), "another says what the organization holds it to, also where it is not set", await b.text(limit("rules.edits")));
  await b.click(`${limit("rules.edits")} button`); await b.wait("[data-slot=command-item]", 5000);
  const offered = await b.evaluate("[...document.querySelectorAll('[data-slot=command-item]')].map((e) => e.innerText.split('\\n')[0].trim()).join('|')");
  ok(offered === "Not set: at most Ask|At most: Ask|At most: Deny", "and it offers nothing looser", offered);
  await b.key("Escape"); await b.gone("[data-slot=popover-content]", 5000);
  ok(!/\.md|\borg\.|rules\.|secret|private|protect/i.test(await b.text("#workspace-form")), "the form has no file name, no key, and promises no secrecy", await b.text("#workspace-form"));

  // Both forms at every width, light and dark.
  await b.click("#workspace-form [data-slot=dialog-footer] button"); await b.gone("#workspace-form", 5000);
  for (const theme of ["light", "dark"]) {
    await b.evaluate(`localStorage.setItem('workroom.theme', '${theme}')`);
    await b.reload(); await b.wait("[data-workspace=marketing] .workspace-edit", 10000);
    for (const [width, height] of [[390, 844], [834, 1112], [1280, 900]]) {
      await b.viewport(width, height, width < 1280);
      for (const [name, open, css] of [["workspace", form, "#workspace-limits"], ["org", orgForm, "#org-limits"]]) {
        await open(); await b.evaluate(`document.querySelector(${JSON.stringify(css)}).scrollIntoView({ block: 'start' })`); await b.settle();
        const out = await b.evaluate(`(() => { const d = document.querySelector('[data-slot=dialog-content]').getBoundingClientRect();
          return [...document.querySelectorAll('#workspace-limits *, #org-limits *')].filter((e) => { const r = e.getBoundingClientRect(); return r.right > d.right + 1 || r.left < d.left - 1; }).map((e) => e.className).join(' / '); })()`);
        ok(await fits() && out === "", `the ${name} form fits at ${width}, ${theme}`, out);
        await w.shot(`${name}-form-${width}-${theme}.png`);
        await b.key("Escape"); await b.gone("[data-slot=dialog-content]", 5000);
      }
    }
  }
  await b.viewport();

  // Taken out, by a press and Save; the same button puts it back before that.
  await form(); await b.click(".limit-take-out"); await b.settle();
  ok(/is taken out when you save/.test(await b.text(limit("rules.commands"))) && await b.text(".limit-take-out") === "Keep it", "Take it out waits for Save, and can be undone until then", await b.text(limit("rules.commands")));
  await b.click("#workspace-form-save"); await b.gone("#workspace-form", 5000);
  ok(!(await mine()).limits["rules.commands"], "then the workspace's own word is gone");

  // The same rule in a project's settings.
  const ROW = '#project-settings .setting[data-key="rules.commands"]';
  await openSettings();
  const row = await b.text(ROW);
  ok(/Default sets this for everyone: at most Ask/.test(row) && /a word of its own, Deny\. It is stricter/.test(row) && !(await has(`${ROW} button[data-value]`)), "a project's settings show it as set by the organization", row);
  await b.evaluate(`document.querySelector(${JSON.stringify(ROW)}).scrollIntoView({ block: 'center' })`); await w.shot("project-same-for-everyone.png");
  await press("Take it out", `${ROW} button`);
  await waitFor(async () => (await get(project)).settings.find((r) => r.key === "rules.commands").value === null, "the project's word to go", 10000);
  await b.until(`!/word of its own/.test(document.querySelector(${JSON.stringify(ROW)}).innerText)`, "the row to follow", 10000);
  ok(!(await has(`${ROW} button`)), "and a word of the project's own is taken out there", await b.text(ROW));

  // The workspace's level opens its form.
  await post("/api/orgs/default/workspaces/marketing", { limits: { "rules.edits": "deny" } });
  await openSettings();
  const EDITS = "#ps-levels-list [data-level-key='rules.edits']";
  await b.click(`${EDITS} [data-levels-toggle]`); await b.wait(`${EDITS} button[data-level=workspace]`, 5000);
  ok(!/\.md/.test(await b.text("#ps-levels")), "where the settings come from names no file", await b.text(EDITS));
  await b.click(`${EDITS} button[data-level=workspace]`); await b.wait("#workspace-form", 10000); await b.settle();
  ok(await b.evaluate("document.querySelector('#workspace-name').value") === "Marketing" && /At most: Deny/.test(await b.text(limit("rules.edits"))) && await b.evaluate("location.hash") === "#orgs",
    "the workspace's level leads to its form, with what is saved now", await b.text(limit("rules.edits")));
  await b.key("Escape"); await b.gone("#workspace-form", 5000);

  // A workspace that is a link: it is said that it cannot be used, and a project is not put in it.
  fs.symlinkSync(`${w.base}/workspaces/marketing`, `${w.base}/workspaces/lent`);
  await b.reload(); await b.wait("[data-workspace=lent] .workspace-problem", 10000);
  ok(/Cannot be used: it is a link to somewhere else/.test(await b.text("[data-workspace=lent]")) && !(await has("[data-workspace=lent] .workspace-edit")), "the list says that a linked workspace cannot be used, and why", await b.text("[data-workspace=lent]"));
  await openSettings(); await b.click("#ps-workspace-pick button"); await b.wait("[data-slot=command-item]", 5000);
  const lent = await b.text("[data-slot=popover-content]");
  ok(/lent \(cannot be used\)\s+it is a link to somewhere else/.test(lent), "so does the choice in a project's settings", lent);
  await b.key("Escape"); await b.gone("[data-slot=popover-content]", 5000);
  await pick("#ps-workspace-pick", "lent (cannot be used)"); await b.wait("#ps-workspace [role=alert]", 10000);
  ok(/is a link/.test(await b.text("#ps-workspace [role=alert]")) && (await get(project)).workspace === "marketing", "and picking it is refused with the reason", await b.text("#ps-workspace [role=alert]"));
} catch (e) { await w.done(e); }
await w.done();
