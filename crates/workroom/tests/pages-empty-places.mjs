// seconds: 10
// fits: crates/workroom/web-app/src/components/app/fold-out.tsx crates/workroom/web-app/src/task/Sides.tsx
// fits: crates/workroom/web-app/src/pages/Attempts.tsx crates/workroom/web-app/src/views/Projects.tsx
// The lists and empty places for somebody who has never seen a terminal: a task, a check, a schedule and the record are
// said in words everybody uses, and a command or a file's place folds out under them. Side questions and attempts
// opened with no task lead on to Tasks. Pressed with the mouse and the keys, at a phone's width and a wide window's.
//   node pages-empty-places.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom } from "./kitpage.mjs";

const w = await startWorkroom("pages-empty-places");
const { b, ok, fits } = w;
const TECHNICAL = /\bprompt\b|\bcron\b|\bcommit\b|ends with 0|linter|intake\.|workroom (config|record)|settings folder/;
const plain = async (css, what) => { const said = await b.text(css); ok(said && !TECHNICAL.test(said), what, said); };
// A press of the mouse on `css`, brought into view first, as a person scrolls to it.
const press = async (css) => { await b.wait(css, 10000); await b.evaluate(`document.querySelector(${JSON.stringify(css)}).scrollIntoView({ block: "center" })`); await b.tap(css); };
const isOpen = (css) => b.evaluate(`document.querySelector(${JSON.stringify(css)}).open`);

try {
  for (const [width, height] of [[390, 844], [1280, 900]]) {
    await b.viewport(width, height, width < 640);
    const at = `${width} px:`;
    for (const view of ["side", "attempts"]) {
      await w.open(view);
      await b.tapWords(`#view-${view} button`, "Open Tasks");
      await b.until("location.hash === '#tasks' && !document.querySelector('#view-tasks').hidden", `Tasks from #${view}`);
      ok(true, `${at} #${view} with no task has a button that opens Tasks`);
    }
    await plain("#view-tasks", `${at} Tasks says what a task and a check are in plain words`);
    ok(/works on a copy/.test(await b.text("#task-table")), `${at} and that the agent works on a copy`);
    await press("#about-checks > summary");
    ok(/ends with 0/.test(await b.text("#about-checks")), `${at} what counts as a check folds out`);
    await press("#about-checks > summary");
    ok(!(await isOpen("#about-checks")), `${at} and folds again`);
    await press("#project-table .project-settings-open");
    await b.wait("#project-settings:not([hidden]) .setting", 10000);
    ok(true, `${at} Open its settings opens the project's settings`);
    await b.key("Escape");
    await b.wait("#project-settings[hidden]", 5000);

    await w.open("triggers");
    await b.until("!!document.querySelector('#schedule-written')", "the empty list of schedules");
    await plain("#schedule-list", `${at} Schedules, off and with none yet, says so in plain words`);
    ok(/Run now does not either/.test(await b.text("#schedules-state")) && /Before you start/.test(await b.text("#schedules-state")),
      `${at} nothing starts while they are off, and turning them on asks again`, await b.text("#schedules-state"));
    await press("#schedules-terminal > summary");
    ok(/workroom config set intake\.schedules on/.test(await b.text("#schedules-terminal")), `${at} For the terminal folds out the command`);
    await b.key("Enter");
    ok(!(await isOpen("#schedules-terminal")), `${at} and Enter folds it again`);
    ok(await fits(), `${at} nothing runs off the side`);

    await w.open("record");
    await b.wait("#verify-all-banner.ok", 20000);
    await plain("#record-all-verify, #view-record .view-head", `${at} the Record page shows no bare command`);
    await press("#verify-all-banner summary");
    ok(/record verify --home/.test(await b.text("#verify-all-banner")), `${at} its command folds out, with a word on what it does`);

    await w.open("goals");
    await b.wait("#goal-files", 20000);
    await press("#goal-files > summary");
    ok(/not in the record/.test(await b.text("#goal-files")), `${at} where the goals' files are folds out`);
    ok(await fits(), `${at} nothing runs off the side with it open`);
  }
} catch (e) { await w.done(e); }
await w.done();
