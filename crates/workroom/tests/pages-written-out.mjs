// seconds: 25
// fits: crates/workroom/src/unseen.rs crates/workroom/web-app/src/lib/unseen.ts crates/workroom/web-app/src/task/Asks.tsx crates/workroom/web-app/src/task/Diff.tsx crates/workroom/web-app/src/lib/Markdown.tsx
// What a person says yes to, or reads before a yes, shows characters that nobody sees written out by name, and says so:
// a request to run a command or to write a file, a task an agent proposes, a task that has not begun, the changes of a
// task, and a note of the memory. A request too long to show whole says that part of it is not shown; one Workroom has no
// name for says what the agent calls it, and what "always" covers.
//   node pages-written-out.mjs WORKROOM [PICTURE-FOLDER]
import { createHash } from "node:crypto";
import path from "node:path";
import { FITS, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-written-out");
const { b, ok, get, post } = w;
const pid = w.project.id;
// Each sign by its number: no such character stands in this file. ASIDE and END turn the order of the letters between them.
const [ASIDE, END, NONE, JOIN] = [0x2067, 0x2069, 0x200b, 0x200d].map((n) => String.fromCodePoint(n));
const FIRE = [0x2764, 0xfe0f, 0x200d, 0x1f525, 0x20, 0x31, 0xfe0f, 0x20e3].map((n) => String.fromCodePoint(n)).join("");
const FAMILY = `${String.fromCodePoint(0x1f469)}${JOIN}${String.fromCodePoint(0x1f4bb)}`;
const SAYS = "This holds characters that don't show; they are written out here.";
const textOf = (sel) => b.evaluate(`document.querySelector(${JSON.stringify(sel)})?.textContent ?? ""`);
const raw = (text) => [ASIDE, END, NONE].some((c) => text.includes(c));

async function starts(title, prompt, kind) {
  const { id } = await post("/api/tasks", { project_id: pid, title, prompt, mode: "ask", ...(kind ? { kind } : {}) });
  await post(`/api/tasks/${id}/start`);
  return id;
}
async function asks(title, prompt, kind) {
  const id = await starts(title, prompt, kind);
  await waitFor(async () => (await get(`/api/tasks/${id}`)).permissions.length, `${title} to ask`, 30000);
  return id;
}
const open = async (id) => { await b.goto(`${w.url}#task-${id}`); await b.wait("#asks .perm-allow", 20000); await b.settle(); };

try {
  const command = await asks("The word count", `bashd count ${NONE}words|touch ${ASIDE}seen${END}.txt ${FAMILY}`);
  const file = await asks("The letter", `askuse Write ${JSON.stringify({ file_path: `le${NONE}tter.md`, content: `Dear ${FAMILY}, hello${ASIDE}\r\nBye` })}`);
  const plain = await asks("A plain one", `askuse Write ${JSON.stringify({ file_path: "plain.md", content: `Dear ${FAMILY} ${FIRE}\r\nBye` })}`);
  const long = await asks("A long one", `bash touch a.txt ${"b".repeat(7000)}`);
  await post("/api/accounts", { id: "other", kind: "acp", label: "Another agent", program: path.join(import.meta.dirname, "fake_acp.py") });
  await post("/api/settings", { key: "agent.kinds", value: "claude,other" });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  const other = await asks("Without a name", `askother Send\\nthe ${ASIDE}list|${JSON.stringify({ title: "Typo on the home page", to: "the printer" })}`, "other");

  const named = await asks("An odd name", `bash to${NONE}uch a.txt`);
  ok((await get(`/api/tasks/${named}`)).permissions[0].prefix === null, "words that hold such a character are not offered for \"always\"");
  const kept = (await get("/api/record?limit=100")).entries.find((e) => e.action === "permission.ask" && e.detail.bytes);
  const whole = `touch a.txt ${"b".repeat(7000)}`;
  ok(kept?.detail.bytes === whole.length && kept.detail.sha256 === createHash("sha256").update(whole).digest("hex"), "the record keeps the length and the checksum of all of a long command", JSON.stringify(kept));

  await w.open("overview");
  for (const at of ["the task's card", "the Overview's card"]) {
    const card = at === "the task's card" ? () => "#asks .ask-card" : (id) => `.need[data-task="${id}"]`;
    const go = async (id) => { if (at === "the task's card") await open(id); else { await b.goto(`${w.url}#overview`); await b.wait(`${card(id)} .need-allow`, 20000); await b.settle(); } };
    await go(command);
    const pre = await textOf(`${card(command)} pre`);
    ok(pre.startsWith("$ touch <U+2067>seen<U+2069>.txt") && pre.includes("<U+200D>") && !raw(pre), `${at}: a command reads to its last character`, pre);
    const whole = await textOf(card(command));
    ok(whole.includes(SAYS) && /count <U\+200B>words/i.test(whole) && !raw(whole), `${at}: and says that something is written out, in the agent's reason too`, whole);
    await go(file);
    const text = await textOf(`${card(file)} pre`);
    ok(text.startsWith("le<U+200B>tter.md") && text.includes(`Dear ${FAMILY}, hello<U+2067>`) && !text.includes("U+000D") && !raw(text), `${at}: a file's path and text too, and a picture stays one`, text);
    await go(plain);
    ok(!(await textOf(card(plain))).includes(SAYS) && (await textOf(`${card(plain)} pre`)).includes(`${FAMILY} ${FIRE}`), `${at}: nothing is said where nothing is hidden`, await textOf(card(plain)));
    ok(!(await b.evaluate(`!!document.querySelector('${card(plain)} [data-cut]')`)), `${at}: and nothing is said of its length`);
    await go(long);
    ok(await b.evaluate(`document.querySelector('${card(long)} [data-cut]')?.checkVisibility() ?? false`) && /part of it is not shown here/.test(await textOf(`${card(long)} [data-cut]`)), `${at}: a command longer than is shown says so, beside what is folded`, await textOf(card(long)));
    await go(other);
    const named = await textOf(card(other));
    ok(named.includes("something Workroom has no name for") && named.includes("The agent calls it: Send the <U+2067>list") && named.includes(SAYS) && named.includes('"title": "Typo on the home page"') && named.includes('"to": "the printer"'), `${at}: a request without a name says what the agent calls it, in one run, apart from what it holds`, named);
    ok(/covers every request Workroom has no name for/.test(named), `${at}: and what "always" covers`, named);
  }
  const reason = await asks("Only its reason", `bashd count ${NONE}words|touch plain.txt`);
  await open(reason);
  ok((await textOf("#asks")).includes(SAYS), "a command's reason alone that holds such a character says so too", await textOf("#asks"));
  const line = await asks("A line that keeps asking", `bash cargo test; bash -c "echo ${ASIDE}b"`);
  await open(line); await b.click("#asks .perm-more"); await b.settle();
  const about = await textOf("#asks .perm-about");
  ok(about.includes("<U+2067>b") && !raw(about), "what a line keeps asking for is written out", about);
  const choice = await starts("A choice", `ask Which one?|Left|Ri${NONE}ght`);
  await b.goto(`${w.url}#task-${choice}`); await b.wait("#asks .q-option", 20000);
  const choices = await textOf("#asks");
  ok(choices.includes("Ri<U+200B>ght") && choices.includes(SAYS), "so are the answers to pick", choices);
  await open(other);
  await b.click("#asks .perm-more"); await b.click("#asks .perm-always");
  await b.until("/Do things Workroom has no name for/.test(document.querySelector('#d-allowed')?.textContent ?? '')", "the answer in the task's list of what is always allowed", 15000);
  ok(await b.evaluate("!!document.querySelector('#d-allowed [data-rule] button')"), "such an \"always\" stands in the task's details, with a button to take it back");

  for (const [width, height] of [[1280, 800], [390, 664]]) {
    await b.viewport(width, height); await open(command);
    ok(await b.evaluate(FITS), `${width} px: the card runs nothing off the side`);
    await w.shot(`written-out-${width}.png`);
    await open(long); await w.shot(`written-out-long-${width}.png`);
  }
  await b.viewport(1280, 800);

  // What an agent proposes, a task that has not begun, and a note of the memory.
  await starts("Where ideas come from", `wr propose_task ${JSON.stringify({ title: `Read the ${ASIDE}list`, prompt: `Read [the list](https://example.org/${NONE}a) and **sum${ASIDE}** it. &#x202E;` })}\nwr memory_write ${JSON.stringify({ name: "prices.md", text: `# Prices\n\nThey${ASIDE} go up. See [all](MEMORY.md) and [more](else.md).\n\n[hidden]: https://example.org "words"\n` })}\nwr memory_write ${JSON.stringify({ name: "MEMORY.md", text: "- [Prices](prices.md)\n" })}`);
  await waitFor(async () => (await get("/api/state")).proposals.length, "the proposal");
  await b.goto(`${w.url}#needs`); await b.wait("#needs-list .proposal", 20000);
  const idea = await textOf("#needs-list .proposal");
  ok(["Read the <U+2067>list", "sum<U+2067>", "<U+202E>", "<U+200B>", SAYS].every((x) => idea.includes(x)) && !raw(idea), "a proposed task shows its title and its words whole", idea);
  const { id: waits } = await post("/api/tasks", { project_id: pid, title: "Not begun", prompt: `Sort${NONE} the list` });
  await b.goto(`${w.url}#task-${waits}`); await b.wait("#stream .prompt-preview", 20000);
  const text = await textOf("#stream .prompt-preview");
  ok(text.includes("Sort<U+200B> the list") && text.includes(SAYS), "so does a task that waits to begin", text);
  await waitFor(async () => (await get(`/api/projects/${pid}/memory`)).files.length === 2, "the notes");
  await b.goto(`${w.url}#project/${pid}`); await b.click('#pp-memory [data-memory="prices.md"]'); await b.wait("#pp-memory-read .md", 10000);
  const note = await textOf("#pp-memory-read");
  ok(["They<U+2067> go up", "more (else.md)", '[hidden]: https://example.org "words"', SAYS].every((x) => note.includes(x)) && !note.includes("(MEMORY.md)"), "a note shows all it holds, but for where a link leads that opens here", note);

  // The changes, read before Finish.
  const made = await starts("Writes it", `writenow odd${ASIDE}.txt one${ASIDE}two`);
  await waitFor(async () => (await get(`/api/tasks/${made}`)).task.state === "idle", "the change");
  await b.goto(`${w.url}#task-${made}`); await b.click('#tabs [data-tab="changes"]'); await b.wait("#diff [data-line]", 20000);
  const diff = await textOf("#diff");
  ok(diff.includes("+one<U+2067>two") && diff.includes(SAYS) && !raw(diff), "so do the changes", diff);
  const files = await textOf("#rv-files");
  ok(files.includes("odd<U+2067>.txt") && !raw(files), "and the list of the files beside them", files);
  await w.shot("written-out-changes.png");
} catch (e) { await w.done(e); }
await w.done();
