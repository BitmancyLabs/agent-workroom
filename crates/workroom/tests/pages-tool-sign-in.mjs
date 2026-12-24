// seconds: 30
// fits: crates/workroom/web-app/src/pages/tool-sign-in.tsx crates/workroom/web-app/src/pages/added-tools.tsx crates/workroom/src/engine/services/connect.rs crates/workroom/tests/servicelib.py crates/workroom/tests/services.mjs
// Signing in to a service on the Tools page, on a phone and at a desktop's width: its row says that it wants that, the
// form says where and for what before anything opens, the person comes back by themselves or by the pasted address,
// signs in again for more rights and after it ended, and signs out. The page is told of nothing that was given.
//   node pages-tool-sign-in.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { startWorkroom } from "./kitpage.mjs";
import { startServices } from "./services.mjs";

const HOST = "notes.example", DOOR = "door.example";
const away = await startServices(`${HOST}@${DOOR}`);
const w = await startWorkroom("pages-tool-sign-in", { env: { ...away.env, WORKROOM_TEST_FRESH_MS: "0" } });
const { b, ok, get, post, fits, answer, press, noDialog } = w;
const ROW = "#tool-list li[data-tool=our-notes]", FORM = "#tool-sign-in-form", BACK = `${FORM} input[name=tool-sign-in-back]`;
const tool = async () => (await get("/api/mcp")).tools.find((t) => t.id === "our-notes");
const row = () => b.text(ROW), form = () => b.text(FORM);
const accept = async () => post("/api/consent", { hash: (await get("/api/consent")).hash });
const menu = async (what) => {
  await b.evaluate(`document.querySelector("${ROW}").scrollIntoView({ block: "center" })`); await b.settle();
  await b.tap(`${ROW} button[aria-label^='More for']`);
  await b.click(`#${what}-our-notes`);
};
const readAgain = async () => {
  await b.until("/asks you again/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the note that says to read it again", 15000);
  await press("Later"); await noDialog(); await accept();
};
// The second press opens the service's own page, which is no page of this test: it is kept here instead.
const opens = async () => {
  await b.evaluate("window.__opened = []; window.open = (...a) => { window.__opened.push(a); return null; }; void 0");
  await b.click(`${FORM} button[type=submit]`); await b.wait(BACK);
  const all = await b.evaluate("window.__opened");
  return { all, address: all[0]?.[0] };
};
const begin = async () => { await b.click(`${FORM} button[type=submit]`); await b.wait("#tool-sign-in-where", 10000); };

async function walk(width, height, at) {
  const phone = width < 641;
  await b.viewport(width, height, phone);
  await post("/api/mcp", { name: "Our notes", url: `https://${HOST}/mcp`, users: { every: true } });
  await accept(); await post("/api/mcp/our-notes/look");
  await w.open("tools"); await b.reload(); await b.wait(ROW, 10000);
  await b.click(`${ROW} button[aria-expanded]`); await b.wait("#tool-sign-in-line-our-notes");
  let words = await row();
  ok(/Wants a sign-in/.test(words) && /wants you to sign in on its own page/.test(words) && /Give it a key/.test(words), `${at}: a service that wants a sign-in says so in its row`, words);
  ok(await fits(), `${at}: the row does not run off the side`);

  // The first press looks for the place and changes nothing.
  await b.click("#tool-sign-in-line-our-notes"); await b.wait("#tool-key-orgs");
  words = await form();
  ok(/never sees your password/.test(words) && /Only the agents of the organization “Default”/.test(words) && /asks you again/.test(words), `${at}: the form says what a sign-in is, and whose agents it is for`, words);
  await w.shot(`tool-sign-in-start-${width}.png`);
  await begin();
  words = await form();
  ok(words.includes(`You sign in at ${DOOR}`) && /notes:read/.test(words) && !/offline_access/.test(words) && /stay signed in/.test(words) && !(await tool()).sign_in, `${at}: then where the person signs in and for what, before anything opens`, words);
  ok(!(await b.evaluate(`!!document.querySelector("${BACK}")`)) && await fits(), `${at}: with nothing to paste yet, and nothing off the side`);
  await w.shot(`tool-sign-in-where-${width}.png`);
  const { all, address } = await opens();
  ok(all.length === 1 && address.startsWith(`https://${DOOR}/go?`) && all[0][1] === "_blank" && /noopener/.test(all[0][2]), `${at}: the second press opens it in a tab of its own`, JSON.stringify(all));
  await w.shot(`tool-sign-in-opened-${width}.png`);
  const back = await away.approve(DOOR, address, ["notes:read"]);
  if (phone) {
    // On another device the last page does not open: its address is pasted.
    await b.type(BACK, "https://notes.example/somewhere");
    await b.click(`${FORM} button[type=submit]`);
    await b.until(`/not the address of the page that did not open/.test(document.querySelector("${FORM}").innerText)`, "another address to be refused", 5000);
    ok(true, `${at}: another address is not taken, and the sign-in still waits`);
    await b.type(BACK, back);
    ok(/Finish/.test(await form()), `${at}: with an address pasted, the button finishes it`);
    await b.click(`${FORM} button[type=submit]`);
  } else {
    const r = await fetch(back);
    ok(r.ok && /You are signed in/.test(await r.text()), `${at}: on this computer the browser comes back by itself`);
  }
  await readAgain();
  await b.wait(`${ROW} [data-offered=find]`, 10000);
  words = await row();
  ok(/Ready/.test(words) && words.includes(`Signed in at ${DOOR}, `) && /for the agents of “Default”\./.test(words) && (await tool()).sign_in.usable, `${at}: the row says that it is signed in, where, and for whom`, words);
  ok(await fits(), `${at}: nor does that row run off the side`);
  await b.evaluate("document.querySelector('#tool-list').scrollIntoView({ block: 'start' })");
  await w.shot(`tool-sign-in-row-${width}.png`);

  // The service wants more than was given: said, and asked for when the person signs in again.
  await away.set(HOST, { needs: { "tools/list": "notes:write" } });
  await b.click("[data-look=our-notes]");
  await b.until(`/Wants more rights/.test(document.querySelector("${ROW}").innerText)`, "the row to say that it wants more", 10000);
  await b.click("#tool-sign-in-line-our-notes"); await b.wait(`${FORM} [data-more]`);
  ok(/notes:write/.test(await b.text(`${FORM} [data-more]`)) && /Signed in at/.test(await row()), `${at}: the form names what the service wanted`, await form());
  await begin(); await fetch(await away.approve(DOOR, (await opens()).address)); await noDialog();
  await b.until(`/Ready/.test(document.querySelector("${ROW}").innerText)`, "the row to be ready again", 10000);
  ok((await tool()).sign_in.rights.includes("notes:write"), `${at}: signed in again it has them, with nothing to read again`, JSON.stringify((await tool()).sign_in));
  await away.set(HOST, { needs: {} });

  // Ended by the place: said, and gone once signed in again.
  // One that was given a moment ago is not renewed, so this one is made older.
  const kept = `${w.base}/data/keys/signins/our-notes.json`, had = JSON.parse(fs.readFileSync(kept, "utf8"));
  fs.writeFileSync(kept, JSON.stringify({ ...had, renewed: had.renewed - 600 }));
  await away.set(DOOR, { open: {}, fails: "invalid_grant" });
  await b.click("[data-look=our-notes]"); await b.wait(`${ROW} [data-sign-in=ended]`, 10000);
  words = await row();
  ok(/Its sign-in has ended\. Nothing is sent to it until you sign in again\./.test(words) && !/Signed in at/.test(words), `${at}: a sign-in that ended is said to have`, words);
  await w.shot(`tool-sign-in-ended-${width}.png`);
  await away.set(DOOR, { fails: null });
  await b.click("#tool-sign-in-line-our-notes"); await b.wait(FORM); await begin();
  await fetch(await away.approve(DOOR, (await opens()).address)); await noDialog();
  await b.wait(`${ROW} [data-sign-in=kept]`, 10000);

  // Given up at the service: said, and it can be begun again.
  await b.click("#tool-sign-in-line-our-notes"); await b.wait(FORM); await begin();
  const no = new URL((await opens()).address), refusal = new URL(no.searchParams.get("redirect_uri"));
  for (const [k, v] of [["error", "access_denied"], ["state", no.searchParams.get("state")], ["iss", `https://${DOOR}`]]) refusal.searchParams.set(k, v);
  await fetch(refusal);
  await b.until(`!document.querySelector("${BACK}") && !!document.querySelector("${FORM} [role=alert]")`, "the form to say that it was refused", 10000);
  words = await form();
  ok(/Continue/.test(words) && (await tool()).sign_in.usable, `${at}: a no at the service is said, and the sign-in that was there stays`, words);
  // Closed, nothing waits any more.
  await begin(); await press("Cancel"); await noDialog();
  await b.until("fetch('/api/mcp/our-notes/connect').then((r) => r.json()).then((d) => d.stage === 'none')", "nothing to wait any more", 5000);
  ok(true, `${at}: closing the form gives the sign-in up`);

  // Begun again somewhere else for the same tool: this form says so, and what it does then leaves the other one alone.
  await b.click("#tool-sign-in-line-our-notes"); await b.wait(FORM); await begin();
  const second = await post("/api/mcp/our-notes/connect", { orgs: ["default"] });
  await b.until(`/begun again somewhere else/.test(document.querySelector("${FORM}").innerText)`, "the form to say that another was begun", 10000);
  await press("Cancel"); await noDialog();
  const now = await get("/api/mcp/our-notes/connect");
  ok(now.stage === "waiting" && now.back === second.back, `${at}: a sign-in begun somewhere else is said, and closing this form does not end it`, JSON.stringify(now));
  await post("/api/mcp/our-notes/connect/stop");

  // A key takes its place, and says so.
  await menu("tool-key"); await b.wait("#tool-key-form");
  ok(/takes the place of the sign-in/.test(await b.text("#tool-key-form")), `${at}: the form of a key says that it takes the sign-in's place`);
  await press("Cancel"); await noDialog();

  // Signed out: said, and it can be signed in to again.
  await menu("tool-sign-out"); await b.wait("[data-slot=alert-dialog-content]");
  await answer("Sign out");
  await b.until(`!/Signed in at/.test(document.querySelector("${ROW}").innerText)`, "the row to say that it is signed out", 10000);
  words = await row();
  ok(/Nothing is sent to it until/.test(words) && !(await tool()).sign_in && !!(await b.evaluate("!!document.querySelector('#tool-sign-in-line-our-notes')")), `${at}: signed out, the row says so and offers it again`, words);
  await w.shot(`tool-sign-in-out-${width}.png`);
  const seen = JSON.stringify([await get("/api/mcp"), await get("/api/record?limit=1000"), await get("/api/state"), await get("/api/mcp/our-notes/connect")]) + await b.evaluate("document.documentElement.outerHTML");
  const secrets = await away.words(DOOR);
  ok(secrets.length > 2 && !secrets.some((x) => seen.includes(x)), `${at}: the page is told of nothing that was given`);
  await w.open("overview");
  await post("/api/mcp/our-notes/remove");
}

let error;
try {
  await walk(390, 844, "phone");
  await walk(1280, 900, "desktop");
} catch (e) { error = e; }
await w.done(error);
