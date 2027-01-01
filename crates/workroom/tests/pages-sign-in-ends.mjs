// seconds: 6
// fits: crates/workroom/web-app/src/shell/Bell.tsx
// The bell tells of an account's sign-in that ends in two days, in words that are seen whole; pressing it opens Accounts.
import fs from "node:fs";
import { startWorkroom } from "./kitpage.mjs";

const w = await startWorkroom("sign-in-ends", { env: (base) => {
  fs.mkdirSync(`${base}/me/.claude`, { recursive: true });
  fs.writeFileSync(`${base}/me/.claude/.credentials.json`, "made-up sign-in\n");
  fs.writeFileSync(`${base}/me/.claude/sign-in-ends`, new Date(Date.now() + 2 * 24 * 3600 * 1000).toISOString());
  return { HOME: `${base}/me`, WORKROOM_AGENT_LOGIN_FILE: undefined };
} });
const { b, ok } = w, ROW = "#notices [data-kind=sign_in]";
try {
  await w.open("overview");
  await b.until(`document.querySelector('#bell [data-unread]')?.dataset.unread === '1'`, "the count", 20000);
  await b.click("#bell");
  await b.wait(ROW, 5000);
  const cut = await b.evaluate(`[...document.querySelectorAll('${ROW} .line-clamp-2')].some((e) => e.scrollHeight > e.clientHeight + 1)`);
  ok(/The sign-in of Claude Code ends on \d{4}-/.test(await b.text(ROW)) && !cut, "the bell names the account, and no word is cut off", await b.text(ROW));
  await b.click(`${ROW} button`);
  await b.wait("#view-accounts:not([hidden])", 10000);  // Pressing it opens the Accounts page.
} catch (e) { await w.done(e); }
await w.done();
