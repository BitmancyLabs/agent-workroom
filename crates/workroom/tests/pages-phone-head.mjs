// seconds: 30
// fits: crates/workroom/web-app/src/chat/barFit.ts crates/workroom/web-app/src/views/GettingStarted.tsx crates/workroom/web-app/src/ui.css
// What a person reads first on a phone: a task's title over its state and buttons (with the longest of them: a request, no
// sandbox, a message held), the reply box's menus with no word cut, and the steps of Get started in the page's own frames.
// Then small things of other pages at their widths: a gap, a margin, initials, a hint that fits.
//   node pages-phone-head.mjs WORKROOM [PICTURE-FOLDER]
import { FITS, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-phone-head");
const { b, ok, get, post, turn } = w;
const pid = w.project.id, PHONES = [[320, 640], [390, 844]];
const SHORT = "Let people pay with a gift card", LONG = "Write the spring letter to the neighbours about the garden, the fence and the summer party in the street";

// Run in the page: how much of the title shows, which of the head's buttons a finger reaches, and the menus whose word is cut.
const HEAD = `(() => {
  const title = document.querySelector("#t-title"), box = title.getBoundingClientRect(), text = title.firstChild, range = document.createRange();
  let read = 0;
  for (let i = 0; i < text.length; i++) {
    range.setStart(text, i); range.setEnd(text, i + 1); const r = range.getBoundingClientRect();
    if (r.right <= box.right + 1 && r.bottom <= box.bottom + 2) read++; else break;
  }
  const reached = (e) => { const r = e.getBoundingClientRect(), at = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
    return r.left >= 0 && r.right <= innerWidth && r.width > 0 && (e === at || e.contains(at)); };
  const buttons = [...document.querySelectorAll(".task-head button")].filter((e) => e.checkVisibility());
  const state = document.querySelector("#t-state"), words = [...document.querySelectorAll("#composer .cm-bar .cm-tb span")].filter((e) => e.checkVisibility());
  return { read, of: text.length, lines: Math.round(box.height / parseFloat(getComputedStyle(title).lineHeight)), high: document.querySelector(".task-head").offsetHeight,
    buttons: buttons.map((e) => e.id || e.dataset.view), away: buttons.filter((e) => !reached(e)).map((e) => e.id || e.dataset.view),
    state: state.checkVisibility() && state.scrollWidth <= state.clientWidth && reached(state), names: ["#t-meta", "#t-key"].map((s) => document.querySelector(s)).filter((e) => e.checkVisibility()).map((e) => e.innerText).join(" | "),
    bar: [...document.querySelectorAll("#composer .cm-bar button")].map((e) => e.id), past: [...document.querySelectorAll("#composer .cm-bar button")].filter((e) => e.getBoundingClientRect().right > document.querySelector("#composer .cm-bar").getBoundingClientRect().right + 1).map((e) => e.id),
    cut: words.filter((e) => e.scrollWidth > e.clientWidth).map((e) => e.textContent), menus: ["cm-mode", "cm-agent", "cm-model"].map((id) => document.getElementById(id).getAttribute("aria-label")) };
})()`;
const open = async (id) => { await b.goto(`${w.url}#task-${id}`); await b.reload(); await b.wait(`#t-key[data-id="${id}"]`, 20000); await b.wait("#cm-model", 20000); await b.settle(); };
const idle = async (id) => (await get(`/api/tasks/${id}`)).task.state === "idle";
const made = async (title, prompt) => { const { id } = await post("/api/tasks", { project_id: pid, title, prompt, mode: "ask" }); await post(`/api/tasks/${id}/start`); return id; };

try {
  // ---------------------------------------------------------------------------------------------- Get started
  for (const [width, height] of [...PHONES, [1280, 900]]) {
    await b.viewport(width, height, width < 641); await b.goto(`${w.url}#overview`); await b.wait("#getting-started [data-step=task] button", 20000); await b.settle();
    const card = await b.evaluate(`(() => { const q = (s) => document.querySelector("#getting-started" + s), of = (e) => getComputedStyle(e);
      const steps = [...document.querySelectorAll("#getting-started [data-step]")];
      return { frame: of(q("")).borderTopColor, steps: steps.map((e) => of(e).borderTopColor), marks: steps.filter((e) => e.dataset.done === "no").map((e) => of(e.firstElementChild).borderTopColor), indent: steps[0].getBoundingClientRect().left - q(" h2").getBoundingClientRect().left,
        words: q(" [data-step=task] > span + span").getBoundingClientRect().width }; })()`);
    ok([...card.steps, ...card.marks].every((c) => c === card.frame) && card.indent === 0, `${width} wide: the steps of Get started have the card's own frame and no indent`, JSON.stringify(card));
    const done = await b.evaluate(`(() => { const c = getComputedStyle(document.querySelector("#getting-started [data-done=yes] > span")); return [c.backgroundColor, c.borderTopColor, c.color]; })()`);
    ok(done[0] === done[1] && done[0] !== done[2], `${width} wide: a finished step's tick stands on its own ground`, String(done));
    ok(card.words >= 170, `${width} wide: and their words have room`, String(card.words));
    await w.shot(`get-started-${width}.png`);
  }

  // ---------------------------------------------------------------------------------------------- a request on a small phone
  // In a wide font too, a long file's card has its buttons above the tab bar with nothing scrolled.
  const asked = await made(LONG, `write letter.md ${"Dear shop, here is what is new this winter. ".repeat(80)}`);
  await waitFor(async () => (await get(`/api/tasks/${asked}`)).permissions.length, "a file to be asked about", 30000);
  await b.viewport(390, 664); await open(asked); await b.wait("#asks .perm-allow", 20000);
  await b.evaluate(`(() => { const s = new CSSStyleSheet(); s.replaceSync('* { font-family:"DejaVu Sans" !important; }'); document.adoptedStyleSheets = [...document.adoptedStyleSheets, s]; })()`); await b.settle();
  const ends = await b.evaluate(`(() => { const r = (s) => document.querySelector(s).getBoundingClientRect(), by = document.querySelector(".task-main").scrollTop;
    return { buttons: ["allow", "deny"].map((s) => r("#asks .perm-" + s).bottom + by), bar: r("#tabbar").top }; })()`);
  ok(ends.buttons.every((y) => y <= Math.min(611, ends.bar)), "390 x 664: Allow and Deny of a long file end above the tab bar, with nothing scrolled", JSON.stringify(ends));
  await w.shot("phone-head-asks.png");

  // ---------------------------------------------------------------------------------------------- a task on a phone
  await post(`/api/projects/${pid}/settings`, { key: "agent.sandbox", value: "off" });
  await post("/api/settings", { key: "sandbox.off", value: "attended" });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  const gift = await made(SHORT, "say ready"), letter = await made(LONG, "say ready");
  await waitFor(async () => (await idle(gift)) && (await idle(letter)), "both to rest");
  await turn(gift, `wr send_message {"to": ${letter}, "text": "bounce", "needs_reply": true}`);
  const holder = await waitFor(async () => { for (const id of [gift, letter]) if ((await get(`/api/tasks/${id}/messages`)).messages.some((m) => m.state === "held" && m.dir === "in")) return id; return null; }, "a held message");
  await waitFor(async () => (await idle(gift)) && (await idle(letter)), "both to rest again");
  await post(`/api/tasks/${holder}/prompt`, { text: "bash touch one.txt" });
  await waitFor(async () => (await get(`/api/tasks/${holder}`)).permissions.length, "a command to be asked about", 30000);
  for (const [width, height] of PHONES) for (const id of [gift, letter]) {
    await b.viewport(width, height); await open(id);
    const at = `${width} wide, "${(id === gift ? SHORT : LONG).slice(0, 12)}…"`, x = await b.evaluate(HEAD), said = JSON.stringify(x);
    const asks = id === holder;
    ok(x.read >= (asks ? 20 : id === gift ? x.of : 40), `${at}: the title can be read${asks ? ", its beginning while a request is open" : ""}`, said);
    ok(x.lines <= (asks ? 1 : 2), `${at}: over ${asks ? "one line, beside the request" : "two lines at most"}`, said);
    ok(x.state && x.away.length === 0 && ["overview", "t-open", "t-ask-aside", "t-panel"].every((e) => x.buttons.includes(e)) && x.buttons.includes("t-held") === (id === holder), `${at}: the state and every button are in the window`, said);
    ok(x.names.split("repo").length === (asks ? 1 : 2), `${at}: the project is named ${asks ? "once the request is answered" : "once"}`, said);
    ok(x.past.length === 0 && ["cm-ctx", "cm-effort", "cm-mic"].every((e) => x.bar.includes(e)), `${at}: the box holds all its menus and Send in its row`, said);
    // A full context's figure is the longest there is.
    const spare = await b.evaluate(`(() => { const pct = document.querySelector("#cm-ctx .pct"), was = pct.textContent; pct.textContent = "100%"; const r = (s) => document.querySelector(s).getBoundingClientRect().right, x = r("#composer .cm-bar") - r("#composer .cm-send"); pct.textContent = was; return x; })()`);
    ok(spare >= -1, `${at}: also with the context full`, String(spare));
    ok(x.cut.length === 0, `${at}: no menu of the box shows a cut word`, said);
    ok(/Asks before edits/.test(x.menus[0]) && x.menus.every((m) => /: ./.test(m ?? "")), `${at}: a screen reader hears each menu's whole name`, said);
    ok(await b.evaluate(FITS), `${at}: nothing runs off the side`);
    await w.shot(`phone-head-${width}-${id === holder ? "held" : "plain"}.png`);
  }
  // Answered, the title has its two lines again, and the project its place.
  await open(holder); await b.tap("#asks .perm-allow"); await b.gone("#asks .perm", 20000);
  for (const [width, height] of PHONES) {
    await b.viewport(width, height); await b.settle();
    const x = await b.evaluate(HEAD), said = JSON.stringify(x);
    ok(x.read >= (holder === gift ? x.of : 40) && x.lines === (x.of > 40 ? 2 : x.lines) && x.names.split("repo").length === 2, `${width} wide: once the request is answered the whole title shows, and the project's name`, said);
  }
  // Writing, with the keyboard up: one line, the title in it; and the menus, pictures now, open as they did.
  const other = holder === gift ? letter : gift;
  await open(other); await b.viewport(390, 480); await b.tap("#followup [contenteditable]"); await b.settle();
  const low = await b.evaluate(HEAD);
  ok(low.high <= 48 && low.read >= 12 && low.away.length === 0, "with the keyboard up the head is one line, with the title", JSON.stringify(low));
  await w.shot("phone-head-keyboard.png");
  await b.viewport(320, 640); await b.evaluate("document.activeElement?.blur()"); await b.settle();
  for (const [menu, words] of [["mode", /Asks before edits/], ["model", /Default/]]) {
    await b.tap(`#cm-${menu}`); await b.wait(`#cm-menu[data-menu=${menu}]`, 5000);
    ok(words.test(await b.text("#cm-menu")), `the ${menu} menu opens from its picture and names its choices in full`, await b.text("#cm-menu"));
    await b.key("Escape"); await b.gone("#cm-menu", 5000);
  }
  // A rule for edits wins over the task's mode, and the picture says so where it stands alone.
  for (const [rule, picture, words] of [["allow", "●", "Edits go ahead"], ["deny", "⊘", "No edits"], ["ask", "◐", "Asks before edits"]]) {
    await post(`/api/projects/${pid}/settings`, { key: "rules.edits", value: rule }); await open(other);
    const mode = await b.evaluate("(() => { const e = document.querySelector('#cm-mode'); return [e.innerText.trim(), e.getAttribute('aria-label')]; })()");
    ok(mode[0] === picture && mode[1] === `Mode: ${words}`, `320 wide, edits set to ${rule}: the mode's picture alone is the one of "${words}"`, String(mode));
  }
  // A wide box has every word, as before.
  await b.viewport(1440, 900, false); await open(other);
  ok(/Asks before edits/.test(await b.text("#cm-mode")) && /Default model/.test(await b.text("#cm-model")), "a wide box shows the menus' words", await b.text(".cm-bar"));

  // ---------------------------------------------------------------------------------------------- small things elsewhere
  for (const width of [950, 1440]) {
    await b.viewport(width, 900, false); await b.goto(`${w.url}#tasks`); await b.wait("#project-table table", 20000); await b.settle();
    const hint = await b.evaluate(`(() => { const e = document.querySelector("#jump"), c = document.createElement("canvas").getContext("2d"); c.font = getComputedStyle(e).font; return [c.measureText(e.placeholder).width, e.clientWidth]; })()`);
    ok(hint[0] <= hint[1], `${width} wide: the search box's hint fits in it`, String(hint));
    const gap = await b.evaluate("document.querySelector('#project-table').parentElement.querySelector('h3.sec').getBoundingClientRect().top - document.querySelector('#task-table').getBoundingClientRect().bottom");
    ok(gap >= 16, `${width} wide: the heading Projects stands apart from the table above it`, String(gap));
  }
  await b.click("#settings-open"); await b.wait("#settings-levels-note summary", 10000); await b.settle();
  const lefts = await b.evaluate("['#settings-title', '#settings-levels-note p', '#settings-levels-note summary', '.settings-scope:not(#settings-levels-note)'].map((s) => Math.round(document.querySelector(`#settings ${s}`).getBoundingClientRect().left))");
  ok(new Set(lefts).size === 1, "the note on levels in Settings starts where the title does", String(lefts));
  await b.click("#settings-close");
  await b.click("#task-new"); await b.wait("#task-shot", 10000); await b.settle();
  const gaps = await b.evaluate(`["#task-attach", "#task-shot"].map((s) => { const e = document.querySelector(s), r = document.createRange(); r.selectNode(e.lastChild); return r.getBoundingClientRect().left - e.firstElementChild.getBoundingClientRect().right; })`);
  ok(gaps[0] >= 4 && Math.abs(gaps[0] - gaps[1]) < 1, "Screenshot has the same space after its picture as Attach files", String(gaps));
  await b.click("#task-cancel");
  for (const name of ["Builder", "Planner", "Writer"]) await post("/api/orgs/default/agents", { name, kind: "claude", about: "" });
  const agents = (await get("/api/orgs/default/agents")).agents.map((a) => a.id).slice(0, 3);
  await post("/api/rooms", { org: "default", agents, name: "The spring fair" });
  await b.goto(`${w.url}#team`); await b.reload(); await b.wait("#rooms-list [data-room]", 20000); await b.settle();
  const faces = await b.evaluate(`[...document.querySelector("#rooms-list [data-room] > span").children].map((e) => { const r = document.createRange(); r.selectNodeContents(e); return [r.getBoundingClientRect().right, e.getBoundingClientRect().left]; })`);
  ok(faces.length === 3 && faces.every(([right], i) => i === 2 || right <= faces[i + 1][1] - 2), "the initials of a team chat's agents can all be read", JSON.stringify(faces));
  await b.viewport(390, 844); await b.goto(`${w.url}#agents`); await b.wait("#agent-programs h2", 20000); await b.settle();
  const [words, page] = await b.evaluate(`["#agent-programs h2", "#agent-programs"].map((s) => document.querySelector(s).getBoundingClientRect().width)`);
  ok(words > page * 0.9, "on a phone the heading of the agent programs has the whole width", `${words} of ${page}`);
} catch (e) { await w.done(e); }
await w.done();
