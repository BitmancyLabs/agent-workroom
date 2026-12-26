// seconds: 30
// fits: crates/workroom/web-app/src/components/app/who-can-use.tsx crates/workroom/web-app/src/views/newTaskGets.tsx
// The forms that say whose an agent or a workflow is and what new tasks get, at four widths, light and dark: the agent's
// form, the workflow's settings, the workspace's form and New task show it at each, and nothing runs off the side.
//   node pages-workspace-give-widths.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom } from "./kitpage.mjs";

const w = await startWorkroom("pages-workspace-give-widths");
const { b, ok, post, fits } = w;
const q = JSON.stringify;
const has = (css) => b.evaluate(`!!document.querySelector(${q(css)})`);
const go = async (hash, css) => { await b.goto(`${w.url}#${hash}`); await b.reload(); await b.wait(css, 20000); await b.settle(); };

// Each form: how it is opened, and what it must show at every width.
const places = {
  agent: [() => go("agents/default/copy-editor-of-the-spring-campaign", "#ag-who-can"), "#ag-who-can"],
  workflow: [() => go("workflows/default/campaign", "#wf-details"), "#wf-who"],
  workspace: [async () => { await go("orgs", "[data-workspace=marketing] .workspace-edit"); await b.click("[data-workspace=marketing] .workspace-edit"); await b.wait("#workspace-workflow", 10000); }, "#workspace-workflow"],
  task: [async () => { await go("overview", "#task-new"); await b.click("#task-new"); await b.wait("#task-dialog:not([hidden]) #task-workflow-from", 10000); }, "#task-named-from"],
};
// The element is found first and the look at it takes no value, so that no text of ours is part of a function.
const past = async (css) => {
  await b.evaluate(`void (window.shown = document.querySelector(${q(css)}))`);
  return b.evaluate(`(() => { const box = window.shown.closest('[role=dialog], form, #view-agents, #view-workflows') ?? document.body;
  return [box, ...box.querySelectorAll('*')].filter((e) => e.getClientRects().length && !e.closest('.sr-only, .react-flow') && e.getBoundingClientRect().right > innerWidth + 1).slice(0, 3).map((e) => e.tagName + '#' + e.id).join(); })()`);
};

try {
  await post("/api/orgs/default/workspaces", { name: "Marketing" });
  await post("/api/orgs/default/agents", { name: "Copy editor of the spring campaign", kind: "claude", instructions: "Short words.", workspace: "marketing" });
  await post("/api/orgs/default/workflows", { text: "schema: 1\nid: campaign\nname: Campaign with a reading by two people\nworkspace: marketing\nstart: write\nsteps:\n  - id: write\n    name: Write\n    category: active\n  - id: end\n    name: End\n    category: done\n" });
  await post("/api/orgs/default/workspaces/marketing", { agent: "copy-editor-of-the-spring-campaign", workflow: "campaign" });
  await post(`/api/projects/${w.project.id}/settings`, { key: "workspace", value: "marketing" });
  for (const theme of ["light", "dark"]) {
    await b.evaluate(`localStorage.setItem('workroom.theme', '${theme}')`);
    for (const [name, [open, shows]] of Object.entries(places)) {
      await b.viewport(1280, 1000); await open();
      for (const width of [1720, 1280, 820, 390]) {
        await b.viewport(width, width < 500 ? 844 : 1000, width < 500); await b.settle();
        // A narrow page keeps a workflow's settings behind their button.
        if (name === "workflow" && !(await has(shows))) await b.click("#wf-details");
        await b.wait(shows, 5000);
        await b.evaluate(`document.querySelector(${q(shows)}).scrollIntoView({ block: 'center' })`); await b.settle();
        // A card beside the open form is narrow: the workspace is still said whole.
        if (name === "agent" && width >= 820) {
          const [room, needs, card] = await b.evaluate("(() => { const e = document.querySelector('[data-agent] [data-for-workspace] .truncate'); return [e?.clientWidth ?? 0, e?.scrollWidth ?? 1, e?.closest('[data-agent]').innerText ?? '']; })()");
          ok(room > 0 && needs <= room, `${width} px, ${theme}: the agent's card says its workspace whole`, `${needs} px in ${room}: ${card}`);
        }
        const out = await past(shows);
        ok(await fits() && !out, `${name}, ${width} px, ${theme}: it is there, and nothing runs off the side`, out);
        await w.shot(`workspace-give-${name}-${width}-${theme}.png`);
      }
    }
  }
} catch (e) { await w.done(e); }
await w.done();
