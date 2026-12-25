// seconds: 30
// fits: crates/workroom/src/api/gate.rs crates/workroom/src/password.rs crates/signin/src/sign_ins/own.rs crates/signin/src/sign_ins/backup_code.rs crates/workroom/web/signin.html crates/workroom/web/signin.js crates/workroom/web/signin.css crates/workroom/web-app/src/lib/signin.ts crates/workroom/web-app/src/shell/SignIn.tsx crates/workroom/web-app/src/components/app/shown-code.tsx crates/workroom/web-app/src/views/settings/BackupCode.tsx crates/workroom/web-app/src/views/settings/SigningIn.tsx
// The backup code for a forgotten page password, at a made-up name as other computers are, served without https: made in
// Settings, Signing in, copied where the browser gives no clipboard, and shown once. Signed out, the person gets in with it
// and a new password: another browser is out, the old password and the old code are over, and the new code works on the
// form that covers an open page. A changed password brings a new one, `workroom password set` ends it, and it can be
// deleted. It has one look at every size of window.
//   node pages-backup-code.mjs WORKROOM [PICTURE-FOLDER]
import { randomBytes } from "node:crypto";
import { execFileSync } from "node:child_process";
import path from "node:path";
import { openBrowser } from "./browser.mjs";
import { allHere, FITS, startWorkroom } from "./kitpage.mjs";

const LAN = ["--host-resolver-rules=MAP lan.test 127.0.0.1"];
const w = await startWorkroom("pages-backup-code", { browserArgs: LAN });
const { b, ok, url, base, bin } = w;
const lan = `http://lan.test:${new URL(url).port}/`;
const madeUp = () => randomBytes(16).toString("hex");
const password = (...words) => (typed) => execFileSync(path.resolve(bin), ["password", ...words],
  { input: typed ? `${typed}\n` : "", env: { ...process.env, WORKROOM_CONFIG: `${base}/settings.toml` } }).toString();
const setPassword = password("set"), status = () => password("status")("");
const LOOKS = /^[2-9A-HJKMNP-Z]{5}(-[2-9A-HJKMNP-Z]{5}){4}$/;
const SIZES = [[320, 640], [390, 844], [710, 860], [950, 865], [1280, 900], [1920, 1080]];

const signInPage = async (on) => {
  await on.send("Page.navigate", { url: lan });
  await on.until("document.readyState === 'complete' && !!document.querySelector('#signin')", "the sign-in page", 20000);
  await on.until("!document.querySelector('#signin-part').hidden", "its form", 10000);
};
const live = async (on) => { await on.until("document.querySelector('#live')?.classList.contains('on')", "the page to be live", 30000); await allHere(on); };
const signIn = async (on, typed) => {
  await signInPage(on);
  await on.evaluate("localStorage.setItem('workroom.setup', 'done')");
  await on.type("#password", typed);
  await on.click("#signin button");
  await live(on);
};
const openPart = async (on) => {
  await on.click("#settings-open", 20000);
  await on.click("#settings-nav [data-section=signing-in]", 20000);
  await on.wait("#backup-code", 10000);
  await on.settle();
};
const state = (on) => on.text("#backup-code-state");
const stateIs = (on, words) => on.until(`document.querySelector('#backup-code-state')?.textContent.startsWith(${JSON.stringify(words)})`, words, 10000);
const shown = async (on) => { await on.until("!!document.querySelector('#new-backup-code')?.textContent", "the new code", 15000); return on.text("#new-backup-code"); };
const covered = (on, why) => on.wait("#signed-out[open]", 8000).then(() => ok(true, why), (e) => ok(false, why, e.message));
const useOnPage = async (on, code, next, twice = next) => { await on.type("#backup-code", code); await on.type("#code-password", next); await on.type("#code-again", twice); await on.click("#with-code button"); };
const focus = (on) => on.evaluate("document.activeElement?.id");
const said = (on, css, words) => on.until(`document.querySelector(${JSON.stringify(css)})?.textContent.includes(${JSON.stringify(words)})`, words, 10000).then(() => true, () => false);
// All of `css` that can be seen is inside the window and inside `box`.
const inside = (on, box, css) => on.evaluate(`(() => {
  const panel = document.querySelector(${JSON.stringify(box)}), at = panel.getBoundingClientRect();
  const parts = [...panel.querySelectorAll(${JSON.stringify(css)})].filter((e) => e.checkVisibility());
  const out = parts.filter((e) => { const r = e.getBoundingClientRect(); return r.left < at.left - 1 || r.right > at.right + 1 || r.right > innerWidth; }).map((e) => e.id || e.innerText);
  return { out, slides: panel.scrollWidth > panel.clientWidth + 1 || document.scrollingElement.scrollWidth > innerWidth, parts: parts.length };
})()`);
// One look at every size, at whatever is there now.
const everySize = async (on, name, box, css, view) => {
  for (const [width, height] of SIZES) {
    await on.viewport(width, height, width < 641);
    await on.evaluate(`document.querySelector(${JSON.stringify(view)}).scrollIntoView({ block: "center" })`);
    await on.settle();
    const whole = await inside(on, box, css);
    ok(whole.parts > 2 && !whole.out.length && !whole.slides, `${name}, ${width} wide: all of it is in the window`, JSON.stringify(whole));
    if (process.argv[3]) await on.shot(path.join(process.argv[3], `backup-code-${name.replaceAll(" ", "-")}-${width}.png`));
  }
  await on.viewport(1280, 900, false);
};

let second, error;
const codes = [], passwords = [madeUp(), madeUp(), madeUp(), madeUp(), madeUp()];
try {
  const [first, next, third, fourth, last] = passwords;
  setPassword(first);
  second = await openBrowser(`${base}/second`, LAN);
  await signIn(b, first);
  await signIn(second, first);

  // ------------------------------------------------------------------ made
  await openPart(b);
  ok(await state(b) === "You have none." && !(await b.visible("#backup-code-delete")), "Settings says that there is none, and what it is for", await b.text("#settings-body"));
  await b.click("#backup-code-make");
  ok(await said(b, "#backup-code-now-err", "Type the password"), "making one asks for the password");
  await b.type("#backup-code-now", madeUp());
  await b.click("#backup-code-make");
  ok(await said(b, "#backup-code-now-err", "not the page password") && await state(b) === "You have none.", "a wrong one makes none");
  ok(await focus(b) === "backup-code-now", "and the focus is in its field");
  await b.type("#backup-code-now", first);
  await b.click("#backup-code-make");
  codes.push(await shown(b));
  ok(LOOKS.test(codes[0]), "it is shown in five groups of letters and digits that are not read for one another");
  ok(/not shown again/.test(await b.text("#shown-code")) && await b.evaluate("document.activeElement.textContent") === "Your new backup code", "with the sentence that it is not shown again, and the focus on it");
  await everySize(b, "the new code", "#settings .panel", "#shown-code :is(h3, p, code, button)", "#shown-code");
  ok(await b.evaluate(FITS), "and nothing slides sideways");

  // Without https there is no clipboard: a real press copies the older way.
  ok(await b.evaluate("!window.isSecureContext && !navigator.clipboard"), "the page is served as to another device without https");
  await b.tap("#backup-code-copy");
  ok(await said(b, "#backup-code-copied", "Copied."), "Copy says that it copied", await b.text("#backup-code-copied"));
  await b.evaluate("document.execCommand = () => false; 1");
  await b.tap("#backup-code-copy");
  ok(await said(b, "#backup-code-copied", "copy it yourself") && await b.evaluate("getSelection().toString()") === codes[0], "and where the browser refuses, what to do, with the code selected");
  await b.click("#backup-code-done");
  await stateIs(b, "You have one, made today");
  const nowhere = `!document.documentElement.outerHTML.includes(${JSON.stringify(codes[0])}) && !document.documentElement.outerHTML.includes(${JSON.stringify(codes[0].slice(0, 5))})`;
  const stored = "JSON.stringify([{ ...localStorage }, { ...sessionStorage }, location.href, history.state])";
  ok(await b.evaluate(nowhere) && !(await b.evaluate(stored)).includes(codes[0].slice(0, 5)), "closed, it is nowhere on the page, in the browser's storage or in the address");
  await everySize(b, "the part", "#settings .panel", "#settings-body section:not([hidden]) :is(button, input, h3, p)", "#backup-code");
  // Leaving the section or Settings with a code open puts it away too. One link beside the sections leaves it as well.
  await b.type("#backup-code-now", first);
  await b.click("#backup-code-make");
  const left = await shown(b);
  await b.click("#settings-to-projects");
  await b.click("#settings-nav [data-section=signing-in]");
  await stateIs(b, "You have one, made today");
  ok(!(await b.visible("#shown-code")) && !(await b.evaluate("document.documentElement.outerHTML")).includes(left.slice(0, 5)), "\"see each project\" puts a shown code away");
  await b.type("#backup-code-now", first);
  await b.click("#backup-code-make");
  codes.push(await shown(b));
  ok(/one before no longer works/.test(await b.text("#shown-code")), "a second one says that the first is over");
  await b.click("#settings-close");
  await openPart(b);
  ok(!(await b.visible("#shown-code")) && await b.evaluate("document.querySelector('#backup-code-now').value") === "", "a closed Settings keeps neither the code nor what was typed");
  ok(/there is a backup code for it, made \d{4}-/.test(status()), "`workroom password status` says that there is one", status());

  // ------------------------------------------------------------------ signed out, and in with it
  await b.click("[data-sign-in] button");
  await b.wait("#signin", 15000);
  // The page asks the server first whether there is a password. Its answer is held back until the person has gone on.
  const { identifier: held } = await b.send("Page.addScriptToEvaluateOnNewDocument", { source: "{ const real = window.fetch; window.fetch = async (...asked) => { window.fetch = real; const answer = await real(...asked); await new Promise((go) => { window.answerNow = go; }); return answer; }; }" });
  await signInPage(b);
  ok(/workroom password set/.test(await b.text("#signin-part")) && !/made|today/.test(await b.text("#signin-part").then((t) => t.replace("if you made one", ""))), "the sign-in page offers it beside the terminal, and does not say whether there is one", await b.text("#signin-part"));
  await b.click("#forgot");
  await b.until("!!window.answerNow", "the server's answer", 10000);
  await b.evaluate("window.answerNow(); 1");
  await b.settle();
  await b.send("Page.removeScriptToEvaluateOnNewDocument", { identifier: held });
  ok(await b.visible("#code-part") && !(await b.visible("#signin-part")), "a late answer of the server leaves the form that was opened meanwhile");
  await everySize(b, "the form", "main", "#code-part :is(p, input, button, label)", "#with-code");
  await useOnPage(b, codes[1], next, third);
  ok(await said(b, "#code-error", "differ"), "two passwords that differ are not sent");
  await useOnPage(b, codes[0], next);
  ok(await said(b, "#code-error", "not the backup code"), "the code that a newer one replaced opens nothing");
  ok(await second.visible("#side"), "and nobody is signed out by it");
  await b.evaluate("window.asBefore = window.fetch; window.fetch = () => Promise.reject(new TypeError('gone')); 1");
  await useOnPage(b, codes[0], next);
  ok(await said(b, "#code-error", "may have changed or not"), "with no answer it says that nobody knows, and what to try", await b.text("#code-error"));
  await b.evaluate("window.fetch = window.asBefore; 1");
  await useOnPage(b, codes[1].toLowerCase().replaceAll("-", " "), next);
  codes.push(await shown(b));
  ok(LOOKS.test(codes[2]) && codes[2] !== codes[1], "typed in small letters with spaces it is taken, and brings a new code");
  await everySize(b, "the new code on the sign-in page", "main", "#new-code-part :is(h1, p, code, button)", "#new-code-part");
  await b.tap("#code-copy");
  ok(await said(b, "#code-copied", "Copied."), "Copy works there too", await b.text("#code-copied"));
  await covered(second, "the other browser is out");
  await b.click("#code-done");
  await live(b);
  ok(true, "and this one is signed in once it goes on");
  await openPart(b);
  ok(/last changed with a backup code on/.test(await b.text("#backup-code-used")) && await b.evaluate("document.querySelectorAll('[data-sign-in]').length") === 1, "Settings says when the password was last changed with a code", await b.text("#backup-code-used"));

  // ------------------------------------------------------------------ the form over an open page
  await second.type("#signed-out-password", first);
  await second.click("#signed-out-go");
  ok(await said(second, "#signed-out-password-err", "not the page password"), "the old password is over");
  await second.click("#signed-out-forgot");
  await second.click("#signed-out-back", 10000);
  await second.click("#signed-out-forgot", 10000);
  await second.wait("#signed-out-with-code", 10000);
  const useOnCover = async (code, to) => { await second.type("#signed-out-code", code); await second.type("#signed-out-next", to); await second.type("#signed-out-twice", to); await second.click("#signed-out-save"); };
  await everySize(second, "the form over a page", "#signed-out", ":is(h2, p, input, button, label)", "#signed-out-with-code");
  await useOnCover(codes[1], third);
  ok(await said(second, "#signed-out-code-err", "not the backup code"), "and so is the code that was used");
  ok(await focus(second) === "signed-out-code", "the focus is in the field of the code");
  await second.evaluate("window.__open = true");
  await useOnCover(codes[2], third);
  codes.push(await shown(second));
  // The page looks by itself every few seconds whether it is signed in again, which it is: seen here by the asking.
  await second.evaluate("window.__asked = 0; { const f = window.fetch; window.fetch = (u, o) => f(u, o).finally(() => { if (String(u) === '/api/signin') setTimeout(() => window.__asked++, 50); }); } 1");
  await second.until("window.__asked >= 1", "the page to look for its sign-in", 15000);
  ok(await second.text("#new-backup-code") === codes[3], "the new code brings another, which stays until the person goes on");
  await everySize(second, "the new code over a page", "#signed-out", ":is(h2, h3, p, code, button)", "#shown-code");
  await second.tap("#backup-code-copy");
  ok(await said(second, "#backup-code-copied", "Copied."), "Copy works under the open dialog", await second.text("#backup-code-copied"));
  await second.click("#backup-code-done");
  await second.gone("#signed-out", 10000);
  ok(await second.evaluate("window.__open === true") && !(await second.evaluate("document.documentElement.outerHTML")).includes(codes[3].slice(0, 5)), "the page goes on as it was, and has the code nowhere");
  await covered(b, "the first browser is out now");

  // ------------------------------------------------------------------ a changed password
  await openPart(second);
  ok(/You get a new backup code then/.test(await second.text("#settings-body")), "Change the password says that a new code comes with it");
  await second.type("#password-now", third); await second.type("#password-next", fourth); await second.type("#password-twice", fourth);
  await second.click("#password-save");
  codes.push(await shown(second));
  ok(/Password changed/.test(await second.text("#shown-code")) && !codes.slice(0, 4).includes(codes[4]), "a password changed on the page brings a new code before the person goes on");
  await second.click("#backup-code-done");
  await second.type("#backup-code-now", fourth);
  await second.click("#backup-code-delete");
  await stateIs(second, "You have none.");
  ok(await said(second, "#backup-code-said", "deleted"), "it can be deleted, with the password");
  ok(/there is no backup code/.test(status()), "and `workroom password status` says that there is none");
  await second.type("#backup-code-now", fourth);
  await second.click("#backup-code-make");
  codes.push(await shown(second));
  await second.click("#backup-code-done");
  // The person goes elsewhere while the answer is on its way: the code before is over by then, so the new one still shows.
  for (const [how, leave] of [
    ["Settings was closed", () => second.evaluate("document.querySelector('#settings-close').click()")],
    ["another section was picked", () => second.evaluate("document.querySelector('#settings-nav [data-section=rules]').click()")],
    ["something was searched for", () => second.type("#settings-find", "theme")],
  ]) {
    await stateIs(second, "You have one");
    await second.type("#backup-code-now", fourth);
    await second.send("Fetch.enable", { patterns: [{ urlPattern: "*/api/backup-code/make", requestStage: "Response" }] });
    const held = second.next("Fetch.requestPaused");
    await second.evaluate("document.querySelector('#backup-code-make').click()");
    const { requestId } = await held;
    await leave();
    await second.until("!document.querySelector('#backup-code')?.checkVisibility()", "the part to be out of sight", 10000);
    await second.send("Fetch.continueRequest", { requestId });
    await second.send("Fetch.disable");
    const seen = await second.until("document.querySelector('#new-backup-code')?.checkVisibility()", "the code", 10000).then(() => true, () => false);
    ok(seen && await second.evaluate("document.activeElement.textContent") === "Your new backup code", `${how} before the answer came: the new code is shown all the same`);
    if (!seen) throw new Error("the new code was lost");
    codes.push(await second.text("#new-backup-code"));
    if (how === "Settings was closed") {
      await second.evaluate("document.querySelector('#settings-open').click()");
      await second.settle();
      ok(await second.visible("#new-backup-code"), "and stays when Settings, pressed once more meanwhile, opens after it");
    }
    await second.click("#backup-code-done");
  }
  const terminal = setPassword(last);
  ok(/backup code there was no longer holds/.test(terminal) && /there is no backup code/.test(status()), "`workroom password set` ends it, and says so", terminal);
  await covered(second, "the password set in the terminal signs out the page");
  await second.click("#signed-out-forgot");
  await second.wait("#signed-out-with-code", 10000);
  await useOnCover(codes.at(-1), next);
  ok(await said(second, "#signed-out-code-err", "not the backup code"), "and the code from before it opens nothing");

  // ------------------------------------------------------------------ what is kept of all this
  const kept = JSON.stringify(await w.get("/api/record?limit=500")) + w.out();
  ok(codes.length === 9 && ![...codes, ...passwords].some((c) => kept.includes(c) || kept.includes(c.replaceAll("-", ""))) && /page\.password_by_code/.test(kept) && /Chrome on Linux/.test(kept) && /page\.backup_code_deleted/.test(kept),
    "the record says what was done and on what kind of device, and neither it nor the log has a code or a password");
  ok(second.errors.length === 0, "the second browser's page made no error", second.errors.join(" | "));
} catch (e) { error = e; }
await second?.close();
await w.done(error);
