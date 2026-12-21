// What waits on the person, as the Overview and Needs you show it: a card says what the agent said in plain words, with
// no Markdown marks and no count of bytes; a task the person archives leaves both lists and their counts, as they have
// put it away, and comes back when its agent asks for something or a turn of it ends after that.
//   node pages-needs.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-needs");
const { b, ok, get, post } = w;
const pid = w.project.id;
const start = async (title, prompt) => {
  const { id } = await post("/api/tasks", { project_id: pid, title, prompt });
  await post(`/api/tasks/${id}/start`);
  return id;
};
const ended = (id) => waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length > 0; }, `task ${id}'s turn to end`);
const card = (id, list = "#needs-cards") => `${list} .need[data-task="${id}"]`;
const shows = (sel) => b.evaluate(`!!document.querySelector(${JSON.stringify(sel)})`);
const counts = () => b.evaluate(`[document.querySelector('#needs-n').textContent, document.querySelector('#needs-count').textContent, /(\\d+) needs? you/.exec(document.querySelector('#overview-sum').textContent)?.[1]].join(" ")`);

try {
  const long = await start("Usage numbers", "md The work is finished and `committed`, but **press \"Update from main\" before you press Finish.** Finish would stop right now, because `main` has changed since this task started. "
    + "A trial merge in a throwaway copy hit conflicts in two files, and both of them are files that a build writes again from the sources, so nothing is lost.");
  const old = await start("An old test run", "md ## Results\\n\\nBoth passed.");
  await ended(long); await ended(old);

  await w.open("overview");
  await b.wait(card(long), 20000); await b.wait(card(old), 20000);
  const said = await b.text(`${card(long)} .what`);
  ok(/^The work is finished and committed, but press "Update from main" before you press Finish\. Finish would stop right now, because main has changed/.test(said) && !/[*`]/.test(said),
    "a card says what the agent said in plain words, with no Markdown marks", said);
  ok(/\w…$/.test(said) && !/bytes/.test(said), "a long one ends at a word with …, and counts no bytes", said);
  ok((await b.text(`${card(old)} .what`)) === "Both passed.", "a heading is passed over for the line that says something", await b.text(`${card(old)} .what`));
  ok((await counts()) === "2 2 2", "the list, the side column and the line under the title count the same", await counts());
  await w.shot("needs-plain.png");

  // -------------------------------------------------------------------------------------------------- put away
  const bell = async (id) => (await get("/api/notices")).notices.filter((n) => n.task_id === id && !n.read).length;
  ok((await bell(old)) === 1, "the bell has the task's unread notice", String(await bell(old)));
  await b.click(`#projects .tarchive[data-task='${old}']`);
  await b.until(`!document.querySelector(${JSON.stringify(card(old))})`, "the archived task to leave the Overview", 10000).catch(() => {});
  ok(!(await shows(card(old))) && await shows(card(long)), "a task the person archives leaves Needs you on the Overview, and the others stay");
  await b.until("document.querySelector('#needs-count').textContent === '1'", "the count to follow", 5000).catch(() => {});
  ok((await counts()) === "1 1 1", "and every count of what waits drops with it", await counts());
  ok((await bell(old)) === 0 && (await bell(long)) === 1, "its notice is read, and the other task's is not", `${await bell(old)} ${await bell(long)}`);
  await w.open("needs");
  await b.wait(card(long, "#needs-list"), 10000);
  ok(!(await shows(card(old, "#needs-list"))), "the Needs you page leaves it out too");

  // ------------------------------------------------------------------- what comes after the archive shows again
  const asks = await start("Asks after it is archived", "sleep 2\nwrite a.txt hello");
  const ends = await start("Ends after it is archived", "sleep 4\nsay slept");
  for (const id of [asks, ends]) await post(`/api/tasks/${id}/archive`, {});
  await b.wait(`${card(asks, "#needs-list")} .need-allow`, 20000).catch(() => {});
  ok(await shows(`${card(asks, "#needs-list")} .need-allow`), "an archived task whose agent asks for something shows, with its Allow");
  await ended(ends);
  await b.wait(card(ends, "#needs-list"), 10000).catch(() => {});
  ok(await shows(card(ends, "#needs-list")), "and so does one whose turn ended after it was archived");
  ok((await get("/api/state")).tasks.filter((t) => [asks, ends].includes(t.id)).every((t) => t.archived_ts > 0), "both are still archived");
  ok((await bell(ends)) === 1, "the bell tells of the turn that ended after the archive", String(await bell(ends)));
} catch (e) { await w.done(e); }
await w.done();
