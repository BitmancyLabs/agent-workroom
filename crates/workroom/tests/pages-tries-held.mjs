// seconds: 20
// fits: crates/workroom/web-app/src/lib/attempts.ts crates/workroom/web-app/src/task/Conversation.tsx crates/workroom/web-app/src/task/AttemptCard.tsx crates/workroom/web-app/src/pages/Attempts.tsx
// What an attempt is not offered. What the quick check and the project's check found is not for its agent to be sent
// before it is kept, as the server refuses that; once it is kept, it is. And an attempt that was started and waits in line
// for room says so and has no Start: it begins by itself.
//   node pages-tries-held.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-tries-held");
const { b, ok, get, post } = w;
const pid = w.project.id;
const has = (css) => b.evaluate(`!!document.querySelector(${JSON.stringify(css)})`);
const try_ = async (title, prompt) => {
  const made = await post(`/api/projects/${pid}/tries`, { title, prompt, mode: "accept-edits", attempts: [{ kind: "claude" }, { kind: "claude" }] });
  return { path: `/api/projects/${pid}/tries/${made.id}`, at: `attempts/${pid}/${made.id}`, t: made.attempts.map((a) => a.task) };
};
const both = (word) => b.until(`[...document.querySelectorAll("#attempts-cards [data-attempt]")].filter((e) => e.dataset.says === "${word}").length === 2`, `both to be ${word}`, 30000);

try {
  // ---------------------------------------------------------------- a quick check that finds, and a check that fails
  await post(`/api/projects/${pid}/check-command`, { command: "echo '1 test failed'; exit 1", quick: `! xargs -0 grep -Hn guarantee -- < "$WORKROOM_CHANGED_FILES"`, when: "finish", fix_rounds: 0 });
  const offer = await try_("Write the offer", "writenow offer.txt we guarantee it");
  await post(`${offer.path}/start`);
  await waitFor(async () => (await get(offer.path)).try?.choose, "both to end");
  await b.goto(`${w.url}#task-${offer.t[0]}`);
  await b.wait(`#t-key[data-id="${offer.t[0]}"]`, 20000);
  await b.wait("#stream .event.quick[data-state=found]", 40000);
  ok(!(await has("#stream .quick-send")), "what the quick check found is not offered to be sent to an attempt's agent");
  await b.click("#act-check");
  await b.wait("#stream .event.check.bad", 40000);
  ok(!(await has("#stream .check-send")) && await has("#stream .check-settings"), "nor is a failed check, which still says where it is set", await b.text("#stream .event.check"));
  await w.shot("tries-held-check.png");
  await b.click("#act-keep");
  await w.answer("Keep this one");
  await b.wait("#stream .check-send", 20000);
  ok(true, "once it is kept, the failed check can be sent to its agent");

  // Sent back as often as the project says, it still fails: what is said then is something the person can do.
  // (The stand-in agent takes the line it prints as a step: new work, which is checked again.)
  await post(`/api/projects/${pid}/check-command`, { command: "echo '1 test failed'; echo \"writenow note.txt $(date +%N)\"; exit 1", quick: "", when: "turn", fix_rounds: 1 });
  // The page's list of tasks does not have these attempts yet, as when one is opened right after it was made: what the
  // page offers goes by the task itself, not by a list that may be behind.
  await b.evaluate(`{ const f = window.fetch, not = (l) => (l ?? []).filter((t) => t.title !== "Write the note"); window.__behind = 0;
    window.fetch = async (...a) => { const r = await f(...a);
      if (window.__behind < 0 || !r.ok || !String(a[0]?.url ?? a[0]).includes("/api/state")) return r;
      const s = await r.json(); window.__behind += s.attempts?.some((t) => t.title === "Write the note") ? 1 : 0;
      return new Response(JSON.stringify({ ...s, tasks: not(s.tasks), attempts: not(s.attempts) }), { status: r.status, headers: r.headers }); }; 0 }`);
  const again = await try_("Write the note", "writenow note.txt hello");
  await post(`${again.path}/start`);
  await b.evaluate(`location.hash = "task-${Number(again.t[0])}"`);
  await b.until("window.__behind > 0", "the page to read a list that leaves the attempts out", 30000);
  await b.until(`/1 time in a row/.test([...document.querySelectorAll("#stream .check-who")].at(-1)?.textContent ?? "")`, "Workroom to send it back no more", 60000);
  const who = await b.evaluate(`[...document.querySelectorAll("#stream .check-who")].at(-1).textContent`);
  ok(/You can send it to the agent once you have kept this attempt\./.test(who) && !/press Send it|tell the agent/.test(who) && !(await has("#stream .check-send")), "a check that failed again names no button that an attempt does not have", who);
  await b.evaluate("window.__behind = -1");
  await waitFor(async () => (await get(again.path)).try?.choose, "both to end");
  // Discarded, it takes no message either: neither the one beside a kept one, nor one where none was kept.
  await post(`${again.path}/none`);
  for (const [id, found, send] of [[offer.t[1], ".event.quick[data-state=found]", ".quick-send"], [again.t[0], ".event.check.bad", ".check-send"]]) {
    await b.goto(`${w.url}#task-${id}`); await b.reload();
    await b.wait(`#t-key[data-id="${Number(id)}"]`, 20000);
    await b.wait(`#stream ${found}`, 40000); await b.settle();
    ok((await get(`/api/tasks/${id}`)).task.attempt.state !== "open" && !(await has(`#stream ${send}`)), `a discarded attempt is not offered ${send === ".check-send" ? "a failed check" : "what the quick check found"} to send to its agent`);
  }

  // ------------------------------------------------------------------------------------- started, with no room for it
  fs.writeFileSync(`${w.base}/settings.toml`, '[machine]\nturns = "1"\n');
  const busy = (await post("/api/tasks", { project_id: pid, title: "Takes the only place", prompt: "waitfor go" })).id;
  await post(`/api/tasks/${busy}/start`);
  await waitFor(async () => (await get(`/api/tasks/${busy}`)).task.state === "working", "the only place to be taken");
  const poem = await try_("Write the poem", "say done");
  await b.goto(`${w.url}#${poem.at}`);
  await b.click("#attempts-start", 20000);
  await both("waiting");
  ok(!(await has("[data-act=start]")) && !(await has("#attempts-start")) && /Waiting for room/i.test(await b.text("[data-attempt='2']")), "started and waiting in line, an attempt says so and is offered no start", await b.text("[data-attempt='2']"));
  await w.shot("tries-held-line.png");
  w.go(busy);
  await both("done");
  ok(true, "and begins by itself once there is room");
} catch (e) { await w.done(e); }
await w.done();
