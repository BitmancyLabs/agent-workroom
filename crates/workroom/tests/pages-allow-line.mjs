// seconds: 14
// "Always allow" on a line in which several commands need a yes: a box for each, one press for all of them, and one can
// be left out. A command no words can cover is named. The same at every window size, and from the Overview's card.
//   node pages-allow-line.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-allow-line");
const { b, ok, get, post } = w;
const asks = (id, command) => waitFor(async () => (await get(`/api/tasks/${id}`)).permissions.find((p) => p.input.command === command), `${command} to be asked about`, 30000);
const boxes = () => b.evaluate(`[...document.querySelectorAll("#asks .perm-prefix")].map((i) => i.value)`);
const about = () => b.text("#asks .perm-about");
const task = async (title, ...lines) => {
  const { id } = await post("/api/tasks", { project_id: w.project.id, title, prompt: lines.map((l) => `bash ${l}`).join("\n"), mode: "ask" });
  await post(`/api/tasks/${id}/start`);
  await asks(id, lines[0]);
  return id;
};
const rules = async (id) => (await get(`/api/tasks/${id}`)).task_rules.map((r) => r.prefix);

try {
  const lines = ["touch one.txt && mkdir two; ls", "touch three.txt && mkdir four && sh -c 'echo x'", "rm a && cp README.md b && true"];
  const id = await task("Lines", ...lines);
  await b.viewport(1280, 900, false);
  await b.goto(`${w.url}#task-${id}`);
  await b.wait("#asks .perm-more", 30000);
  await b.click("#asks .perm-more"); await b.wait("#asks .perm-leave", 5000);
  ok((await boxes()).join("|") === "touch one.txt|mkdir two" || (await boxes()).join("|") === "touch|mkdir two", "each command that needs a yes has a box with its words", (await boxes()).join("|"));
  ok(/It goes ahead by itself once/.test(await about()), "the card says what allowing them all does", await about());
  for (const [width, height, phone] of [[1280, 900], [950, 865], [710, 860], [390, 844, true]]) {
    await b.viewport(width, height, !!phone); await b.reload(); await b.wait("#asks .perm-more", 10000); await b.click("#asks .perm-more"); await b.wait("#asks .perm-leave", 5000); await b.settle();
    const fits = await b.evaluate(`(() => { const c = document.querySelector("#asks .ask-card").getBoundingClientRect(); return [...document.querySelectorAll("#asks .always-row input, #asks .always-row button")].every((e) => { const r = e.getBoundingClientRect(); return r.width > 40 && r.left >= c.left && r.right <= c.right && r.right <= innerWidth; }); })()`);
    ok(fits, `${width} wide: every box and button is whole in the card`);
    if (width === 1280) await w.shot("allow-line-1280.png");
    if (phone) await w.shot("allow-line-phone.png");
  }
  await b.viewport(1280, 900, false); await b.reload(); await b.wait("#asks .perm-more", 10000); await b.click("#asks .perm-more"); await b.wait("#asks .perm-leave", 5000);
  await b.click("#asks .perm-always");
  await asks(id, lines[1]);
  const given = await rules(id);
  ok(given.length === 2 && given.some((r) => r.startsWith("touch")) && given.some((r) => r.startsWith("mkdir")), "one press allows them all", given.join("|"));
  await b.until(`/from now on for "touch[^"]*", "mkdir[^"]*" for the rest of this task/.test([...document.querySelectorAll("#stream .step-tag")].map((s) => s.textContent).join())`, "the conversation to say what was allowed", 10000);

  await b.until(`/sh -c/.test(document.querySelector("#asks")?.innerText ?? "")`, "the line with a shell in it", 10000);
  await b.click("#asks .perm-more"); await b.wait("#asks .always-row:not([hidden]) .perm-about", 5000);
  ok(/This line keeps asking/.test(await about()) && /sh -c/.test(await about()) && (await boxes()).join("|") === "mkdir four", "a command no words can cover is named, and what is allowed already is not offered again", `${await about()} ${(await boxes()).join("|")}`);
  await b.click("#asks .perm-allow");

  // One left out: only the other is allowed, and the card says the line keeps asking.
  await asks(id, lines[2]);
  await b.until(`/cp README/.test(document.querySelector("#asks")?.innerText ?? "")`, "the third line", 10000);
  await b.click("#asks .perm-more"); await b.wait("#asks .perm-leave", 5000);
  await b.click("#asks .perm-leave");
  ok((await boxes()).length === 1 && (await boxes())[0].startsWith("cp") && /for what you left out/.test(await about()), "Leave out takes its box away and says the line keeps asking", `${(await boxes()).join("|")} ${await about()}`);
  await b.click("#asks .perm-always");
  await waitFor(async () => { const v = await get(`/api/tasks/${id}`); return !v.permissions.length && v.turns.at(-1)?.state === "done"; }, "the turn to end", 30000);
  const now = await rules(id);
  ok(now.some((r) => r.startsWith("cp")) && !now.some((r) => r.startsWith("rm")), "what was left out is not allowed", now.join("|"));
  const said = await get(`/api/record?task=${id}&limit=60`);
  ok(/"prefixes":\["touch/.test(JSON.stringify(said)), "the record holds the words of the one answer");

  // From the Overview: one button for all of them; none when the line would ask again.
  const over = await task("From the Overview", "touch five.txt && mkdir six");
  const stays = await task("Keeps asking", "touch seven.txt && sh -c 'echo x'");
  await b.evaluate("location.hash = 'overview'");
  const [all, none] = [await asks(over, "touch five.txt && mkdir six"), await asks(stays, "touch seven.txt && sh -c 'echo x'")];
  for (const p of [all, none]) await b.wait(`.need[data-perm="${p.id}"] .need-allow`, 15000);
  ok(await b.evaluate(`document.querySelector('.need[data-perm="${all.id}"] .need-always')?.innerText === "Always allow these" && /starts with “touch[^”]*” or “mkdir six”/.test(document.querySelector('.need[data-perm="${all.id}"] .need-words')?.innerText) && !document.querySelector('.need[data-perm="${none.id}"] .need-always')`), "the Overview offers them all in one button, and none where the line would ask again");
  await w.shot("allow-line-overview.png");
  await b.click(`.need[data-perm="${all.id}"] .need-always`);
  await waitFor(async () => (await rules(over)).length === 2, "both to be allowed", 10000);
  ok(true, "the Overview's button allows both");
  await post(`/api/permissions/${none.id}/answer`, { decision: "deny" });
} catch (e) { await w.done(e); }
await w.done();
