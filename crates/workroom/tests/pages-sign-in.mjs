// seconds: 25
// A sign-in with the page password that ends while the page is open: the password changed on the machine, a sign-out in
// another tab, the password cleared. The page's live stream ends, the page asks for the password, and after it the
// person is where they were, with what they had typed: in a reply box, in an open dialog, and a message sent just as the
// sign-in ended. A Workroom that only restarts asks for nothing, and this machine's own user is never cut off. Only what
// a person does on the page makes a sign-in and its cookie last on, not what an open page does by itself. The browser is at a made-up name, lan.test, as another computer is.
//   node pages-sign-in.mjs WORKROOM [PICTURE-FOLDER]
import { allHere, startWorkroom, sleep, waitFor } from "./kitpage.mjs";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";

const w = await startWorkroom("pages-sign-in", { browserArgs: ["--host-resolver-rules=MAP lan.test 127.0.0.1"] });
const { b, ok, get, post, url, base, bin } = w;
const port = new URL(url).port;
const secret = (n) => ["a page", "password", "number", n].join(" ");
const setPassword = (n) => execFileSync(path.resolve(bin), ["password", ...(n ? ["set"] : ["clear"])],
  { input: n ? `${secret(n)}\n` : "", env: { ...process.env, WORKROOM_CONFIG: `${base}/settings.toml` } });

// A live stream read without the page: as this machine's own user, or with a sign-in's cookie at lan.test.
const stream = (cookie) => new Promise((done, fail) => {
  const s = { text: "", ended: false, status: 0 };
  http.get({ host: "127.0.0.1", port, path: "/api/events?after=0", agent: false, headers: cookie ? { host: `lan.test:${port}`, cookie } : {} }, (r) => {
    s.status = r.statusCode;
    r.on("data", (d) => { s.text += d; }); r.on("close", () => { s.ended = true; }); r.on("error", () => { s.ended = true; });
    done(s);
  }).on("error", fail);
});
const signIn = (n) => new Promise((done, fail) => {
  const body = JSON.stringify({ password: secret(n) });
  http.request({ host: "127.0.0.1", port, path: "/api/signin", method: "POST", agent: false,
    headers: { host: `lan.test:${port}`, "content-type": "application/json", "content-length": Buffer.byteLength(body) } },
  (r) => { r.resume(); done((r.headers["set-cookie"]?.[0] ?? "").split(";")[0]); }).on("error", fail).end(body);
});
const signOut = "fetch('/api/signout', { method: 'POST', headers: { 'content-type': 'application/json' }, body: '{}' })";

const COVER = "#signed-out[open]";
const covered = (why, ms = 8000) => b.wait(COVER, ms).then(() => ok(true, why), async () => ok(false, why, await b.evaluate("document.body.innerText.slice(0, 300)")));
const signInAgain = async (n) => { await b.type("#signed-out-password", secret(n)); await b.click("#signed-out-go"); await b.gone("#signed-out", 10000); };
const live = () => b.until("document.querySelector('#live')?.classList.contains('on')", "the page to be live again", 40000);
const reply = "#followup [contenteditable=true]";
let made = 0;
// A task made on the machine shows on the open page by itself.
const follows = async (why) => {
  const title = `Made elsewhere ${++made}`;
  await post("/api/tasks", { project_id: w.project.id, title, prompt: "say hello" });
  await b.until(`document.querySelector('#side')?.textContent.includes(${JSON.stringify(title)})`, title, 10000).then(() => ok(true, why), (e) => ok(false, why, e.message));
};

let error;
try {
  const t = (await post("/api/tasks", { project_id: w.project.id, title: "Long talk", prompt: "say Ready." })).id;
  await post(`/api/tasks/${t}/start`);
  await waitFor(async () => { const v = await get(`/api/tasks/${t}`); return v.task.state !== "working" && v.turns?.length === 1; }, "the first turn");

  // Signed in on the sign-in page, at the address of a task: the page opens there.
  setPassword(1);
  const mine = await stream();
  await b.evaluate(`location.href = "http://lan.test:${port}/#task-${t}"`);
  await b.until("document.readyState === 'complete' && !!document.querySelector('#signin')", "the sign-in page", 20000);
  await b.evaluate("localStorage.setItem('workroom.setup', 'done')");
  await b.type("#password", secret(1));
  await b.click("#signin button");
  await b.wait(reply, 30000);
  ok(await b.evaluate("location.hash") === `#task-${t}`, "signing in keeps the place on the page the address names", await b.evaluate("location.href"));
  await live();
  await allHere(b);

  // The password is changed on the machine while a reply is being written.
  const other = await stream(await signIn(1));
  ok(other.status === 200 && mine.status === 200, "a signed-in browser and this machine's own user have the live stream");
  await b.write(reply, "half a reply");
  setPassword(2);
  await covered("the password changed: the open page asks to sign in, with no reload");
  await waitFor(async () => other.ended, "the old stream to end", 5000).catch(() => {});
  ok(other.ended, "the live stream of a sign-in made under the old password has ended");
  const had = other.text.length;
  await w.shot("sign-in-again.png");
  await post("/api/tasks", { project_id: w.project.id, title: "Not for the old sign-in", prompt: "say hello" });
  await waitFor(async () => /Not for the old sign-in|"state"/.test(mine.text.slice(-4000)), "this user's stream to say more", 5000).catch(() => {});
  ok(other.text.length === had && !mine.ended, "and gets no new event, while this machine's own user's stream goes on");
  await b.type("#signed-out-password", secret(1));
  await b.click("#signed-out-go");
  await b.until("/not the page password/.test(document.querySelector('#signed-out-password-err')?.textContent ?? '')", "the refusal", 10000);
  ok(await b.evaluate(`!!document.querySelector(${JSON.stringify(COVER)})`), "the old password is refused, and the page stays covered");
  await signInAgain(2);
  ok(await b.evaluate("location.hash") === `#task-${t}` && (await b.text(reply)) === "half a reply",
    "after signing in the person is where they were, with the reply they were writing", `${await b.evaluate("location.hash")} | ${await b.text(reply)}`);
  await live();
  await follows("and the page follows what happens again");

  // A message sent in the moment the sign-in ended, before the page knew.
  // The page's live stream ends with the sign-in, and the page then asks whether it is signed in: that question waits
  // here until the message is on its way, or on a slow machine the page covers itself first and Enter sends nothing.
  await b.evaluate(`(() => { const f = window.fetch; let sent; const first = new Promise((go) => { sent = go; });
    window.fetch = (u, o) => {
      const post = o?.method === "POST";
      if (!post && String(u) === "/api/signin") return first.then(() => f(u, o));
      const r = f(u, o);
      if (post && String(u).startsWith("/api/tasks/")) { window.fetch = f; sent(); }
      return r;
    }; })()`);
  await b.evaluate(`${signOut}.then(() => 1)`);
  await b.evaluate(`document.querySelector(${JSON.stringify(reply)}).focus()`);
  await b.key("Enter");
  await covered("signed out in another tab: the open page asks to sign in");
  await signInAgain(2);
  await b.until(`document.querySelector(${JSON.stringify(reply)})?.innerText.trim() === "half a reply"`, "the message back in the box", 10000).catch(() => {});
  ok((await b.text(reply)) === "half a reply" && (await get(`/api/tasks/${t}`)).turns.length === 1,
    "a message sent just as the sign-in ended was not sent, and is back in the box", await b.text(reply));
  ok(/sign-in had ended/.test(await b.text("#toast-text")), "and the page says why", await b.text("#toast-text"));
  await live();

  // Signed out in another tab, with a dialog open and half filled in. A press, Escape and the focus on the sign-in form
  // are not the dialog's.
  await b.evaluate("location.hash = 'orgs'");
  await b.click("#org-new", 20000);
  await b.wait("#org-form input", 10000);
  await b.type("#org-form input", "Half an organization");
  await b.evaluate(`${signOut}.then(() => 1)`);
  await covered("with a dialog open too");
  const spot = await b.evaluate("(() => { const r = document.querySelector('#signed-out-password').getBoundingClientRect(); return { x: r.x + 20, y: r.y + r.height / 2, on: document.elementFromPoint(r.x + 20, r.y + r.height / 2)?.id }; })()");
  ok(spot.on === "signed-out-password", "the form is over the dialog", JSON.stringify(spot));
  for (const type of ["mousePressed", "mouseReleased"]) await b.send("Input.dispatchMouseEvent", { type, x: spot.x, y: spot.y, button: "left", clickCount: 1 });
  await b.key("Escape"); await b.key("Escape");
  ok(await b.evaluate(`!!document.querySelector(${JSON.stringify(COVER)})`), "Escape does not put it away");
  // Typed with the keyboard where the focus is, and sent with Enter.
  await b.evaluate("document.querySelector('#signed-out-password').focus()");
  await b.send("Input.insertText", { text: secret(2) });
  await b.key("Enter");
  await b.gone("#signed-out", 10000);
  ok(await b.evaluate("document.querySelector('#org-form input')?.value") === "Half an organization", "the dialog is still open, with what was typed", await b.text("[data-slot=dialog-content]"));
  await live();

  // A restart is no sign-in that ended.
  await b.evaluate("window.__covers = 0; new MutationObserver(() => { if (document.querySelector('#signed-out')) window.__covers++; }).observe(document.body, { childList: true }); 1");
  // Meanwhile this browser's sign-in is made one not used for 6 days: a day is left of it, in the sessions file and of
  // the browser's cookie.
  const DAY = 24 * 3600, now = () => Math.floor(Date.now() / 1000);
  const kept = `${base}/page-sessions`;
  const cookie = async () => (await b.send("Network.getCookies", { urls: [`http://lan.test:${port}/`] })).cookies.find((c) => c.name === "workroom_session");
  const mineNow = await cookie();
  const key = createHash("sha256").update(mineNow.value).digest("hex");
  // The days left of it, as the file has them.
  const left = () => (Number(fs.readFileSync(kept, "utf8").split("\n").find((l) => l.startsWith(key))?.split(" ")[1]) - now()) / DAY;
  const cookieLeft = async () => ((await cookie()).expires - now()) / DAY;
  ok(await cookieLeft() < 7.01&& await cookieLeft() > 6.9, "the browser keeps the sign-in's cookie for 7 days", String(await cookieLeft()));
  await w.restart(async () => {
    await b.until("document.querySelector('#live')?.classList.contains('off')", "the page to say it is offline", 10000);
    fs.writeFileSync(kept, fs.readFileSync(kept, "utf8").replace(new RegExp(`^(${key}) \\d+`, "m"), `$1 ${now() + DAY}`));
    await b.send("Network.setCookie", { name: mineNow.name, value: mineNow.value, url: `http://lan.test:${port}/`, path: "/", httpOnly: true, sameSite: "Strict", expires: now() + DAY });
    await sleep(4000);
  });
  await live();
  ok(await b.evaluate("window.__covers") === 0 && await b.evaluate("document.querySelector('#org-form input')?.value") === "Half an organization",
    "while Workroom restarts the page says it is offline, asks for no password, and goes on by itself");
  await follows("and follows what happens after the restart");

  // Nor is a moment in which Workroom cannot read who the person is: the sign-in holds, and a call says to try again.
  // Longer than the stream goes without asking for its sign-in.
  const people = (from, to) => execFileSync("python3", ["-c",
    "import sqlite3, sys; c = sqlite3.connect(sys.argv[1], timeout=20); c.execute(f'ALTER TABLE {sys.argv[2]} RENAME TO {sys.argv[3]}'); c.commit()",
    `${base}/data/workroom.db`, from, to]);
  const asked = () => b.evaluate("fetch('/api/signin').then(async (r) => `${r.status} ${await r.text()}`)");
  people("people", "aside");
  try {
    const said = await asked();
    ok(/^503 .*try again/.test(said), "while it cannot be told who the person is, a call is told to try again", said);
    await sleep(3000);
  } finally { people("aside", "people"); }
  ok(/^200 .*"signed_in":true/.test(await asked()) && await b.evaluate("window.__covers") === 0, "the page asks for no password, and the sign-in still holds");
  await follows("and the page follows what happens as before");

  // Hours later, by the page's clock, with nobody at it: it reads what agents do, and scrolls by itself. None of that
  // is use. A press of a key is, and is told once for the hour, not once for each key.
  await b.evaluate(`(() => {
    const real = Date.now, f = window.fetch;
    window.__later = 0; Date.now = () => real() + window.__later;
    window.__calls = []; window.fetch = (p, o) => { window.__calls.push(String(p)); return f(p, o); };
    window.__used = () => window.__calls.filter((p) => p === "/api/used").length;
  })()`);
  const hours = (n) => b.evaluate(`window.__later += ${n} * 3600_000; 1`);
  await hours(2);
  await follows("an open page nobody uses still follows what happens");
  await b.evaluate("(() => { const e = document.createElement('div'); e.style.cssText = 'height:40px;overflow:auto'; e.innerHTML = '<p>a</p><p>b</p><p>c</p><p>d</p>'; document.body.append(e); e.scrollTop = 50; document.querySelector('#org-form input').click(); setTimeout(() => e.remove(), 100); })()");
  await sleep(500);
  ok(await b.evaluate("window.__calls.length > 0 && window.__used() === 0") && left() < 1.01 && await cookieLeft() < 1.01,
    "what the page does by itself is no use: the sign-in still ends when it would have", `${left()} ${await cookieLeft()} ${await b.evaluate("window.__calls.join(' ')")}`);
  await b.evaluate("document.querySelector('#org-form input').focus()");
  for (let i = 0; i < 6; i++) await b.key("ArrowDown");
  await waitFor(async () => left() > 6.9 && await cookieLeft() > 6.9, "the sign-in to last on", 5000).catch(() => {});
  ok(left() > 6.9 && await cookieLeft() > 6.9 && await cookieLeft() < 7.01, "a person's key press is use: the sign-in and its cookie have 7 days again", `${left()} ${await cookieLeft()}`);
  ok(await b.evaluate("window.__used()") === 1, "and six presses are told to the server once", String(await b.evaluate("window.__used()")));
  await hours(2);
  await b.send("Input.dispatchMouseEvent", { type: "mouseWheel", x: 200, y: 200, deltaX: 0, deltaY: 40 });
  await b.until("window.__used() === 2", "the scroll to be told", 5000).then(() => ok(true, "reading on, with the wheel, is use too"), (e) => ok(false, "reading on, with the wheel, is use too", e.message));
  const answered = (p) => new Promise((done, fail) => http.get({ host: "127.0.0.1", port, path: p, agent: false, headers: { host: `lan.test:${port}`, cookie: `workroom_session=${mineNow.value}` } },
    (r) => { r.resume(); done(`${r.statusCode} ${r.headers["set-cookie"] ?? "no cookie"}`); }).on("error", fail));
  const [load, read] = [await answered("/"), await answered("/api/state")];
  ok(/^200 workroom_session=.*Max-Age=604800/.test(load) && read === "200 no cookie", "loading the page sends the cookie again, a read of its own does not", `${load.replace(mineNow.value, "…")} | ${read.replace(mineNow.value, "…")}`);

  // The password cleared: there is nothing to sign in with, and the page says so until there is.
  setPassword(0);
  await covered("the password cleared: the page is covered");
  ok(await b.evaluate("!document.querySelector('#signed-out-password')") && /no page password|needs a page password|answers only requests/.test(await b.text("#signed-out")),
    "with no password to sign in with, it says what to do", await b.text("#signed-out"));
  setPassword(3);
  await b.wait("#signed-out-password", 15000);
  await signInAgain(3);
  ok(await b.evaluate("document.querySelector('#org-form input')?.value") === "Half an organization", "once there is one again, the page goes on");
} catch (e) { error = e; }
await w.done(error);
