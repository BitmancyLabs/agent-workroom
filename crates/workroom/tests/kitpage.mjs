// What the checks of the kit pages share (tests/pages-*.mjs): a Workroom with the stand-in agent, "Before you start"
// accepted, one project; a browser; and the count of checks. Each pages-*.mjs file is one page's checks, run by
// `make test-page` after page.mjs, so pages built side by side do not edit the same file.
//   const w = await startWorkroom("accounts"); ... w.ok(cond, "what holds", detail); ... await w.done();
import { browser, keepPicture, openBrowser, picturesKept, sleep } from "./browser.mjs";
import { spawn, execFileSync } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";

export { sleep };

// A git command on a throwaway repository, as flowlib.git runs one: the settings of whoever runs the checks (signing,
// hooks, a template) are not read, and the author is fixed.
export const git = (cwd, ...args) => execFileSync("git", ["-C", cwd, ...args], {
  env: { ...process.env, GIT_CONFIG_GLOBAL: "/dev/null", GIT_CONFIG_NOSYSTEM: "1", GIT_AUTHOR_NAME: "t", GIT_AUTHOR_EMAIL: "t@example.invalid",
    GIT_COMMITTER_NAME: "t", GIT_COMMITTER_EMAIL: "t@example.invalid" },
}).toString();

// The process `pid` and all it started, one a line: for how many seconds each runs, its state and its words.
function below(pid) {
  const rows = execFileSync("ps", ["-ww", "-eo", "pid=,ppid=,etimes=,stat=,args="]).toString().trim().split("\n").map((l) => l.trim());
  const of = (p) => rows.filter((l) => l.split(/\s+/)[1] === String(p)).flatMap((l) => [l.slice(0, 300), ...of(l.split(/\s+/)[0])]);
  return [...rows.filter((l) => l.split(/\s+/)[0] === String(pid)), ...of(pid)].join("\n");
}

// A Workroom with the stand-in agent, and no browser: a throwaway repository (a README and `files`, one commit), the
// program (argv[2]) started on a free port with a data folder and a settings file of its own, and, unless `accept` is
// false, "Before you start" accepted and the repository added as a project. page.mjs and phone.mjs start from here;
// startWorkroom adds the browser.
// `env` changes the program's environment: each name with its value, or with undefined to leave the name out (a
// machine with no agent program, say).
// The page's question for the person's name is put off, so no other test has its line over the page; `askName` leaves it.
export async function bootWorkroom(name, { files = {}, accept = true, askName = false, env: more = {} } = {}) {
  let bin = process.argv[2];
  // Not under /tmp, which the sandbox replaces.
  const base = fs.mkdtempSync(`/var/tmp/workroom-${name}-`);
  const repo = `${base}/repo`; fs.mkdirSync(repo);
  git(repo, "init", "-q", "-b", "main");
  for (const [file, text] of Object.entries({ "README.md": "# x\n", ...files })) fs.writeFileSync(`${repo}/${file}`, text);
  git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "first");
  const env = { ...process.env, WORKROOM_AGENT_PROGRAM: path.join(import.meta.dirname, "fake_claude.py"), WORKROOM_AGENT_LOGIN_FILE: "none",
    WORKROOM_AGENT_EGRESS: "", WORKROOM_CONFIG: `${base}/settings.toml`,
    // The two programs a start keeps are linked, not copied: a debug build's are more than 200 MB a start (programs.rs).
    WORKROOM_TEST_PROGRAMS_LINKED: "1" };
  for (const [k, v] of Object.entries(typeof more === "function" ? more(base) : more)) { if (v === undefined) delete env[k]; else env[k] = v; }
  let server, out = "", closed, stopped = false, checks = 0, bad = 0;
  // However the check ends (a start that timed out, a refused call, an error nothing caught), the program is stopped
  // and its folder removed: nothing is left running or behind in /var/tmp. `stop` does the same on the way out.
  const leave = () => { try { server?.kill("SIGTERM"); } catch { /* gone */ } try { fs.rmSync(base, { recursive: true, force: true }); } catch { /* busy */ } };
  process.on("exit", leave);
  // Starts the program; a restart takes the same port, so the page and the calls below keep their address. A start takes
  // well under a second. A busy CI machine gets 30 s, a slow start is said, and one that never comes up leaves in
  // `notUp` whether the program ended or what it was waiting for.
  let notUp = "";
  // `ms`: how long it may take, longer where a test itself keeps it from opening its data.
  const launch = async (port, ms = 30000) => {
    const from = out.length, began = Date.now(), secs = () => `${((Date.now() - began) / 1000).toFixed(1)} s`;
    let ended = false;
    stopped = false;
    const child = server = spawn(path.resolve(bin), ["start", "--home", `${base}/data`, "--port", String(port)], { env });
    child.stdout.on("data", (d) => (out += d)); child.stderr.on("data", (d) => (out += d));
    closed = new Promise((r) => child.once("close", () => { ended = true; r(); }));
    const at = () => out.slice(from).match(/is at (\S+)/)?.[1];
    while (!at() && !ended && Date.now() - began < ms) await sleep(100);
    if (!at()) notUp = ended ? `it ended after ${secs()} with ${child.exitCode ?? child.signalCode}` : `still running after ${secs()}, with these below it:\n${below(child.pid)}\n`;
    else if (Date.now() - began > 10000) console.log(`note   ${name}: the program took ${secs()} to start`);
    return at();
  };
  const ok = (c, what, detail = "") => {
    checks++;
    const line = `${c ? "ok    " : "FAILED"} ${what} ${c ? "" : `[${detail}]`}`;
    console.log(line);
    if (!c) { bad++; keepPicture(name, checks, what, line, out); }
  };
  const url = await launch(0);
  if (!url) { console.log(`${name}: the program did not start: ${notUp} ${out}`); leave(); process.exit(1); }
  // For a call that got no answer, or a stop after Workroom ended on its own: say how it ended and what it printed last.
  const howItIs = async () => {
    await Promise.race([closed, sleep(500)]);
    const how = server.exitCode !== null || server.signalCode !== null ? `Workroom ended (${server.exitCode ?? server.signalCode})` : "Workroom still runs";
    return `${how}; it printed last: ${JSON.stringify(out.slice(-3000))}`;
  };
  const call = async (method, p, body) => {
    let r;
    try {
      r = await answerTo(new URL(p, url), { method, headers: { "content-type": "application/json" }, body: method === "GET" ? undefined : JSON.stringify(body ?? {}) });
    } catch (e) {
      throw new TypeError(`${method} ${p}: ${e.message}; ${await howItIs()}`, { cause: e });
    }
    let data = {};
    try { data = JSON.parse(r.text); } catch { /* an answer in no JSON is none */ }
    if (r.status < 200 || r.status > 299) throw new Error(`${method} ${p}: ${r.status} ${JSON.stringify(data)}`);
    return data;
  };
  // A task can look at rest a moment before its workflow has taken its turn's end up. What is asked of it is answered 409
  // "acting on it now" then, and a person waits and asks again. So does this, for that answer only, and never for a press
  // that stops something, as flowlib.py does.
  const post = async (p, body, began = Date.now(), again = false) => {
    try {
      const data = await call("POST", p, body);
      if (again) console.log(`note   ${p} went through after ${(Date.now() - began) / 1000} s: the task's workflow was acting on it`);
      return data;
    } catch (e) {
      if (/^\/api\/tasks\/\d+\/(.+\/)?(stop|out)$/.test(p) || !/: 409 .*acting on it now/.test(e.message) || Date.now() > began + 20000) throw e;
    }
    await sleep(200);
    return post(p, body, began, true);
  };
  // Read once no step is kept beside the record, where one goes when the disk is slow, to be in the record a moment later;
  // `recorded` in flowlib.py does the same.
  const get = async (p) => {
    if (/^\/api\/record(\?|$)/.test(p)) await waitFor(async () => !fs.existsSync(`${base}/data/record/waiting.ndjson`), "the steps kept beside the record to go into it", 30000);
    return call("GET", p);
  };
  // Asks for a restart that waits for nothing. Workroom does not replace itself before the answer is written
  // (`api/restart.rs`), so a lost one is a fault.
  const restartNow = () => post("/api/restart", { now: true });
  // Sends a task a message, and waits for the turn it starts to end.
  const turn = async (id, text) => {
    const view = () => get(`/api/tasks/${id}`);
    const before = (await view()).turns.length;
    await post(`/api/tasks/${id}/prompt`, { text });
    await waitFor(async () => { const v = await view(); return v.task.state === "idle" && v.turns.length > before; }, `item ${id}'s turn`);
  };
  // Lets the stand-in agent of an item go on from its `waitfor NAME`: the file goes into the copy its session works in.
  const go = async (id, file = "go") => {
    const last = await waitFor(async () => { const t = (await get(`/api/tasks/${id}`)).turns.at(-1); return t?.state === "running" && t; }, `item ${id}'s turn to run`);
    await waitFor(async () => { fs.writeFileSync(`${base}/data/sessions/s${last.session_id}/work/${file}`, ""); return true; }, `the work copy of item ${id}'s agent`);
  };
  // A check that runs until it is let go, in place of a sleep: GATE as a project's check command. `atGate` waits until
  // the check of a task stands there, and `openGate` lets it end. `checkAtGate` makes it the project's check, starts a
  // task whose turn changes a file, waits until that task's check stands at the gate, and gives the task.
  const GATE = "touch at-gate; until test -e go; do sleep 0.05; done; rm at-gate go; echo checked";
  const atGate = (id) => waitFor(async () => {
    const c = (await get(`/api/tasks/${id}`)).check, work = `${base}/data/checks/c${c?.id}/work`;
    return c?.state === "running" && fs.existsSync(`${work}/at-gate`) ? work : null;
  }, `the check of item ${id} to run`, 60000);
  const openGate = async (id) => fs.writeFileSync(`${await atGate(id)}/go`, "");
  const checkAtGate = async (title) => {
    await post(`/api/projects/${project.id}/check-command`, { command: GATE });
    const id = (await post("/api/tasks", { project_id: project.id, title, prompt: "writenow checked.txt yes\nsay wrote it" })).id;
    await post(`/api/tasks/${id}/start`);
    await atGate(id);
    return id;
  };
  let project;
  if (!askName) try { await post("/api/me/later"); } catch (e) { leave(); throw e; }
  if (accept) {
    try {
      await post("/api/consent", { hash: (await get("/api/consent")).hash });
      project = await post("/api/projects", { path: repo, start_tracking: false });
    } catch (e) { leave(); throw e; }
  }
  return {
    bin, url, base, repo, env, project, ok, get, post, restartNow, turn, go, GATE, atGate, openGate, checkAtGate, out: () => out,
    get server() { return server; },
    // Stops the program, runs `between` (on the stopped home: `${base}/data`), and starts it again at the same address;
    // `program`: another one in its place from now on, as an update puts it there; `ms`: see `launch`.
    async restart(between, program, ms) {
      const gone = server.exitCode === null && server.signalCode === null ? new Promise((r) => server.once("exit", r)) : null;
      server.kill("SIGTERM"); await gone;
      if (server.signalCode === "SIGABRT") { ok(false, "Workroom did not abort before or during restart", await howItIs()); process.exitCode = 1; }
      if (between) await between(`${base}/data`);
      if (program) bin = program;
      if ((await launch(new URL(url).port, ms)) !== url) throw new Error(`the program did not start again: ${notUp} ${out.slice(-500)}`);
    },
    // Stops the program and removes its folder.
    async stop() {
      await picturesKept();
      const first = !stopped;
      stopped = true;
      let failed = false;
      if (first && (server.exitCode !== null || server.signalCode !== null)) {
        failed = true;
        ok(false, "Workroom ran until the test stopped it", await howItIs());
        process.exitCode = 1;
      }
      const gone = server.exitCode === null && server.signalCode === null ? new Promise((r) => server.once("exit", r)) : null;
      server.kill("SIGTERM");
      // Its end, or at most 5 s: the folder goes either way.
      await Promise.race([gone, sleep(5000)]);
      if (first && !failed && server.signalCode === "SIGABRT") {
        ok(false, "Workroom did not abort while stopping", await howItIs());
        process.exitCode = 1;
      }
      try { fs.rmSync(base, { recursive: true, force: true }); } catch { /* busy */ }
    },
    // Prints the count, and ends the process with an exit that says whether every check held.
    end() { console.log(`${name}: ${checks - bad} of ${checks} checks held`); process.exit(bad || process.exitCode ? 1 : 0); },
  };
}

// Asks `fn` until it gives something true, and returns that; an error it throws counts as not yet. After `ms`, throws.
export async function waitFor(fn, what, ms = 60000) {
  const end = Date.now() + ms;
  for (;;) {
    const v = await fn().catch(() => null);
    if (v) return v;
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await sleep(50);
  }
}

// Nothing runs off the side: the page and its frame are no wider than the window. An expression, for this program's
// browser (b.evaluate) and for Playwright's (page.evaluate) alike.
export const FITS = "document.scrollingElement.scrollWidth <= innerWidth && (document.querySelector('#app')?.scrollWidth ?? 0) <= innerWidth";

// The page has its later file (lib/later.ts), which it fetches a second after it shows. A check that ends a sign-in waits
// for it first: asked for in that very moment the file is refused, and Chromium does not ask for it again.
export const allHere = (b) => b.until("performance.getEntriesByType('resource').some((e) => e.name.endsWith('/ui-pages.js') && e.responseEnd > 0)", "the page's later file", 20000);

const DIALOG_BUTTONS = "[data-slot=dialog-content] button, [data-slot=alert-dialog-content] button";
export const MENU_ITEM = "[data-slot=popover-content] [data-slot=command-item]";

// The server's answer to one call, read to its end: `{ status, text }`; none is a TypeError, as with fetch. Not with
// fetch itself: up to Node 22.23 it ends the whole program ("assert(!this.paused)") when an answer of more than 64 KB
// is there, and its connection closed, before a busy machine comes to read it.
export const answerTo = (url, { method = "GET", headers = {}, body } = {}) => new Promise((resolve, reject) => {
  const none = (e) => reject(new TypeError(`no answer: ${e.message}`, { cause: e }));
  const r = http.request(url, { method, agent: false, headers: body === undefined ? headers : { ...headers, "content-length": Buffer.byteLength(body) } }, (answer) => {
    const parts = [];
    answer.on("data", (part) => parts.push(part)).on("error", none).on("end", () => resolve({ status: answer.statusCode, text: Buffer.concat(parts).toString() }));
  });
  r.on("error", none);
  r.end(body);
});

// The section of a view that shows, with its page in it: many pages are a file of their own (lib/later.ts), and right
// after a load the section says "Loading" until that file is here.
export const drawn = (view) => `#view-${view}:not([hidden]):not(:has(> [aria-busy=true]))`;

// What the checks do on the page with the design kit's parts, in browser `b` (startWorkroom gives them with its own).
export function kit(b) {
  const q = JSON.stringify;
  // Presses the first of `css` whose words are `words` (by default a button of the open dialog), once it is there.
  const press = async (words, css = DIALOG_BUTTONS) => {
    const find = `[...document.querySelectorAll(${q(css)})].find((e) => e.innerText.trim() === ${q(words)})`;
    await b.until(`!!${find}`, `${words} to be there`);
    await b.evaluate(`${find}.click()`);
    await b.settle();
  };
  // Chooses the item with these words (or these words and "(default)") in the open menu (the kit's Picker), and waits
  // for the menu to close.
  const choose = async (words) => {
    const find = `[...document.querySelectorAll(${q(MENU_ITEM)})].find((e) => ${q([words, `${words} (default)`])}.includes(e.innerText.split('\\n')[0].trim()))`;
    await b.until(`!!${find}`, `${words} in the menu`);
    await b.evaluate(`${find}.click()`);
    await b.gone("[data-slot=popover-content]", 5000);
  };
  return {
    press, choose,
    // A Picker driven as a person does: the button in `css`, then the item with these words.
    async pick(css, words) { await b.click(`${css} button`); await choose(words); },
    // Presses the button of the confirm dialog that says these words.
    answer: (words) => press(words, "[data-slot=alert-dialog-content] button"),
    dialogText: () => b.text("[data-slot=dialog-content]"),
    noDialog: () => b.until("!document.querySelector('[data-slot=dialog-content]')", "the dialog to close"),
    fits: () => b.evaluate(FITS),
    // WCAG's contrast ratio, to one decimal, of the first `css`'s words against what is behind them: the colour of the
    // nearest thing around them that has one.
    contrast: (css) => b.evaluate(`(() => {
      const rgb = (c) => { const x = document.createElement('canvas').getContext('2d'); x.fillStyle = c; x.fillRect(0, 0, 1, 1); return [...x.getImageData(0, 0, 1, 1).data].slice(0, 3); };
      const lum = ([r, g, b]) => { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b); };
      const t = document.querySelector(${q(css)});
      let p = t; while (p && getComputedStyle(p).backgroundColor === 'rgba(0, 0, 0, 0)') p = p.parentElement;
      const [a, z] = [lum(rgb(getComputedStyle(t).color)), lum(rgb(getComputedStyle(p).backgroundColor))].sort((x, y) => y - x);
      return Math.round(((a + 0.05) / (z + 0.05)) * 10) / 10;
    })()`),
    // Puts a picture on the browser's clipboard as a screenshot tool does (Win Shift S, Cmd Ctrl Shift 4): written from
    // the page it is on, which must be a secure one (127.0.0.1 is), with the clipboard allowed for it.
    async copyPicture(width = 120, height = 80) {
      await b.send("Emulation.setFocusEmulationEnabled", { enabled: true });
      await b.send("Browser.grantPermissions", { origin: await b.evaluate("location.origin"), permissions: ["clipboardReadWrite", "clipboardSanitizedWrite"] });
      const said = await b.evaluate(`(async () => {
        const c = document.createElement('canvas'); c.width = ${width}; c.height = ${height};
        const x = c.getContext('2d'); x.fillStyle = '#d33'; x.fillRect(0, 0, c.width, c.height); x.fillStyle = '#fff'; x.fillRect(10, 10, 40, 20);
        const png = await new Promise((r) => c.toBlob(r, 'image/png'));
        try { await navigator.clipboard.write([new ClipboardItem({ 'image/png': png })]); return 'copied'; } catch (e) { return String(e); }
      })()`);
      if (said !== "copied") throw new Error(`the picture could not be put on the clipboard: ${said}`);
    },
    // Puts words on the browser's clipboard, as copyPicture does a picture.
    async copyWords(words) {
      await b.send("Emulation.setFocusEmulationEnabled", { enabled: true });
      await b.send("Browser.grantPermissions", { origin: await b.evaluate("location.origin"), permissions: ["clipboardReadWrite", "clipboardSanitizedWrite"] });
      await b.evaluate(`navigator.clipboard.writeText(${JSON.stringify(words)})`);
    },
    // Ctrl V, as a person presses it, where the focus is: the browser pastes what its clipboard holds.
    async pressPaste() {
      await b.send("Input.dispatchKeyEvent", { type: "rawKeyDown", key: "v", code: "KeyV", windowsVirtualKeyCode: 86, modifiers: 2, commands: ["paste"] });
      await b.send("Input.dispatchKeyEvent", { type: "keyUp", key: "v", code: "KeyV", windowsVirtualKeyCode: 86, modifiers: 2 });
    },
  };
}

// `browserArgs`: more switches for the browser (openBrowser), or a function of the program's folder that gives them,
// for switches that name what the program made at its start.
export async function startWorkroom(name, { browserArgs = [], env = {}, askName = false } = {}) {
  if (!browser()) {
    console.log(`${name}: NOT RUN, there is no Chromium or Chrome on this machine`);
    process.exit(process.env.CI ? 1 : 0);
  }
  const pictures = process.argv[3];
  const w = await bootWorkroom(name, { env, askName });
  const { url, base, ok } = w;
  let b;
  try {
    b = await openBrowser(`${base}/chrome`, typeof browserArgs === "function" ? browserArgs(base) : browserArgs);
    // The first-run steps are done in this browser.
    await b.goto(url);
    await b.evaluate("localStorage.setItem('workroom.setup', 'done')");
  } catch (e) { await b?.close(); await w.stop(); throw e; }
  return {
    ...w, b, ...kit(b),
    // After the spread, so that it reads the program of now, after a restart too.
    get server() { return w.server; },
    shot: (file) => (pictures ? b.shot(path.join(pictures, file)) : null),
    // Opens a view by its address, freshly loaded, and waits for its section and for what it draws.
    async open(view) { await b.goto(`${url}#${view}`); await b.wait(drawn(view), 20000); await b.settle(); },
    // Ends the run: the errors the page made count as a failed check, then the count is printed and the exit says it.
    async done(error) {
      if (error) ok(false, `the walk through ${name} ran to its end`, error.stack ?? String(error));
      ok(b.errors.every((e) => !/Content Security Policy|Refused/.test(e)), `${name}: nothing broke the page's content rules`, b.errors.join(" | "));
      await b.close(); await w.stop();
      w.end();
    },
  };
}
