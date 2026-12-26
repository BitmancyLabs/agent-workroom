// seconds: 60
// fits: crates/workroom/web-app/src/components/app/who-can-use.tsx crates/workroom/web-app/src/views/newTaskGets.tsx
// The forms that say whose an agent or a workflow is and what new tasks get, at four widths, light and dark: the agent's
// form, the workflow's settings, the workspace's form and New task show it at each, and nothing runs off the side.
// So do a refused move on the Organizations page, and New task where what the task gets could not be read.
//   node pages-workspace-give-widths.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom } from "./kitpage.mjs";

const w = await startWorkroom("pages-workspace-give-widths");
const { b, ok, post, fits } = w;
const q = JSON.stringify;
const has = (css) => b.evaluate(`!!document.querySelector(${q(css)})`);
const go = async (hash, css) => { await b.goto(`${w.url}#${hash}`); await b.reload(); await b.wait(css, 20000); await b.settle(); };

// The project's own workflow, which stands in a move's way; without one it gets its workspace's.
const ownWorkflow = (now) => post(`/api/projects/${w.project.id}/settings`, { key: "workflow", ...now });
// Each form: how it is opened, and what it must show at every width.
const places = {
  agent: [() => go("agents/default/copy-editor-of-the-spring-campaign", "#ag-who-can"), "#ag-who-can"],
  workflow: [() => go("workflows/default/campaign", "#wf-details"), "#wf-who"],
  workspace: [async () => { await go("orgs", "[data-workspace=marketing] .workspace-edit"); await b.click("[data-workspace=marketing] .workspace-edit"); await b.wait("#workspace-workflow", 10000); }, "#workspace-workflow"],
  task: [async () => { await ownWorkflow({ unset: true }); await go("overview", "#task-new"); await b.click("#task-new"); await b.wait("#task-dialog:not([hidden]) #task-workflow-from", 10000); }, "#task-named-from"],
  // A move that is refused at the project, and New task where what the task gets could not be read.
  refused: [async () => { await ownWorkflow({ value: "campaign" }); await go("orgs", "[data-project] .project-workspace button"); await w.pick("[data-project] .project-workspace", "No workspace"); await b.wait(".project-refused [data-change]", 10000); }, ".project-refused-close"],
  unread: [async () => {
    const readable = await b.onLoad("{ const f = window.fetch; window.fetch = (...a) => (/\\/api\\/projects\\/\\d+\\/settings/.test(String(a[0]?.url ?? a[0])) ? Promise.resolve(new Response('{\"error\":\"not now\"}', { status: 500 })) : f(...a)); }");
    await go("overview", "#task-new"); await readable(); await b.click("#task-new"); await b.wait("#task-dialog:not([hidden]) #task-gets-again", 15000);
  }, "#task-gets-again"],
  // Two workflows that go together, a workflow used for a project, a move to another organization, and a new team chat.
  both: [async () => { await go("workflows/default/ping", "#wf-details"); if (!(await has("#wf-who"))) await b.click("#wf-details"); await b.wait("#wf-who", 5000); await w.pick("#wf-who", "Marketing"); await b.click("#wf-save"); await b.wait("#wf-both", 10000); }, "#wf-both"],
  use: [async () => { await go("overview", "#task-new"); await b.goto(`${w.url}#workflows/default?use=campaign&project=${w.project.id}`); await b.wait("#wf-use button[aria-label^='Project:']", 10000); }, "#wf-use-go"],
  move: [async () => { await go("orgs", "[data-project] .project-org button"); await w.pick("[data-project] .project-org", "Press"); await b.wait("#org-move button[aria-label^='Workflow for its new tasks']", 10000); }, "#org-move-go"],
  team: [async () => { await go("team", "#team-new"); await b.click("#team-new"); await b.wait("#team-agents", 10000); await w.pick("#team-about", w.project.name); await b.wait("#team-for-others", 10000); }, "#team-for-others"],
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
  await post("/api/orgs", { name: "Press" }); await post("/api/orgs/default/workspaces", { name: "Research" });
  for (const [name, workspace] of [["Helper", ""], ["Analyst", "research"]]) await post("/api/orgs/default/agents", { name, kind: "claude", instructions: "Help.", workspace });
  for (const [id, on] of [["ping", "pong"], ["pong", "ping"]]) await post("/api/orgs/default/workflows", { text: `schema: 1\nid: ${id}\nname: The ${id} of the spring campaign\nstart: split\nsteps:\n  - id: split\n    name: Split it\n    category: active\n    on:\n      enter:\n        - create_items: [{title: Next, workflow: ${on}}]\n    outcomes: {done: end}\n  - id: end\n    name: End\n    category: done\n` });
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
        // Where a choice is from stands beside that choice, or under it with no other choice in its line.
        if (name === "task") {
          const astray = await b.evaluate("(() => { const box = (e) => e.getBoundingClientRect(), level = (a, b) => a.top < b.bottom && b.top < a.bottom; return ['task-named', 'task-workflow'].filter((id) => { const own = document.getElementById(id), words = box(document.getElementById(id + '-from')); return !level(words, box(own)) && [...document.querySelectorAll('#task-form .chips [data-value]')].some((e) => e !== own && level(words, box(e))); }); })()");
          ok(!astray.length, `${width} px, ${theme}: "from Marketing" stands with its own choice`, astray.join());
        }
        const out = await past(shows);
        ok(await fits() && !out, `${name}, ${width} px, ${theme}: it is there, and nothing runs off the side`, out);
        await w.shot(`workspace-give-${name}-${width}-${theme}.png`);
      }
    }
  }
} catch (e) { await w.done(e); }
await w.done();
