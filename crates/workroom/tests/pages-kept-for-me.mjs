// seconds: 25
// fits: crates/workroom/web-app/src/pages/account-reported.tsx crates/workroom/src/engine/kept_for_me.rs
// "Keep part of it for me" on an account's row of Accounts, as a person uses it: set, refused, changed and cleared, at a
// desktop's and a phone's width, and still there after a reload; an account that doesn't say how much is used says so.
//   node pages-kept-for-me.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { startWorkroom } from "./kitpage.mjs";

// The default login of a home folder of this test's own: the stand-in agent reads there how much is used.
const login = (base) => `${base}/person/.claude`;
const w = await startWorkroom("pages-kept-for-me", { env: (base) => {
  fs.mkdirSync(login(base), { recursive: true });
  fs.writeFileSync(`${login(base)}/.credentials.json`, "made-up sign-in\n");
  return { HOME: `${base}/person`, WORKROOM_AGENT_LOGIN_FILE: undefined };
} });
const { b, ok, get } = w;
const ROW = "#account-list li[data-account=claude]", KEEP = `${ROW} [data-keep]`, FIELD = "#account-keep-claude-percent";
const usage = (words) => fs.writeFileSync(`${login(w.base)}/plan-usage.json`, JSON.stringify(words));
const kept = async () => (await get("/api/accounts")).accounts.find((a) => a.id === "claude").keep.percent;
const shows = (n) => b.until(`document.querySelector('${KEEP}')?.dataset.keep === '${n}'`, `the row to show ${n}`, 20000);
const open = async () => { await w.open("accounts"); await b.wait(KEEP, 20000); };
const save = (words) => b.type(FIELD, words).then(() => b.click(`${ROW} [data-keep-form] button[type=submit]`));

try {
  usage({ rate_limits: { seven_day: { utilization: 40, resets_at: "2099-01-01T00:00:00Z" } } });
  for (const [name, width, height] of [["desktop", 1280, 900], ["phone", 390, 844]]) {
    await b.viewport(width, height, name === "phone");
    await open();
    ok((await b.text(KEEP)).trim() === "Keep part of it for me", `${name}: nothing is kept until the person says so`, await b.text(KEEP));

    // Set, with a number it does not take first.
    await b.click("#account-keep-claude");
    await b.wait(FIELD);
    ok(/work you didn’t ask for .* waits until the limit resets/.test(await b.text(`${ROW} [data-keep-form]`)), `${name}: the form says what it does`);
    await save("100");
    await b.wait(`${ROW} [data-keep-form] [role=alert]`);
    ok(/from 1 to 99/.test(await b.text(`${ROW} [data-keep-form] [role=alert]`)) && (await kept()) === null, `${name}: 100 is refused, in words, and nothing is kept`);
    await w.shot(`kept-for-me-${name}.png`);
    await save("20");
    await shows(20);
    ok(/You keep the last 20% for yourself/.test(await b.text(KEEP)) && (await kept()) === 20, `${name}: the row says how much is kept`, await b.text(KEEP));
    await b.reload(); await open();
    await shows(20);
    ok(true, `${name}: it is still there after a reload`);

    // Changed, then cleared.
    await b.click("#account-keep-claude");
    await b.wait(FIELD);
    ok((await b.evaluate(`document.querySelector('${FIELD}').value`)) === "20", `${name}: Change starts with the number that is set`);
    await save("35");
    await shows(35);
    const over = await b.evaluate("document.documentElement.scrollWidth - document.documentElement.clientWidth");
    ok((await kept()) === 35 && over <= 0, `${name}: it is changed, and the page is no wider than the screen`, `${over}px too wide`);
    await b.click("#account-keep-claude");
    await b.click(`${ROW} [data-keep-clear]`);
    await shows("none");
    await b.reload(); await open();
    await shows("none");
    ok((await kept()) === null, `${name}: Keep nothing takes it away, also after a reload`);
  }

  // An account that gives no answer: what is set holds nothing, and the row says so where it is set.
  await b.viewport();
  await w.restart(() => usage({ fails: true }));
  await open();
  await b.click("#account-keep-claude");
  await save("20");
  await shows(20);
  ok(/doesn’t say now how much is used: until it does, nothing new is held back/.test(await b.text(KEEP)), "an account that doesn't say how much is used says so beside the setting", await b.text(KEEP));
} catch (e) { await w.done(e); }
await w.done();
