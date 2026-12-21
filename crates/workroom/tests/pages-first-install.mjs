// A first install on a machine with no agent program, as a person meets it in setup: the accounts step says nothing can
// run new work yet and names every program that is not here, with no command to sign in to one; Add account opens on a
// model server, with Model only first and each program that is not here marked so; once the server is added, new work
// runs as it and the step says it is ready, with no Claude Code anywhere in the step. "Before you start" names the
// server and no program that is not here. The step signs a program in and installs one from the page, as Accounts
// does, and the words a new person meets first (the Overview's welcome, Add a project with no code project found)
// have no git in them.
//   node pages-first-install.mjs WORKROOM [PICTURE-FOLDER]
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { startWorkroom } from "./kitpage.mjs";

// This machine's PATH without a folder that holds an agent program Workroom looks for.
const PROGRAMS = ["claude", "copilot", "agy"];
const bare = (process.env.PATH ?? "").split(":").filter((d) => d && !PROGRAMS.some((p) => fs.existsSync(path.join(d, p)))).join(":");
const w = await startWorkroom("pages-first-install", {
  env: { PATH: bare, WORKROOM_AGENT_PROGRAM: undefined, WORKROOM_AGENT_LOGIN_FILE: undefined, WORKROOM_AGENT_EGRESS: undefined },
});
const { b, ok, press, noDialog } = w;
// A model server of the person's own, as far as the account's check asks: GET /v1/models answers.
const server = http.createServer((req, res) => { res.writeHead(200, { "content-type": "application/json" }); res.end('{"data":[{"id":"qwen"}]}'); });
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const at = `http://127.0.0.1:${server.address().port}`;
const text = (css) => b.evaluate(`document.querySelector(${JSON.stringify(css)})?.innerText ?? ""`);
try {
  await w.open("overview");
  const welcome = await b.evaluate("document.querySelector('#empty')?.textContent ?? ''");
  ok(/its own/.test(welcome) && !/\b(git|worktree|branch)\b/i.test(welcome), "the Overview's welcome says what a task works on with no git words", welcome);
  // Add a project, looking in a folder with no code project in it: the plain folders are one press away.
  const plain = path.join(w.base, "plain"); fs.mkdirSync(path.join(plain, "Documents"), { recursive: true });
  await b.click("#project-new");
  await b.until("!!document.querySelector('#project-picker [data-role=scan]:not([disabled])')", "the dialog's first scan to end", 15000);
  await b.type("#project-picker [data-role=look]", plain); await b.click("#project-picker [data-role=scan]");
  // The home folder's scan finds code projects; this one finds none.
  await b.until("/\\b0 code projects in /.test(document.querySelector('#project-picker .ap-status')?.textContent ?? '')", "the scan of the plain folder", 15000);
  const none = await text("#project-picker");
  ok(/0 code projects in/.test(none) && /Any folder can be a project/.test(none) && !/\bgit\b|repositor/i.test(none),
    "a folder with no code project says any folder can be a project, with no git words", none);
  await b.click("#project-picker [data-role=show-folders]");
  await b.wait("#project-picker [data-pick=browse][aria-selected=true]", 5000);
  ok(true, "Show my folders opens Browse");
  await b.evaluate("document.querySelector('#project-dialog [data-slot=dialog-close], #project-dialog .close, #project-dialog [aria-label=Close]')?.click()");
  await b.evaluate("location.hash = 'overview'");
  await b.click("#settings-open"); await b.click("#setup-open"); await b.wait("#setup:not([hidden])", 5000);
  await b.click("#su-next"); await b.wait(".su-check", 30000);
  const checks = await text("#su-checks");
  ok(/no agent program is on this machine yet/.test(checks) && !/run `claude`/.test(checks),
    "the machine's checks say no agent program is here, as a warning, and ask nobody to sign in to Claude", checks);
  await b.click("#su-next"); await b.wait("#su-accounts-now", 20000);
  const step = await text("#su-accounts");
  ok(/Nothing can run new work yet: no agent program is on this machine/.test(step) && !/claude auth login/.test(step),
    "the accounts step says nothing can run new work yet, with no sign-in command for a program that is not here", step);
  const missing = await b.evaluate("[...document.querySelectorAll('#su-accounts-missing li[data-missing]')].map((l) => [l.dataset.missing, !!l.querySelector('button[id^=su-install-], a[href]')])");
  ok(/Not on this machine/.test(step) && JSON.stringify(missing.map((m) => m[0]).sort()) === JSON.stringify(["antigravity", "claude", "copilot"]) && missing.every((m) => m[1]),
    "it names every program that is not here, each with a way to install it from the page", JSON.stringify(missing));
  ok(await b.evaluate("document.querySelectorAll('#su-accounts li[data-account]').length") === 0, "and lists no login that cannot run", step);
  await w.shot("first-install-accounts-none.png");

  await b.click("#su-account-add"); await b.wait("#account-form");
  ok(await b.evaluate("!!document.querySelector('[data-way=server][aria-checked=true]')"),
    "Add account opens on a model server, the one way with no program");
  const programs = await b.evaluate("[...document.querySelectorAll('[data-name=server-kind]')].map((e) => e.innerText)");
  ok(programs[0] === "Model only" && programs.includes("Claude Code (not on this machine)") && await b.evaluate("document.querySelector('[data-name=server-kind][data-value=model]')?.getAttribute('aria-checked')") === "true",
    "Model only comes first and is picked, and each program that is not here is marked so", JSON.stringify(programs));
  await b.type("#account-form input[name=label]", "My Qwen");
  await b.type("#account-form input[name=base_url]", at);
  await b.type("#account-form input[name=model]", "qwen");
  await w.shot("first-install-add-server.png");
  await b.click("#account-form-save");
  await b.until("/Account added/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the account to be added");
  await press("Done"); await noDialog();
  await b.until("document.querySelector('#su-accounts-now')?.dataset.ready === 'yes'", "the step to say new work is ready", 20000);
  const now = await text("#su-accounts");
  ok(/New work runs as My Qwen, and it is ready/.test(now) && !/Claude Code,|claude auth/.test(now.replace(/Not on this machine:[^\n]*/, "")),
    "new work runs as the server, the step says it is ready, and names no Claude Code but in what is not here", now);
  await w.shot("first-install-accounts-server.png");

  // An API key of a provider other than Anthropic: OpenAI's, run by Model only, with a link to make a key.
  await b.click("#su-account-add"); await b.wait("#account-form");
  await b.click("[data-way=key]");
  await b.click("#account-form button[aria-label^='Where the key is sent:']"); await w.choose("OpenAI");
  await b.wait("#account-key-model-only", 5000);
  ok(await b.evaluate("document.querySelector('#account-keys-page')?.href === 'https://platform.openai.com/api-keys'"),
    "an OpenAI key is run by Model only, and the form links to where a key is made");
  const keyNote = await b.text("#account-key-model-only");
  ok(/Model only/.test(keyNote) && !/\bagent\b/i.test(keyNote),
    "the key form calls Model only the model with basic tools, never an agent", keyNote);
  const secret = "sk-first-install-made-up-0000-1111";
  await b.type("#account-form input[name=label]", "My OpenAI");
  await b.type("#account-form input[name=model]", "some-model");
  await b.type("#account-form input[name=key]", secret);
  await b.click("#account-form-save");
  await b.until("/Account added/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the key account to be added");
  await press("Done"); await noDialog();
  const oa = (await w.get("/api/accounts")).accounts.find((a) => a.label === "My OpenAI");
  await b.until("!!document.querySelector('#su-accounts li[data-account=my-openai]')", "the key account's row", 10000).catch(() => {});
  ok(oa?.kind === "model" && oa.api === "openai" && oa.model === "some-model" && oa.key?.set && /OpenAI/.test(await text("#su-accounts li[data-account=my-openai]"))
    && !(await b.evaluate("document.body.innerHTML")).includes(secret),
    "the account is Model only with OpenAI's key, its row names OpenAI, and the key is nowhere on the page", JSON.stringify(oa));

  // "Before you start", a step further on: the server, and no program that is not here.
  for (let i = 0; i < 3; i++) await b.click("#su-next");
  await b.wait("#su-consent .cs-picture", 10000);
  const consent = await text("#su-consent");
  ok(/My Qwen/.test(consent) && !/Claude Code/.test(consent) && !/git words|git status/.test(consent),
    "\"Before you start\" names the server new work runs as, no program that is not on this machine, and no git words outside its folded details", consent);

  // Copilot CLI installed later, not signed in: the step offers Sign in, which runs the program's own sign-in on the
  // page (link, code), so the person needs no terminal; afterwards the row says signed in.
  const home = path.join(w.base, "home"), bin = path.join(w.base, "copilot-bin");
  fs.mkdirSync(path.join(home, ".copilot"), { recursive: true }); fs.mkdirSync(bin, { recursive: true });
  fs.writeFileSync(path.join(home, ".copilot", "config.json"), '{"loggedInUsers": [], "authTokens": {}}');
  fs.writeFileSync(path.join(bin, "copilot"), `#!/bin/sh
case "$1 $2" in
  "login --device-code")
    echo "To authenticate, visit https://github.com/login/device and enter code WXYZ-9876"
    printf '%s\\n' '{"lastLoggedInUser": {"host": "https://github.com", "login": "someone"}, "authTokens": {"https://github.com:someone": {"token": "gho_FIRSTINSTALL"}}}' > "$HOME/.copilot/config.json"
    echo "Signed in successfully." ;;
  *) echo 0.0.1 ;;
esac
`, { mode: 0o755 });
  w.env.HOME = home; w.env.PATH = `${bin}:${bare}`;
  await w.restart();
  await b.reload();
  await b.click("#settings-open"); await b.click("#setup-open"); await b.wait("#setup:not([hidden])", 5000);
  await b.click("#su-next"); await b.wait(".su-check", 30000); await b.click("#su-next");
  await b.wait("#su-accounts li[data-account=copilot]", 20000);
  await b.wait("#su-signin-copilot", 10000);
  ok(/copilot login/.test(await text("#su-accounts li[data-account=copilot]")), "a program that is here but not signed in offers Sign in, and the command for a terminal too",
    await text("#su-accounts li[data-account=copilot]"));
  await b.click("#su-signin-copilot");
  await b.wait("#program-run", 10000);
  await b.until("document.querySelector('#program-run-state')?.dataset.running === 'no'", "the sign-in to end", 15000).catch(() => {});
  ok(/visit https:\/\/github.com\/login\/device and enter code WXYZ-9876/.test(await text("#program-run-output")) && /Done/.test(await text("#program-run-state")),
    "Sign in runs the program's own sign-in from setup and shows its link and code", await text("#program-run"));
  await b.click("#program-run-save"); await noDialog();
  await b.until("/Signed in/.test(document.querySelector('#su-accounts li[data-account=copilot]')?.innerText ?? '')", "the row to say signed in", 15000).catch(() => {});
  ok(/Signed in/.test(await text("#su-accounts li[data-account=copilot]")) && !(await text("body")).includes("FIRSTINSTALL"),
    "after signing in from setup, the row says signed in, and no token is shown", await text("#su-accounts li[data-account=copilot]"));
} catch (e) { server.close(); await w.done(e); }
server.close();
await w.done();
