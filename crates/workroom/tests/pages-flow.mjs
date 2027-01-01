// seconds: 23
// An item's place in a workflow of the person's own, on its page: the step it is in and why it waits; Run this step
// again after its agent ended with no outcome; Move to another step; and an outcome chosen with a reason, which is
// given to the next agent.
//   node pages-flow.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, sleep, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-flow");
const { b, ok, get, post, pick, answer } = w;
const pid = w.project.id;
const FLOW = `schema: 1
id: make-and-look
name: Make and look
start: make

steps:
  - id: make
    name: Making
    category: active
    on:
      enter: [start_agent]
      turn_end: [use_outcome]
      comment: [wait_for_person]
    outcomes:
      done: look

  - id: look
    name: Looking
    category: waiting
    on:
      enter: [wait_for_person]
    outcomes:
      good: finished
      again: make

  - id: finished
    name: Finished
    category: done
`;
const flowOf = async (id) => (await get(`/api/tasks/${id}`)).workflow;
const moves = async (id) => (await get(`/api/record?task=${id}`)).entries.filter((e) => e.action === "task.move");

try {
  await post("/api/orgs/default/workflows", { text: FLOW });
  const id = (await post("/api/tasks", { project_id: pid, title: "Write the notice", prompt: "say hi", workflow: "make-and-look" })).id;
  // The stand-in agent reports no outcome word, even when asked once more, so the workflow stops for the person.
  await waitFor(async () => (await flowOf(id)).needs_person, "the workflow to stop for the person");
  await b.goto(`${w.url}#task-${id}`);
  await b.wait("#t-flow", 20000);
  ok((await b.text("#t-flow-step")) === "Making", "the item's page names the step it is in", await b.text("#t-flow"));
  ok((await b.text("#t-flow-why")).length > 10, "it says why the workflow stopped", await b.text("#t-flow-why"));
  // The outcome comes once the workflow has let go of the item, which can be a moment after it stopped for the person.
  ok(await b.until("!!document.querySelector('#t-flow [data-outcome=done]')", "the step's outcome", 10000).then(() => true, () => false), "the step's outcome is offered as a button");
  await w.shot?.("flow-stopped.png");

  // Run this step again: the step is entered once more, by the person, and its agent runs again.
  await b.click("#t-flow-again");
  await waitFor(async () => (await moves(id)).some((m) => m.detail.again === true && m.actor === "person"), "the run again in the record");
  const turns = async () => (await get(`/api/tasks/${id}`)).turns.length;
  // Its agent runs, and is asked once more for the outcome it did not report: two turns more than the first two.
  await waitFor(async () => (await turns()) >= 4 && (await flowOf(id)).needs_person, "the step's agent to run again");
  ok(true, "Run this step again enters the step once more and starts its agent");

  // Move to another step by hand.
  await b.wait("#t-flow-move", 10000);
  await pick("#t-flow-move", "Looking");
  await waitFor(async () => (await flowOf(id)).step.id === "look", "the move");
  await b.until("document.querySelector('#t-flow-step')?.innerText === 'Looking'", "the page to show the new step");
  ok(true, "Move to puts the item in the step picked");
  await b.until("!!document.querySelector('#t-flow [data-outcome=good]')", "the waiting step's outcomes");
  await w.shot?.("flow-waiting.png");

  // While the item's agent works (here on a message the person sent it), no outcome is offered: the program would
  // refuse the choice. They come back when the turn ends.
  await waitFor(async () => !(await flowOf(id)).busy, "the workflow to let go of the item");
  await post(`/api/tasks/${id}/prompt`, { text: "waitfor go" });
  await waitFor(async () => (await get(`/api/tasks/${id}`)).task.state === "working", "the agent to work");
  await b.until("!document.querySelector('#t-flow [data-outcome]')", "the outcomes to go while the agent works", 20000);
  ok(true, "no outcome is offered while the item's agent works");
  await w.go(id);
  await b.until("!!document.querySelector('#t-flow [data-outcome=good]')", "the outcomes back after the turn", 30000);

  // An outcome chosen with a reason.
  await b.click("#t-flow [data-outcome=good]");
  await b.wait("#t-flow-reason");
  await b.type("#t-flow-reason", "Reads well.");
  await b.click("#t-flow-choose");
  await waitFor(async () => (await flowOf(id)).step.id === "finished", "the outcome");
  const chosen = (await moves(id)).filter((e) => e.detail?.by === "outcome");
  ok((await flowOf(id)).step.id === "finished", "choosing an outcome moves the item where it leads", JSON.stringify(chosen).slice(0, 300));
  await b.until("document.querySelector('#t-flow-step')?.innerText === 'Finished'", "the page to show the last step");
  ok(!(await b.evaluate("!!document.querySelector('#t-flow-again') || !!document.querySelector('#t-flow [data-outcome]')")), "a final step offers nothing to run or choose");
  await b.until("/nothing to bring in/.test(document.querySelector('#t-state')?.innerText ?? '')", "the head to say how it ended", 10000).catch(() => {});
  ok(!(await b.evaluate("!!document.querySelector('[data-slot=alert-dialog-content]')")), "with nothing changed, choosing the last step asks no Finish question");
  ok(/^closed, nothing to bring in$/.test(await b.text("#t-state")) && !(await b.evaluate("!!document.querySelector('#t-flow-finish')")),
    "with no change on its branch, its workflow's last step ends it: the head says there was nothing to bring in, and offers no Finish", await b.text("#t-state"));

  // An item with work on its branch that its workflow brings to its last step, by the person's choice: the head, the
  // note and the bar say that Finish is what is left, and Finish asks first, naming what it merges.
  const work = (await post("/api/tasks", { project_id: pid, title: "Write the notice to the tenants", prompt: "writenow notice.txt Water is off on Monday.\nsay OUTCOME: done", workflow: "make-and-look" })).id;
  await waitFor(async () => (await flowOf(work)).step.id === "look" && !(await flowOf(work)).busy && (await get(`/api/tasks/${work}`)).task.state === "idle", "the item to wait in Looking");
  await b.goto(`${w.url}#task-${work}`);
  await b.wait("#t-flow [data-outcome=good]", 20000);
  ok(/ready for you/.test(await b.text("#t-state")), "before the choice, the item is ready for you", await b.text("#t-state"));
  await b.click("#t-flow [data-outcome=good]");
  await b.wait("#t-flow-choose");
  await b.click("#t-flow-choose");
  await b.wait("[data-slot=alert-dialog-content]", 10000);
  ok((await b.text("[data-slot=alert-dialog-content]")).includes("Add this task's work to main?"),
    "choosing the word that ends the workflow goes straight to Finish's question", await b.text("[data-slot=alert-dialog-content]"));
  await answer("Not yet");
  await waitFor(async () => (await flowOf(work)).step.id === "finished", "the choice");
  await b.until("!!document.querySelector('#t-flow-finish')", "Finish in the bar", 15000).catch(() => {});
  ok((await b.text("#t-state")) === "done: finish to merge" && /Done in its workflow \(Finished\): finish it to merge its work into main\./.test(await b.text("#t-note")),
    "once its workflow ends with the work not merged, the head and the note say Finish is left, and into which branch", `${await b.text("#t-state")} | ${await b.text("#t-note")}`);
  // The bar's note can come a moment after Finish, once the workflow has let go of the item.
  await b.until("/What is left is yours/.test(document.querySelector('#t-flow-why')?.innerText ?? '')", "the bar's note on what is left", 15000).catch(() => {});
  ok(/The workflow ended in Finished\. What is left is yours/.test(await b.text("#t-flow-why")) && /Finish: add to main/.test(await b.text("#t-flow-finish")),
    "the workflow bar says what is left, and offers Finish", await b.text("#t-flow"));
  await w.shot?.("flow-finish-left.png");
  await b.click("#t-flow-finish");
  await b.wait("[data-slot=alert-dialog-content]", 10000);
  const asked = await b.text("[data-slot=alert-dialog-content]");
  const branch = (await get(`/api/tasks/${work}`)).task.branch;
  ok(asked.includes("Add this task's work to main?") && asked.includes(`(${branch} at `) && /1 file changed\. In git words: 1 commit, a merge/.test(asked) && /merge commit on main/.test(asked),
    "Finish asks first, naming the branch, the base branch, and how many commits and files it brings", asked);
  await w.shot?.("flow-finish-confirm.png");
  await answer("Not yet");
  ok((await get(`/api/tasks/${work}`)).task.state === "idle", "Not yet merges nothing");
  await b.click("#t-flow-finish");
  await answer("Add to main");
  await waitFor(async () => (await get(`/api/tasks/${work}`)).task.state === "merged", "the merge");
  await b.until("/in the project/.test(document.querySelector('#t-state')?.innerText ?? '')", "the head to say where the work is", 10000).catch(() => {});
  ok((await b.text("#t-state")) === "in the project" &&!(await b.evaluate("!!document.querySelector('#t-flow-finish')")), "once merged, its head says the work is in the project, and nothing is left to finish", await b.text("#t-state"));

  // A stop of the workflow stays marked in the conversation when the person writes to the item afterwards: their
  // message stands as a message of their own, and the stop's group still says the stop, as a failure.
  const stopped = (await post("/api/tasks", { project_id: pid, title: "Stops then hears", prompt: "say hi", workflow: "make-and-look" })).id;
  await waitFor(async () => (await flowOf(stopped)).needs_person, "the second item's workflow to stop");
  await waitFor(async () => !(await flowOf(stopped)).busy, "the workflow to let go of the second item");
  await post(`/api/tasks/${stopped}/prompt`, { text: "Have another look." });
  await waitFor(async () => (await get(`/api/tasks/${stopped}`)).events.some((e) => e.kind === "note" && /^You wrote/.test(e.data?.text ?? "")), "the message in the item");
  await b.goto(`${w.url}#task-${stopped}`);
  const said = "[...document.querySelectorAll('.msg.you')].find((d) => d.textContent.includes('Have another look.'))";
  await b.until(`(() => !!${said})()`, "the person's message in the conversation", 20000);
  const group = "[...document.querySelectorAll('details.setup')].find((d) => d.textContent.includes('The workflow stopped'))";
  await b.until(`(() => { const d = ${group}; return !!d && d.classList.contains('bad'); })()`, "the stop's group still marked", 20000);
  ok(await b.evaluate(`(() => { const d = ${group}; return d.classList.contains('bad') && d.querySelector('.setup-sum').innerText.startsWith('The workflow stopped'); })()`),
    "the workflow's stop stays the marked line of its group after the person writes", await b.evaluate(`${group}?.outerHTML.slice(0, 600)`));

  // The same for words written with a choice: they stand as the person's own message, and the move no longer says them.
  await post(`/api/tasks/${stopped}/outcome`, { word: "done", message: "Shorter, please." });
  const withWords = "[...document.querySelectorAll('.msg.you')].find((d) => d.textContent.includes('Shorter, please.'))";
  await b.until(`(() => !!${withWords})()`, "the words of the choice in the conversation", 20000);
  ok(await b.evaluate(`(() => { const d = ${group}; return !!d && !d.classList.contains('bad'); })()`),
    "the stop's group is no longer marked once the person's choice goes on", await b.evaluate(`${group}?.outerHTML.slice(0, 600)`));
  await b.evaluate(`(() => { const d = ${group}; d.open = true; })()`);
  const everyRow = `(() => { const rows = [...(${group}).querySelectorAll('.setup-list .step')]; return rows.length > 0 && rows.every((r) => /\\d/.test(r.querySelector('.dim')?.textContent ?? "")); })()`;
  await b.until(everyRow, "every line of the opened group to show a time", 20000);
  ok(await b.evaluate(everyRow),
    "each line of the opened group shows its time", await b.evaluate(`${group}?.querySelector('.setup-list')?.innerText.slice(0, 400)`));
  await w.shot?.("flow-group-times.png");

  // A command a step of the workflow ran is how the work was tested: Review & finish says it, its result and its output,
  // and not that nothing tested it, though the project has no check command of its own.
  await post("/api/orgs/default/workflows", { text: `schema: 1
id: make-and-test
name: Make and test
start: make
steps:
  - id: make
    name: Making
    category: active
    on:
      enter: [start_agent]
      turn_end: [use_outcome]
    outcomes:
      done: test
  - id: test
    name: Testing
    category: active
    manual: false
    on:
      enter:
        - run_command: { run: ["sh", "-c", "echo tests-ran; exit 3"] }
        - use_outcome
    outcomes:
      ok: finished
  - id: finished
    name: Finished
    category: done
` });
  const tested = (await post("/api/tasks", { project_id: pid, title: "Tested one", prompt: "writenow made.txt hi\noutcome done", workflow: "make-and-test" })).id;
  await waitFor(async () => (await flowOf(tested)).command?.result === "failed", "the workflow's command to fail", 60000);
  await b.goto(`${w.url}#task-${tested}`);
  await b.wait(`#t-key[data-id="${tested}"]`, 20000);
  await b.evaluate("document.querySelector('[data-tab=changes]').click()");
  await b.wait("#rv-workflow-command", 20000);
  const testedText = await b.text("#rv-tested");
  ok(/The step Testing ran a command: failed/.test(testedText) && /echo tests-ran; exit 3/.test(testedText) && /tests-ran/.test(await b.text("#rv-workflow-command pre"))
    && !/No command tested this work/.test(testedText),
    "Review & finish says the command the workflow ran on the work, its result and the end of its output", testedText);

  // Tests that always fail use up the build's tries: where the person decides, the page says in full, with nothing to
  // open, which step it kept coming back to, how many tries that had and what the test wrote. "Build again" is a fresh
  // round: the test runs on the new build, and the item comes back when that round's tries are used up too.
  await post("/api/orgs/default/workflows", { text: `schema: 1
id: try-twice
name: Try twice
start: make
steps:
  - id: make
    name: Making
    category: active
    max_visits: 2
    on_cap: ask
    on:
      enter: [start_agent]
      turn_end: [use_outcome]
    outcomes:
      done: test
  - id: test
    name: Testing
    category: active
    manual: false
    max_visits: 2
    on_cap: ask
    on:
      enter:
        - run_command: { run: ["sh", "-c", "echo The page about the water has no date on it; exit 3"] }
        - use_outcome
    outcomes:
      ok: finished
      failed: make
  - id: ask
    name: Needs a decision
    category: waiting
    on:
      enter: [wait_for_person]
    outcomes:
      build: make
      stop: finished
  - id: finished
    name: Finished
    category: done
` });
  const tried = (await post("/api/tasks", { project_id: pid, title: "Never passes", prompt: "onask done\nmd I made it.\noutcome done", workflow: "try-twice" })).id;
  const asks = async () => { const f = await flowOf(tried); return f.step.id === "ask" && f.waiting && !f.busy; };
  const testsRun = async () => (await get(`/api/record?task=${tried}`)).entries.filter((e) => e.action === "workflow.action" && e.detail.action === "run_command").length;
  await waitFor(asks, "the tries to be used up", 60000);
  await b.goto(`${w.url}#task-${tried}`);
  await b.wait("#t-flow [data-outcome=build]", 20000);
  const limit = await b.text("#t-flow-why");
  ok(/kept coming back to the step “Making”, which has had 2 tries/.test(limit) && /“Testing” did not pass/.test(limit) && /“The page about the water has no date on it”/.test(limit)
    && /choose: build, stop/.test(limit) && !(await b.evaluate("!!document.querySelector('#t-flow-why details')")),
    "an item a limit brought says in full which step it came back to, how many tries it had and what the test wrote", limit);
  const before = await testsRun();
  await b.click("#t-flow [data-outcome=build]");
  await b.wait("#t-flow-choose");
  await b.click("#t-flow-choose");
  await waitFor(async () => (await testsRun()) === before + 2 && (await asks()), "the second round to be tested and stopped", 60000);
  await b.until("/since you last decided \\(4 in all\\)/.test(document.querySelector('#t-flow-why')?.innerText ?? '')", "the page to say both counts", 10000).catch(() => {});
  ok(before === 2 && /2 tries since you last decided \(4 in all\)/.test(await b.text("#t-flow-why")),
    "\"build again\" is tested again as often as the first time, and then comes back with both counts", await b.text("#t-flow-why"));
  await w.shot?.("flow-limit.png");

  // An item seen while its agent worked, then left for another view: its workflow stops for the person while its page
  // is not open. Opened again by a link within the page (no reload), it says why it waits and offers the choices,
  // not what it was doing when last seen.
  const away = (await post("/api/tasks", { project_id: pid, title: "Stops while away", prompt: "waitfor away", workflow: "make-and-look" })).id;
  await waitFor(async () => (await flowOf(away)).busy, "the item's agent to work");
  await b.goto(`${w.url}#task-${away}`);
  await b.until("/its agent is working/.test(document.querySelector('#t-flow-why')?.innerText ?? '')", "the page to show the agent working", 20000);
  await b.evaluate("location.hash = '#overview'");
  await b.until("!document.querySelector('#t-flow')", "the item's page to close", 10000);
  await w.go(away, "away");
  await waitFor(async () => (await flowOf(away)).needs_person, "the workflow to stop while the page is elsewhere", 60000);
  await b.settle();
  await b.evaluate(`location.hash = '#task-${away}'`);
  await b.until(`document.querySelector('#t-key')?.dataset.id === '${away}'`, "the item's page again", 10000);
  await b.until("!!document.querySelector('#t-flow [data-outcome=done]') && !!document.querySelector('#t-flow-again')", "the choices without a reload", 10000).catch(() => {});
  const back = await b.text("#t-flow");
  ok(!/its agent is working/.test(back) && (await b.evaluate("!!document.querySelector('#t-flow [data-outcome=done]') && !!document.querySelector('#t-flow-again')"))
    && (await b.text("#t-flow-why")) === (await flowOf(away)).why,
    "opened again in the same page after its workflow stopped, the item says why it waits and offers its choices", back);

  // A task on the built-in workflow has no bar.
  const plain = (await post("/api/tasks", { project_id: pid, title: "Plain one", prompt: "say hi", workflow: "simple" })).id;
  await b.goto(`${w.url}#task-${plain}`);
  await b.wait(`#t-key[data-id="${plain}"]`, 20000);
  await b.settle();
  ok(!(await b.evaluate("!!document.querySelector('#t-flow')")), "a task on the built-in workflow shows no workflow bar");

  // A phone: the bar fits.
  await b.viewport(390, 844);
  await b.goto(`${w.url}#task-${id}`);
  await b.wait("#t-flow", 20000);
  ok(await b.evaluate("document.documentElement.scrollWidth <= document.documentElement.clientWidth + 1"), "the item's page with its workflow bar has no sideways scroll on a phone");
  await b.viewport();
} catch (e) { await w.done(e); }
await w.done();
