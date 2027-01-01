// seconds: 25
// fits: crates/workroom/web-app/src/pages/workflows/StepPanel.tsx crates/workroom/web-app/src/pages/workflows/StepAgent.tsx crates/workroom/web-app/src/pages/workflows/stepWords.ts crates/workroom/web-app/src/task/conversation.ts crates/workroom/web-app/src/task/Asks.tsx crates/workroom/web-app/src/lib/workflows.ts
// What a workflow step's agent does with the work, as a person sees it: three choices in the step's panel, written into
// the file and there after a reload; only one of them has the project's check beside it; and the item's page says which
// of the three each turn had, and what is asked for in a copy that is thrown away.
//   node pages-try-step.mjs WORKROOM [PICTURE-FOLDER]
import { FITS, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-try-step");
const { b, ok, get, post } = w;
const pid = w.project.id;
const step = (id, name, access, next) => `  - id: ${id}
    name: ${name}
    category: active
    prompt: prompts/${id}.md
${access ? `    access: ${access}\n` : ""}    on:
      enter: [start_agent]
      turn_end: [use_outcome]
    outcomes:
      done: ${next}
`;
const TEXT = `schema: 1
id: letters
name: Letters
start: draft

steps:
${step("draft", "Drafting", "", "look")}${step("look", "Looking", "read", "attempt")}${step("attempt", "Trying it", "", "finished")}  - id: finished
    name: Finished
    category: done
`;
const text = async () => (await get("/api/orgs/default/workflows/letters")).text;
const chosen = () => b.evaluate("[...document.querySelectorAll('[data-part=step-reads] input[type=radio]')].map((r) => [r.closest('label').innerText.split('\\n')[0].trim(), r.checked])");
const has = (css) => b.evaluate(`!!document.querySelector(${JSON.stringify(css)})`);
// The choices lie below the fold of the step's panel: a picture of them is taken with the three in view.
const choices = async (file) => {
  await b.evaluate("document.querySelector('[data-part=step-reads]').scrollIntoView({ block: 'center' })");
  await b.settle();
  ok(await b.evaluate("[...document.querySelectorAll('[data-part=step-reads] input[type=radio]')].every((r) => { const at = r.closest('label').getBoundingClientRect(); return at.top >= 0 && at.bottom <= innerHeight; })"), `the three choices are in view together (${file})`);
  await w.shot(file);
};
const save = async (want) => {
  await b.click("#wf-save");
  await waitFor(async () => want(await text()), "the save");
};

try {
  await post("/api/orgs/default/prompts", { path: "prompts/draft.md", text: "writenow letter.txt Dear all\noutcome done\n" });
  await post("/api/orgs/default/prompts", { path: "prompts/look.md", text: "say It reads well.\noutcome done\n" });
  await post("/api/orgs/default/prompts", { path: "prompts/attempt.md", text: "write shorter.txt Dear\nsay Shorter works too.\noutcome done\n" });
  await post("/api/orgs/default/workflows", { text: TEXT });

  // The panel: three choices in plain words, the first where the file says nothing.
  await b.goto(`${w.url}#workflows/default/letters?step=attempt`);
  await b.wait("#wf-tries", 20000);
  const first = await chosen();
  ok(JSON.stringify(first) === JSON.stringify([["Changes the work", true], ["Only reads it", false], ["Tries things in a copy, keeps nothing", false]]), "a step's panel shows the three choices, and what a step that says nothing does", JSON.stringify(first));
  await b.click("#wf-reads");
  await b.wait("#wf-beside");
  await b.click("#wf-beside");
  await b.until("document.querySelector('#wf-beside').checked", "the check beside its agent");
  await b.click("#wf-tries");
  await b.gone("#wf-beside", 5000);
  await b.until("/The copy is thrown away/.test(document.querySelector('[data-part=step-reads]').innerText)", "what the choice means");
  await choices("try-step-panel.png");
  await save((t) => t.includes("access: try"));
  ok(!(await text()).includes("beside"), "choosing anything but “Only reads it” takes the check beside the agent away", await text());
  await b.reload();
  await b.wait("#wf-tries", 20000);
  ok((await chosen())[2][1] === true && !(await has("#wf-beside")), "the choice is saved in the file, and there after the page is loaded again", JSON.stringify(await chosen()));
  await b.viewport(390, 800); await b.settle();
  ok(await b.evaluate(FITS), "a phone's width holds the choices");
  await choices("try-step-panel-phone.png");
  await b.viewport(1280, 860); await b.settle();

  // What a step's agent is shown besides is said in plain words, not in the file's.
  await post("/api/orgs/default/workflows", { text: TEXT.replace("id: letters", "id: again").replace("name: Letters", "name: Again").replace("    access: read\n", "    access: read\n    show: [notes, since_last]\n") });
  await b.goto(`${w.url}#workflows/default/again?step=look`);
  await b.until("/Its agent is also shown/.test(document.querySelector('[data-panel=step]')?.innerText ?? '')", "what the agent is also shown", 20000);
  const panel = await b.text("[data-panel=step]");
  ok(panel.includes("each earlier step's note, what changed since this step last looked") && !panel.includes("since_last"), "the panel says in plain words that a step shows what changed since it last looked", panel);

  // A copy made on the page has the choice too.
  await b.goto(`${w.url}#workflows/default`);
  await b.wait("#wf-new", 20000);
  await b.click("#wf-new");
  await b.wait("#wf-new-name");
  await b.type("#wf-new-name", "Second letters");
  await b.click('[role=dialog] button[aria-label^="Start from"]');
  await w.choose("Copy of Letters");
  await b.click("#wf-new-make");
  const copied = async () => (await get("/api/orgs/default/workflows")).workflows.find((f) => f.name === "Second letters");
  await waitFor(copied, "the copy");
  const copy = (await get(`/api/orgs/default/workflows/${(await copied()).id}`)).text;
  ok(copy.includes("    access: try\n") && copy.includes("    access: read\n"), "a copy of the workflow keeps each step's choice", copy);

  // The item's page says of each turn which it was; an ask says that only a copy changes.
  const { id } = await post("/api/tasks", { project_id: pid, title: "The letter", prompt: "Write it.", mode: "ask", workflow: "letters" });
  const item = () => get(`/api/tasks/${id}`);
  if ((await item()).task.state === "new" && !(await item()).workflow.busy) await post(`/api/tasks/${id}/move`, { step: "draft", again: true });
  await waitFor(async () => { const v = await item(); return v.workflow.step.id === "attempt" && v.permissions.length; }, "the third step's agent to ask");
  await b.goto(`${w.url}#task-${id}`);
  await b.until("/copy of this item's work/.test(document.body.innerText)", "the ask to say that only a copy changes", 20000);
  await b.click("#asks .perm-more");
  await b.wait("#asks .always-row:not([hidden])", 5000);
  const later = /holds later too, in turns that change the real work/;
  ok(later.test(await b.text("#asks .always-row")), "where “always” is offered for it, the card says that the answer outlasts the try", await b.text("#asks .always-row"));
  await b.settle();
  await w.shot("try-step-ask.png");
  await w.open("overview");
  const need = `#needs-list .need[data-task='${id}']`;
  await b.wait(`${need} .need-always`, 15000);
  ok(later.test(await b.text(need)), "and so does Needs you, beside its “always” button", await b.text(need));
  await w.shot("try-step-need.png");
  await b.goto(`${w.url}#task-${id}`);
  await b.until("document.querySelectorAll('[data-kind=access]').length === 3", "a line for each turn", 10000);
  const lines = await b.evaluate("[...document.querySelectorAll('[data-kind=access]')].map((e) => e.innerText.trim())");
  ok(lines[0].includes("the agent changes the work") && lines[1].includes("only reads the work") && lines[2].includes("tries things in a copy, and nothing of it is kept"), "the item's page says which of the three each turn had", JSON.stringify(lines));
  await post(`/api/permissions/${(await item()).permissions[0].id}/answer`, { decision: "allow" });
  await waitFor(async () => (await item()).workflow.step.id === "finished", "the item to end");
  await b.until("/Shorter works too/.test(document.body.innerText)", "what it found", 10000);
  ok((await item()).turns.map((t) => t.access).join() === "write,read,try", "and the program says the same", JSON.stringify((await item()).turns.map((t) => t.access)));
  await w.shot("try-step-item.png");

  // A plan shown in a step that tries things: the yes to it is for that turn, and the item goes on planning first.
  await post("/api/orgs/default/prompts", { path: "prompts/plan.md", text: "plan Try a shorter letter.\nwritenow shorter.txt Dear\noutcome done\n" });
  await post("/api/orgs/default/workflows", { text: TEXT.replace("id: letters", "id: plans").replace("name: Letters", "name: Plans").replace("start: draft", "start: plan")
    .replace(/steps:\n[\s\S]*?(?= {2}- id: finished)/, `steps:\n${step("plan", "Planning", "try", "finished")}`) });
  const planned = (await post("/api/tasks", { project_id: pid, title: "The plan", prompt: "Write it.", mode: "plan", workflow: "plans" })).id;
  const plan = () => get(`/api/tasks/${planned}`);
  if ((await plan()).task.state === "new" && !(await plan()).workflow.busy) await post(`/api/tasks/${planned}/move`, { step: "plan", again: true });
  await b.goto(`${w.url}#task-${planned}`);
  await b.wait("#asks .plan .plan-tries", 20000);
  const card = await b.text("#asks .plan");
  ok(/Your yes is for this turn alone: the task keeps its mode/.test(card) && !/leaves plan mode/.test(card), "the card of a plan there says that the yes is for this turn alone", card);
  await w.shot("try-step-plan.png");
  await b.click("#asks .plan-start");
  await waitFor(async () => (await plan()).workflow.step.id === "finished", "the planned item to end");
  ok((await plan()).task.mode === "plan", "and the item is still one that plans first", (await plan()).task.mode);

  // An item of the workflow Workroom brings with it has one kind of turn: nothing is said of it.
  const plain = (await post("/api/tasks", { project_id: pid, title: "Plain", prompt: "say hello\nwrite other.txt x", mode: "ask" })).id;
  await post(`/api/tasks/${plain}/start`, {});
  await b.goto(`${w.url}#task-${plain}`);
  await b.until("/hello/.test(document.querySelector('#t-conversation, main')?.innerText ?? '') && !document.querySelector('[data-kind=access]')", "the plain item's page", 20000);
  ok(!(await has("[data-kind=access]")), "an item on Workroom's own workflow says nothing of it");
  await b.wait("#asks .perm-more", 20000);
  await b.click("#asks .perm-more");
  await b.wait("#asks .always-row:not([hidden])", 5000);
  ok(!later.test(await b.text("#asks")), "and where a turn changes the work, “always” is offered as ever", await b.text("#asks"));
} catch (e) { await w.done(e); }
await w.done();
