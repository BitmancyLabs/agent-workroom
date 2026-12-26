// seconds: 30
// fits: crates/workroom/web-app/src/components/app/change-there.tsx crates/workroom/web-app/src/components/app/workspace-choice.tsx
// Marketing looked at on Agents and Workflows, what new tasks get in a project's settings, a schedule that makes nothing and
// a refused move, at four widths, light and dark: each shows what it says at every one, and nothing runs off the side.
//   node pages-workspace-look-widths.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom } from "./kitpage.mjs";

const w = await startWorkroom("pages-workspace-look-widths");
const { b, ok, post, pick, fits } = w;
const q = JSON.stringify;
const go = async (hash, css) => { await b.goto(`${w.url}#${hash}`); await b.reload(); await b.wait(css, 20000); await b.settle(); };
const org = "/api/orgs/default", id = w.project.id;
const row = `[data-project="${id}"]`;

// Each place: how it is opened, and what it must show at every width.
const places = {
  agents: [() => go("agents?workspace=marketing", "#ag-left-out"), "#ag-left-out"],
  workflows: [() => go("workflows?workspace=marketing", "#wf-left-out"), "#wf-left-out"],
  settings: [async () => { await go(`project/${id}`, "#pp-settings"); await b.click("#pp-settings"); await b.wait("#project-settings:not([hidden]) #ps-gets", 10000); }, "#ps-gets"],
  schedule: [() => go("triggers", "[data-mend=project]"), "[data-mend=project]"],
  move: [async () => { await go("orgs", `${row} .project-workspace button`); await pick(`${row} .project-workspace`, "No workspace"); await b.wait(`${row} [data-change]`, 10000); }, `${row} .project-refused`],
};
// The element is found first and the look at it takes no value, so that no text of ours is part of a function.
const past = async (css) => {
  await b.evaluate(`void (window.shown = document.querySelector(${q(css)}))`);
  return b.evaluate(`(() => { const box = window.shown.closest('[role=dialog], [id^=view-]') ?? document.body;
  return [box, ...box.querySelectorAll('*')].filter((e) => e.getClientRects().length && !e.closest('.sr-only') && e.getBoundingClientRect().right > innerWidth + 1).slice(0, 3).map((e) => e.tagName + '#' + e.id).join(); })()`);
};
const flow = (word, name, its, after = "") => post(`${org}/workflows`, { text: `schema: 1\nid: ${word}\nname: ${name}\nworkspace: ${its}\nstart: todo\nsteps:\n  - id: todo\n    name: To do\n    category: backlog\n  - id: end\n    name: End\n    category: done\n${after}` });

try {
  for (const name of ["Marketing", "Research"]) await post(`${org}/workspaces`, { name });
  await post(`${org}/agents`, { name: "Copy editor of the spring campaign", kind: "claude", instructions: "Short words.", workspace: "marketing" });
  await post(`${org}/agents`, { name: "Analyst", kind: "claude", instructions: "Count.", workspace: "research" });
  await flow("campaign", "Campaign with a reading by two people", "marketing");
  await flow("study", "Study", "research", "schedules:\n  - id: tick\n    cron: \"0 0 1 1 *\"\n    title: Each time\n    project: letters\n");
  await post(`${org}/workspaces/marketing`, { agent: "copy-editor-of-the-spring-campaign", workflow: "campaign" });
  for (const [key, value] of [["workspace", "marketing"], ["workflow", "campaign"], ["intake", "letters"]]) await post(`/api/projects/${id}/settings`, { key, value });
  for (const theme of ["light", "dark"]) {
    await b.evaluate(`localStorage.setItem('workroom.theme', '${theme}')`);
    for (const [name, [open, shows]] of Object.entries(places)) {
      await b.viewport(1280, 1000); await open();
      for (const width of [1720, 1280, 820, 390]) {
        await b.viewport(width, width < 500 ? 844 : 1000, width < 500); await b.settle(); await b.wait(shows, 5000);
        await b.evaluate(`document.querySelector(${q(shows)}).scrollIntoView({ block: 'center' })`); await b.settle();
        const out = await past(shows);
        ok(await fits() && !out, `${name}, ${width} px, ${theme}: it is there, and nothing runs off the side`, out);
        await w.shot(`workspace-look-${name}-${width}-${theme}.png`);
      }
    }
  }
} catch (e) { await w.done(e); }
await w.done();
