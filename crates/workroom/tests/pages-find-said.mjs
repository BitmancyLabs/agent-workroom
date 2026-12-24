// seconds: 35
// fits: crates/workroom/src/engine/find_said.rs crates/workroom/web-app/src/lib/findSaid.ts crates/workroom/web-app/src/shell/Jump.tsx
// fits: crates/workroom/web-app/src/shell/places.tsx crates/workroom/web-app/src/shell/stageDot.ts crates/workroom/web-app/src/task/showPlace.ts
// fits: crates/workroom/web-app/src/lib/theme.ts crates/workroom/web-app/src/lib/openTask.ts
// Ctrl K finds what was said: a word the person wrote, one an agent said, in a quick chat and in an archived, finished
// task, with the task's title, who said it and the word marked. % and _ are signs like any other, and with no match it says
// so. A task's own text is found where no message says it: one never started, one that waits for another, one whose
// workflow started its agent. An answer that comes late does not replace a newer one's. Choosing a place, with the keyboard alone too, opens the
// conversation there and marks it for a moment, also where a long conversation is not read that far back. Every page of the
// side column is found by its name, and so is the change between light and dark. What was
// said in another organization is found with that one open, and not before, on a phone too, whose box finds the same.
//   node pages-find-said.mjs WORKROOM [PICTURE-FOLDER]
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import { git, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-find-said");
const { b, ok, get, post } = w;
const CODES = { Enter: 13, Escape: 27, ArrowUp: 38, ArrowDown: 40, k: 75 };
// A key pressed as a person presses it: the browser makes the events.
const press = async (key, ctrl = false) => {
  const how = { key, code: key === "k" ? "KeyK" : key, modifiers: ctrl ? 2 : 0, windowsVirtualKeyCode: CODES[key] };
  await b.send("Input.dispatchKeyEvent", { type: "rawKeyDown", ...how });
  await b.send("Input.dispatchKeyEvent", { type: "keyUp", ...how });
  // Enter opens a place, whose mark fades: settling would wait until it is gone.
  if (key !== "Enter") await b.settle();
};
const choose = (css) => b.evaluate(`document.querySelector(${JSON.stringify(css)}).click()`);
const answered = () => b.until("document.querySelector('#jump-menu [data-found]')?.dataset.found === 'found'", "the conversations to be searched", 10000);
const rows = (inside = "#jump-menu") => b.evaluate(`[...document.querySelectorAll('${inside} [data-said]')].map((e) => ({ words: e.innerText, mark: e.querySelector('mark')?.innerText, entry: e.dataset.said, task: e.dataset.task }))`);
const search = async (words) => { await b.type("#jump", words); await answered(); return rows(); };
// The place is in the conversation's window and in the browser's (a phone's page scrolls, not the conversation), and marked.
const shownAt = (words) => b.until(`(() => { const e = document.querySelector('#stream .found-place'), box = document.querySelector('#stream');
  if (!e || !e.innerText.includes(${JSON.stringify(words)})) return false;
  const r = e.getBoundingClientRect(), s = box.getBoundingClientRect(); return r.bottom > Math.max(s.top, 0) && r.top < Math.min(s.bottom, innerHeight); })()`, `“${words}” shown in the conversation`, 10000).then(() => true, () => false);
const seen = () => b.evaluate(`(() => { const e = document.querySelector('.found-place'), box = document.querySelector('#stream');
  return JSON.stringify({ on: document.activeElement?.outerHTML.slice(0, 90), at: location.hash, scroll: [box.scrollTop, box.scrollHeight, box.clientHeight],
    menu: document.querySelector('#jump-menu')?.innerText.slice(0, 200), found: e?.innerText.slice(0, 60), place: e && [e.getBoundingClientRect().top, e.getBoundingClientRect().bottom] }); })()`);

try {
  const done = async (path, body) => {
    const t = await post(path, body);
    if (path === "/api/tasks") await post(`/api/tasks/${t.id}/start`);
    await waitFor(async () => { const v = await get(`/api/tasks/${t.id}`); return v.task.state === "idle" && v.turns.length > 0; }, `the first turn of “${body.title}”`);
    return t.id;
  };
  const task = (title, prompt) => done("/api/tasks", { project_id: w.project.id, title, prompt });
  const filler = Array.from({ length: 40 }, (_, i) => `say Line ${i} of the notes.`).join("\n");
  const [site, old, chat] = await Promise.all([
    task("Spring site", `Think of the walrus poster.\nsay The heron banner is ready.\n${filler}\nsay It is 100% done, see my_file.`),
    task("Winter site", "writenow leaflet.txt otter\nsay The otter leaflet is printed."),
    done("/api/chats", { title: "Short question", prompt: "say A magpie steals nothing." }),
  ]);
  await post(`/api/tasks/${old}/merge`, { head: (await get(`/api/tasks/${old}/diff`)).head });
  await post(`/api/tasks/${old}/archive`, { archived: true });
  await b.viewport(1280, 800, false);
  await w.open("overview");

  // ------------------------------------------------------------------------------------------ who said it, and where
  let got = await search("WALRUS poster");
  ok(got.length === 1 && /^Spring site/.test(got[0].words) && /You:/.test(got[0].words) && got[0].mark === "walrus poster",
    "a word the person wrote is found in any letter case, with the task's title, who said it, and the words marked", JSON.stringify(got));
  ok(/No task or command matches/.test(await b.text("#jump-menu")), "what matches by its title is said apart from what was said");
  await w.shot("found-in-conversations.png");
  got = await search("heron banner");
  const agent = got.find((r) => !/You:/.test(r.words));
  ok(got.length === 2 && agent?.mark === "heron banner" && /(just now|min ago)/.test(agent.words), "a word an agent said is found, with when", JSON.stringify(got));
  got = await search("otter leaflet");
  const kept = (await get("/api/state")).tasks.find((t) => t.id === old);
  ok(got.length === 2 && got.every((r) => r.task === String(old)) && kept.archived_ts > 0 && kept.state === "merged",
    "in a finished and archived task too", JSON.stringify([kept.state, kept.archived_ts, got]));
  got = await search("magpie steals");
  ok(got.length === 2 && got.every((r) => r.task === String(chat)), "and in a quick chat", JSON.stringify(got));
  got = await search("of the notes");
  ok(got.length === 3 && got.every((r) => r.task === String(site)), "a long conversation gives a few places, not all", `${got.length}`);
  got = await search("Spring");
  ok(await b.evaluate("document.querySelector('#jump-menu .jump-item.on').dataset.task") === String(site) && !got.length, "a task's title is found first, as before", await b.text("#jump-menu"));

  // How many were found is said by a line that is read out, which is none of the things to choose.
  const status = () => b.evaluate("(() => { const e = document.querySelector('#jump-menu [data-found]'); return { words: e.innerText.trim(), role: e.getAttribute('role'), inside: !!e.closest('[role=listbox]') }; })()");
  await search("of the notes");
  let line = await status();
  ok(line.words === "3 places found in conversations." && line.role === "status" && !line.inside && await b.evaluate("document.querySelectorAll('#' + document.querySelector('#jump').getAttribute('aria-controls') + '[role=listbox] [role=option]').length > 2"),
    "how many places were found is said, outside the list", JSON.stringify(line));

  // ------------------------------------------------------------------------------------------ a task's own text
  await post("/api/orgs/default/workflows", { text: [
    "schema: 1", "id: letters", "name: Letters", "start: todo", "", "steps:",
    "  - id: todo", "    name: To do", "    category: backlog",
    "  - id: build", "    name: Writing", "    category: active", "    on:", "      enter: [start_agent]", "    outcomes:", "      done: done",
    "  - id: done", "    name: Done", "    category: done", "",
  ].join("\n") });
  const made = async (title, prompt, more = {}) => (await post("/api/tasks", { project_id: w.project.id, title, prompt, ...more })).id;
  const never = await made("Not begun", "Describe the badger sett.");
  const waits = await made("Later on", "Then the badger fence.", { after: [never] });
  const flow = await made("By its workflow", "say The gate is oiled.\nThe badger gate squeaks.", { workflow: "letters" });
  ok((await get(`/api/tasks/${waits}`)).task.state === "new", "a task waits for another");
  await post(`/api/tasks/${flow}/move`, { step: "build", message: "Mind the hedgehog under it." });
  await waitFor(async () => { const v = await get(`/api/tasks/${flow}`); return v.task.state === "idle" && v.turns.length > 0; }, "the workflow's agent to be done");
  got = await search("the badger");
  ok(got.length === 3 && got.every((r) => /You:/.test(r.words)) && [never, waits, flow].every((t) => got.filter((r) => r.task === String(t)).length === 1),
    "the text of a task never started, of one that waits and of one in a workflow is found, once each, as the person's", JSON.stringify(got));
  for (const [t, words, what] of [[never, "Describe the badger sett.", "never started"], [waits, "Then the badger fence.", "that waits"], [flow, "The badger gate squeaks.", "in a workflow"]]) {
    await search("the badger"); await choose(`#jump-menu [data-said][data-task="${t}"]`);
    ok(await shownAt(words) && await b.evaluate("location.hash") === `#task-${t}`, `choosing it opens a task ${what} where that text shows`, await seen());
  }
  got = await search("hedgehog");
  await choose("#jump-menu [data-said]");
  ok(got.length === 1 && /You: Mind the/.test(got[0].words) && await shownAt("Mind the hedgehog"), "what the person wrote with a move is found as theirs, and shown", JSON.stringify([got, await seen()]));

  // ------------------------------------------------------------------------------------------ no match, and signs
  got = await search("zebra crossing");
  ok(!got.length && /No task or command matches "zebra crossing"[\s\S]*Nobody said it in a conversation/.test(await b.text("#jump-menu")), "with no match it says so, of both", await b.text("#jump-menu"));
  ok((await search("0% done")).every((r) => r.mark === "0% done") && (await rows()).length === 2 && !(await search("1%0")).length, "% is a sign to find, not any letters");
  ok((await search("my_file")).length === 2 && !(await search("my_f_le")).length, "and so is _");

  // ------------------------------------------------------------------------------------------ an answer that comes late
  // The first words' answer is held back until the second words' is shown.
  await b.evaluate(`(() => { const real = window.__fetch = window.fetch; window.__asked = []; window.fetch = (url, ...more) => {
    if (!String(url).includes('/api/find')) return real(url, ...more);
    window.__asked.push(String(url));
    const answer = real(url, ...more);
    return String(url).includes('heron') ? answer.then((r) => new Promise((go) => { window.__late = () => go(r); })) : answer; }; })()`);
  await b.type("#jump", "heron banner"); await b.until("!!window.__late", "the first words to be asked for", 10000);
  await search("magpie steals");
  await b.evaluate("window.__late()"); await b.settle(); await b.settle();
  got = await rows();
  ok(got.length === 2 && got.every((r) => r.mark === "magpie steals"), "an older answer that arrives late does not replace the newer one", JSON.stringify(got));
  await b.type("#jump", "");
  // Typed within one task of the browser, so no pause can fall between two of them, however slow the machine is.
  await b.evaluate(`(() => { window.__asked = []; const el = document.querySelector('#jump'), set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
    for (const words of ['ot', 'otte', 'otter l', 'otter leaf']) { set.call(el, words); el.dispatchEvent(new Event('input', { bubbles: true })); } })()`);
  await answered();
  const asked = await b.evaluate("window.__asked");
  ok(asked.length === 1 && /[?&]q=otter%20leaf(&|$)/.test(asked[0]), "while a person types on, not each letter is asked for", asked.join(" "));
  // Each search names its page and has a higher number than the one before, by which the server ends the older one.
  await b.type("#jump", "magpie"); await answered();
  const [one, two] = (await b.evaluate("window.__asked")).map((u) => new URLSearchParams(u.split("?")[1]));
  ok(one.get("page")?.length > 8 && one.get("page") === two.get("page") && Number(two.get("n")) > Number(one.get("n")), "a page's searches are numbered under its own name", `${one} ${two}`);
  await b.type("#jump", ""); await press("Escape"); await b.evaluate("window.fetch = window.__fetch");

  // ------------------------------------------------------------------------------------------ the keyboard alone
  await b.evaluate("document.activeElement?.blur()");
  await press("k", true);
  await b.send("Input.insertText", { text: "heron banner" }); await answered();
  got = await rows();
  const mine = got.findIndex((r) => !/You:/.test(r.words));
  for (let i = 0; i < mine; i++) await press("ArrowDown");
  ok(await b.evaluate("document.querySelector('#jump-menu .jump-item.on')?.dataset.said === document.querySelector('#' + document.querySelector('#jump').getAttribute('aria-activedescendant'))?.dataset.said")
    && await b.evaluate("document.querySelector('#jump-menu .jump-item.on')?.dataset.said") === got[mine].entry, "the arrow keys go on into what was said");
  await press("Enter");
  ok(await shownAt("The heron banner is ready.") && await b.evaluate("location.hash") === `#task-${site}`, "Enter opens the conversation at that place and marks it", await seen());
  const words = await b.evaluate("!('highlights' in CSS) || [...(CSS.highlights.get('found-words') ?? [])].map((r) => r.toString()).join()");
  ok(words === true || words === "heron banner", "the words themselves are marked in it", String(words));
  ok(await b.evaluate("(() => { const e = document.querySelector('#stream'); return e.scrollHeight - e.scrollTop - e.clientHeight > 200; })()"), "which is far from its end");
  ok(await b.evaluate("document.activeElement?.matches('#stream [data-entry]')"), "and the keyboard is there");
  await w.shot("shown-in-the-conversation.png");
  await b.until("!document.querySelector('.found-place')", "the mark to go", 10000);
  ok(await b.evaluate("!('highlights' in CSS) || CSS.highlights.size === 0"), "the mark goes by itself");
  // The conversation that is open already goes to another place of its own.
  got = await search("walrus poster"); await press("Enter");
  ok(await shownAt("walrus poster"), "from the open task, another place in it is shown", await seen());

  // ------------------------------------------------------------------------------------------ a long conversation
  await w.restart((home) => execFileSync("python3", ["-c", `import sqlite3, sys
con = sqlite3.connect(sys.argv[1], timeout=20)
con.executemany("INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (1, ?, 0, 'status', '{}')", [(int(sys.argv[2]),)] * 3100)
con.commit()`, `${home}/workroom.db`, String(site)]));
  // The page is loaded afresh, so it has no conversation from before.
  await w.open("overview"); await b.reload();
  await search("heron banner");
  await choose(`#jump-menu [data-said="${agent.entry}"]`);
  ok(await shownAt("The heron banner is ready.") && await b.evaluate("!!document.querySelector('#early-end')"), "a place before what is read of a long conversation is read and shown too", await seen());

  ok(await b.evaluate("document.querySelector('.found-place, [data-entry]:focus').closest('[aria-live]').getAttribute('aria-live') === 'off' && document.querySelector('#stream').getAttribute('aria-live') === 'polite'"),
    "that part is not read out as something new");

  // ------------------------------------------------------------------------------------------ every page, light and dark
  await w.open("overview");
  const pages = await b.evaluate("[...document.querySelectorAll('#side .nav-item[data-view]')].map((e) => [e.dataset.view, e.querySelector('span').innerText.trim()])");
  await b.tap("#corner-more"); await b.wait("[data-slot=dropdown-menu-content] [data-view]", 5000);
  pages.push(...await b.evaluate("[...document.querySelectorAll('[data-slot=dropdown-menu-content] [data-view]')].map((e) => [e.dataset.view, e.innerText.trim()])"));
  await press("Escape"); await b.gone("[data-slot=dropdown-menu-content]");
  const missing = [];
  for (const [view, words] of pages) {
    await b.type("#jump", words.toLowerCase());
    const first = await b.evaluate("document.querySelector('#jump-menu [data-command]')?.dataset.command");
    if (first === words) await b.click(`#jump-menu [data-command="${words}"]`);
    if (first !== words || !(await b.until(`location.hash === "#${view}" && !document.querySelector("#view-${view}").hidden`, words, 5000).then(() => true, () => false))) missing.push(`${words}: ${first}`);
  }
  ok(pages.length >= 13 && !missing.length, `each of the ${pages.length} pages of the side column is found by its name and opens`, missing.join(", "));
  await b.type("#jump", "usage");
  ok(await b.evaluate("document.querySelector('#jump-menu .jump-item.on')?.dataset.command") === "Usage and budgets", "“usage” finds Usage and budgets");
  const dark = () => b.evaluate("document.documentElement.classList.contains('dark')");
  const was = await dark();
  await b.type("#jump", was ? "light" : "dark"); await press("Enter");
  await b.settle();
  const turned = await dark();
  await b.type("#jump", was ? "dark" : "light"); await press("Enter"); await b.settle();
  ok(turned === !was && await dark() === was, "light and dark are changed from there, and back");

  // ------------------------------------------------------------------------------------------ another organization
  // A task with the title and the words of one that is here already, in a project of another organization.
  const dir = `${w.base}/letters`;
  fs.mkdirSync(dir); git(dir, "init", "-q", "-b", "main"); fs.writeFileSync(`${dir}/README.md`, "# letters\n"); git(dir, "add", "-A"); git(dir, "commit", "-q", "-m", "first");
  const letters = await post("/api/projects", { path: dir });
  await post("/api/orgs", { name: "Night shift" });
  await post(`/api/projects/${letters.id}/settings`, { key: "org", value: "night-shift" });
  const twin = await made("Not begun", "say A nightjar calls.\nDescribe the badger sett.", { project_id: letters.id });
  await post(`/api/tasks/${twin}/start`);
  await waitFor(async () => (await get(`/api/tasks/${twin}`)).turns.length > 0, "the other organization's task to start");
  const open = async (org) => { await b.evaluate(`localStorage.setItem('workroom.org', '${org}')`); await w.open("overview"); await b.evaluate("location.reload()"); await b.wait("#org-switch", 10000); };
  await open("default");
  got = await search("badger sett");
  ok(got.length === 1 && got[0].task === String(never) && got[0].words.includes(`#${never}`), "what was said in another organization is not found", JSON.stringify(got));
  got = await search("nightjar");
  ok(!got.length && /Nobody said it in a conversation of this organization/.test(await b.text("#jump-menu")), "and with nothing found it says where it looked", await b.text("#jump-menu"));
  await open("night-shift");
  got = await search("badger sett");
  ok(got.length === 1 && got[0].task === String(twin) && /letters · #/.test(got[0].words), "with that organization open it is, and nothing of the first", JSON.stringify(got));
  // The server says no more than the page: asked for one organization, it looks at that one's alone.
  const given = async (q, org) => (await get(`/api/find?q=${encodeURIComponent(q)}${org ? `&org=${org}` : ""}`)).hits.map((h) => h.task);
  const [first, second, both] = [await given("badger sett", "default"), await given("badger sett", "night-shift"), await given("badger sett")];
  ok(String(first) === String(never) && new Set(second).size === 1 && second[0] === twin && both.includes(never) && both.includes(twin) && !(await given("nightjar", "default")).length && (await given("nightjar", "night-shift")).length > 0,
    "asked for one organization, the server gives nothing of the other, of a task's own text and of what was said", JSON.stringify([first, second, both]));
  ok(String(await given("badger sett", "nowhere")) === String(first), "asked for one that is not there any more, it gives the built-in one's, as a page left open on it needs");
  await open("default");

  // In a small window, beside the side column, the menu ends inside the window.
  await b.viewport(710, 865, false); await search("badger sett");
  ok(await b.evaluate("(() => { const r = document.querySelector('#jump-menu').getBoundingClientRect(); return r.width > 300 && r.left >= 0 && r.right <= innerWidth; })()"), "in a small window nothing of the menu is cut off");
  await w.shot("found-in-a-small-window.png");

  // ------------------------------------------------------------------------------------------ a phone
  await b.viewport(390, 844);
  await w.open("overview");
  await b.click("#tab-more"); await b.wait("#more-find", 5000);
  ok(await b.evaluate("(() => { const e = document.querySelector('#more-find'); return /what was said/.test(e.placeholder) && /what was said/.test(e.getAttribute('aria-label')); })()"), "a phone's box says that it finds what was said");
  await b.type("#more-find", "badger sett"); await b.wait(`#more-found [data-said][data-task="${never}"]`, 10000);
  got = await rows("#more-found");
  ok(got.length === 1 && got[0].task === String(never) && await w.fits(), "there too only what the open organization holds is found", JSON.stringify(got));
  await b.type("#more-find", "heron banner"); await b.wait(`#more-found [data-said="${agent.entry}"]`, 10000);
  await w.shot("found-on-a-phone.png");
  await choose(`#more-found [data-said="${agent.entry}"]`);
  ok(await shownAt("The heron banner is ready.") && await b.evaluate(`location.hash === "#task-${site}"`), "a phone's box finds what was said too, and choosing it brings the place into view", await seen());
  await b.gone("#more-find", 10000); await b.settle();
  ok(await b.evaluate(`document.activeElement?.dataset.entry === "${agent.entry}"`), "with the side column closed the keyboard is at the place", await seen());
  await w.done();
} catch (e) { await w.done(e); }
