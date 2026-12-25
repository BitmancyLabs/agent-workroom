// seconds: 25
// fits: crates/workroom/src/api/gate.rs crates/signin/src/sign_ins/own.rs crates/workroom/web-app/src/lib/signin.ts crates/workroom/web-app/src/shell/signOut.ts crates/workroom/web-app/src/views/settings/SigningIn.tsx
// Settings, Signing in: two browsers signed in with the page password, at a made-up name as other computers are. One sees
// both and ends the other, whose open page asks for the password. Then it changes the password: it stays signed in, the
// other is out and gets in with the new password only. A wrong password of now, two new ones that differ, a short one.
// On this computer the same part is there with no sign-in, and with no password set one sentence. It has one look at every
// size of window.
//   node pages-signing-in.mjs WORKROOM [PICTURE-FOLDER]
import { randomBytes } from "node:crypto";
import { execFileSync } from "node:child_process";
import path from "node:path";
import { openBrowser } from "./browser.mjs";
import { allHere, FITS, startWorkroom } from "./kitpage.mjs";

const LAN = ["--host-resolver-rules=MAP lan.test 127.0.0.1"];
const w = await startWorkroom("pages-signing-in", { browserArgs: LAN });
const { b, ok, url, base, bin } = w;
const lan = `http://lan.test:${new URL(url).port}/`;
const madeUp = () => randomBytes(16).toString("hex");
const setPassword = (to) => execFileSync(path.resolve(bin), ["password", to ? "set" : "clear"],
  { input: to ? `${to}\n` : "", env: { ...process.env, WORKROOM_CONFIG: `${base}/settings.toml` } });

const signIn = async (on, typed) => {
  await on.send("Page.navigate", { url: lan });
  await on.until("document.readyState === 'complete' && !!document.querySelector('#signin')", "the sign-in page", 20000);
  await on.evaluate("localStorage.setItem('workroom.setup', 'done')");
  await on.type("#password", typed);
  await on.click("#signin button");
  await on.until("document.querySelector('#live')?.classList.contains('on')", "the page to be live", 30000);
  await allHere(on);
};
const openPart = async (on, phone = false) => {
  if (phone) { await on.click("#tab-more"); await on.wait("[data-slot=sidebar][data-mobile=true] #settings-open", 5000); }
  await on.click("#settings-open", 20000);
  await on.click("#settings-nav [data-section=signing-in]", 20000);
  await on.until("!!document.querySelector('#sign-ins, #signing-in-none')", "the part to be read", 10000);
  await on.settle();
};
const lines = (on) => on.evaluate("[...document.querySelectorAll('[data-sign-in]')].map((e) => e.innerText.replace(/\\s+/g, ' '))");
const count = (on, n) => on.until(`document.querySelectorAll('[data-sign-in]').length === ${n}`, `${n} sign-ins in the list`, 10000);
const typeAll = async (on, now, next, twice = next) => { await on.type("#password-now", now); await on.type("#password-next", next); await on.type("#password-twice", twice); };
const wrongAt = (on, field) => on.wait(`#password-${field}-err`, 10000).then(() => on.text(`#password-${field}-err`));
const covered = (on, why) => on.wait("#signed-out[open]", 8000).then(() => ok(true, why), (e) => ok(false, why, e.message));

let second, error;
try {
  await w.open("overview");
  await openPart(b);
  ok(await b.text("#signing-in-none") === "No page password is set, so the page only answers on this computer." && !(await b.visible("#change-password")),
    "with no password set, one sentence says so", await b.text("#settings-body"));

  const [first, next, last] = [madeUp(), madeUp(), madeUp()];
  setPassword(first);
  second = await openBrowser(`${base}/second`, LAN);
  // Another kind of device, by what the browser says of itself.
  await second.send("Emulation.setUserAgentOverride", { userAgent: "Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Mobile/15E148 Safari/604.1" });
  await Promise.all([signIn(b, first), signIn(second, first)]);

  // ------------------------------------------------------------------ one ends the other
  await openPart(b);
  const both = await lines(b);
  ok(both.length === 2 && /Chrome on Linux This browser Signed in today, last used today Sign out/.test(both[0]) && /^Safari on iPhone Signed in today/.test(both[1]) && !/This browser/.test(both[1]),
    "both sign-ins are there, in plain words, and this browser is marked", both.join(" | "));
  ok(!/\b(session|token|revoke)/i.test(await b.text("#settings-body")), "no word of a program's insides", await b.text("#settings-body"));
  await b.type("#settings-find", (await b.text("#sign-out-others")).toLowerCase());
  ok(await b.until("/^1 found/.test(document.querySelector('#settings-find-found').textContent.trim())", "the count", 5000).then(() => b.visible("#sign-out-others"), () => false),
    "the search finds this part by the words on its button", await b.text("#settings-find-found"));
  await b.type("#settings-find", "");
  await count(b, 2);
  await b.click("[data-sign-in]:nth-of-type(2) button");
  await covered(second, "ended from the first browser, the second one's open page asks for the password");
  await count(b, 1);
  ok(/Signed out there/.test(await b.text("#sign-ins-said")) && !(await b.visible("#sign-out-others")), "the first says so, and offers no Sign out everywhere else with one left");
  await second.type("#signed-out-password", first);
  await second.click("#signed-out-go");
  await second.gone("#signed-out", 10000);
  ok(true, "the second signs in again and goes on");

  // Back on the page, the list has the other's new sign-in; all others end at once.
  await b.click("#settings-nav [data-section=general]");
  await b.click("#settings-nav [data-section=signing-in]");
  await count(b, 2);
  await b.click("#sign-out-others");
  await covered(second, "Sign out everywhere else ends the second");
  await count(b, 1);
  await second.type("#signed-out-password", first);
  await second.click("#signed-out-go");
  await second.gone("#signed-out", 10000);

  // ------------------------------------------------------------------ one look at every size
  await b.click("#settings-nav [data-section=general]");
  await b.click("#settings-nav [data-section=signing-in]");
  await count(b, 2);
  for (const [width, height] of [[320, 640], [390, 844], [710, 860], [950, 865], [1280, 900], [1920, 1080]]) {
    await b.viewport(width, height, width < 641);
    await b.settle();
    const whole = await b.evaluate(`(() => {
      const panel = document.querySelector('#settings .panel'), box = panel.getBoundingClientRect();
      const parts = [...document.querySelectorAll('#settings-body section:not([hidden]) :is(button, input, h3, p, .setting-label)')].filter((e) => e.checkVisibility());
      const out = parts.filter((e) => { const r = e.getBoundingClientRect(); return r.left < box.left || r.right > box.right + 1; }).map((e) => e.id || e.innerText);
      return { out, slides: panel.scrollWidth > panel.clientWidth + 1, parts: parts.length };
    })()`);
    ok(whole.parts > 10 && !whole.out.length && !whole.slides && await b.evaluate(FITS), `${width} wide: all of it is in the window, and nothing slides sideways`, JSON.stringify(whole));
    await w.shot(`signing-in-${width}.png`);
    await b.evaluate("document.querySelector('#change-password').scrollIntoView({ block: 'end' })");
    await w.shot(`signing-in-${width}-password.png`);
  }
  await b.viewport(1280, 900);

  // ------------------------------------------------------------------ the password
  const fields = await b.evaluate("[...document.querySelectorAll('#change-password input')].map((e) => `${e.type} ${e.autocomplete}`).join()");
  ok(fields === "password current-password,password new-password,password new-password", "the fields are named for a password manager", fields);
  await typeAll(b, first, next);
  await b.click("#password-see");
  ok(await b.evaluate("[...document.querySelectorAll('#change-password input')].every((e) => e.type === 'text')"), "what was typed can be seen");
  await b.click("#password-see");
  await b.send("Emulation.setFocusEmulationEnabled", { enabled: true });
  await b.type("#password-next", "");
  await b.evaluate("document.querySelector('#password-next').focus()");
  const pasted = await b.evaluate(`(() => { const e = new ClipboardEvent('paste', { bubbles: true, cancelable: true, clipboardData: new DataTransfer() }); return document.querySelector('#password-next').dispatchEvent(e); })()`);
  ok(pasted, "nothing on the page stops a paste");

  await typeAll(b, first, next.slice(0, 14));
  await b.click("#password-save");
  ok(/at least 15/.test(await wrongAt(b, "next")), "a short one is refused beside its field");
  await typeAll(b, first, next, last);
  await b.click("#password-save");
  ok(/not the same/.test(await wrongAt(b, "twice")), "and two that differ");
  await typeAll(b, last, next);
  await b.click("#password-save");
  // The words are drawn first, and the focus follows in the next frame.
  const atNow = () => b.until("document.activeElement?.id === 'password-now'", "the focus at the field", 5000).then(() => true, () => false);
  ok(/not the page password/.test(await wrongAt(b, "now")) && await atNow(), "a wrong password of now is said at its field, which has the focus");
  ok(!(await second.visible("#signed-out")) && !(await b.visible("#signed-out")), "and nobody is signed out");

  const cookie = async () => (await b.send("Network.getCookies", { urls: [lan] })).cookies.find((c) => c.name === "workroom_session").value;
  const before = await cookie();
  await b.evaluate("window.__covers = 0; new MutationObserver(() => { if (document.querySelector('#signed-out')) window.__covers++; }).observe(document.body, { childList: true }); 1");
  await typeAll(b, first, next);
  await b.evaluate("document.querySelector('#password-twice').focus()");
  await b.key("Enter");
  await b.until("/Password changed/.test(document.querySelector('#password-said').textContent)", "the page to say it", 10000);
  const said = await b.text("#password-said");
  ok(/This browser stays signed in/.test(said) && /Every other one is signed out/.test(said), "changed: the page says that this browser stays, and the others are out", said);
  ok(await b.evaluate("[...document.querySelectorAll('#change-password input')].every((e) => e.value === '')"), "nothing of what was typed is left");
  await covered(second, "the second browser is out");
  await count(b, 1);
  // The page's live updates came with the old sign-in: they end, and go on with the new one.
  const title = "Made after the change";
  await w.post("/api/tasks", { project_id: w.project.id, title, prompt: "say hello" });
  await b.until(`document.querySelector('#side')?.textContent.includes(${JSON.stringify(title)})`, "the first page to go on", 15000);
  ok(await cookie() !== before && await b.evaluate("window.__covers") === 0, "the first goes on with a new sign-in, and was never asked for the password");

  await second.type("#signed-out-password", first);
  await second.click("#signed-out-go");
  await second.until("/not the page password/.test(document.querySelector('#signed-out-password-err')?.textContent ?? '')", "the refusal", 10000);
  ok(true, "the second does not get in with the old password");
  await second.type("#signed-out-password", next);
  await second.click("#signed-out-go");
  await second.gone("#signed-out", 10000);
  ok(true, "and does with the new one");

  // This browser's own line is the Sign out there is.
  await openPart(second);
  await second.click("[data-sign-in] button");
  await second.wait("#signin", 15000);
  ok(await second.evaluate("localStorage.getItem('workroom.signed-in')") === null, "Sign out on this browser's line brings the sign-in page");

  // ------------------------------------------------------------------ on this computer
  await w.open("overview");
  await openPart(b);
  const here = await lines(b);
  ok(here.length === 1 && !/This browser/.test(here[0]) && /On this computer, type workroom password set/.test(await b.text("#change-password")),
    "on this computer the list is there, with no line of its own, and what to do about a forgotten password", here.join(" | "));
  await typeAll(b, first, last);
  await b.click("#password-save");
  ok(/not the page password/.test(await wrongAt(b, "now")), "the password of now is asked there too");
  await typeAll(b, next, last);
  await b.click("#password-save");
  await b.until("/On this computer the page needs none/.test(document.querySelector('#password-said').textContent)", "the page to say it", 10000);
  await count(b, 0);
  ok(/No browser is signed in/.test(await b.text("#sign-ins")), "changed there, every browser is out");
  await b.type("#password-now", last);
  await b.click("#settings-close");
  await openPart(b);
  ok(await b.evaluate("document.querySelector('#password-now').value") === "", "a closed Settings keeps nothing that was typed");
  const kept = JSON.stringify(await w.get("/api/record?limit=500")) + w.out();
  ok([first, next, last].every((p) => !kept.includes(p)) && /page\.password_changed/.test(kept) && /Safari on iPhone/.test(kept), "the record says what was done, and neither it nor the log has a password");
  ok(second.errors.length === 0, "the second browser's page made no error", second.errors.join(" | "));
} catch (e) { error = e; }
await second?.close();
await w.done(error);
