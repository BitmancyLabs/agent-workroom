// seconds: 15
// Choosing which account searches in Settings -> Network: plain-words note, no auto-pick, eligible and greyed accounts,
// empty state when none can search, removed account warning, at desktop and phone widths.
//   node pages-search-account.mjs WORKROOM
import fs from "node:fs";
import path from "node:path";
import { startWorkroom, waitFor } from "./kitpage.mjs";

let homeDir;
const writeCfg = (base, text) => {
  homeDir = path.join(base, "me");
  fs.mkdirSync(path.join(homeDir, ".claude"), { recursive: true });
  fs.writeFileSync(path.join(homeDir, ".claude", ".credentials.json"), "made up\n");
  fs.writeFileSync(path.join(base, "settings.toml"), text);
};

const w = await startWorkroom("pages-search-account", {
  env: (base) => {
    writeCfg(base, [
      "[agent]",
      'kinds = "claude,bare,srv,out"',
      "[accounts.bare]", 'kind = "claude"', 'label = "No folder"',
      "[accounts.srv]", 'kind = "claude"', 'label = "Local model"', 'base_url = "http://127.0.0.1:9"', 'model = "m"',
      "[accounts.out]", 'kind = "claude"', 'label = "Signed out"', 'login_dir = "~/out"',
    ].join("\n") + "\n");
    return { HOME: homeDir, WORKROOM_AGENT_LOGIN_FILE: undefined };
  },
});
const { b, ok, get, post, pick } = w;
const row = (key) => `#settings .setting[data-key="${key}"]`;
const value = async (key) => (await get("/api/settings")).settings.find((r) => r.key === key)?.file_value ?? null;
const box = "[data-search-accounts]:not([hidden])";

let error;
try {
  await w.open("overview");
  await b.click("#settings-open"); await b.wait(row("web.search"), 10000);
  await b.type("#settings-find", "web.account"); await b.wait(box, 10000);
  await b.click('[data-search-account="claude"] button');
  await waitFor(async () => (await value("web.search")) === "account" && (await value("web.account")) === "claude", "search pick saved", 10000);
  ok(true, "picking an account from Settings search saves both settings");
  await post("/api/settings", { key: "web.search", unset: true });
  await post("/api/settings", { key: "web.account", unset: true });
  await b.click("#settings-close");
  await b.click("#settings-open"); await b.wait(row("web.search"), 10000);
  await pick(row("web.search"), "One of your accounts");
  await b.wait(box, 10000);
  const words = await b.text(box);
  ok(/company behind that account/.test(words) && /takes a little of its plan/.test(words) && /never uses paid extra use/.test(words),
    "plain-words note explains where search words go, plan use, and no paid extra use", words);
  ok((await value("web.search")) === null && (await value("web.account")) === null,
    "nothing is picked or saved automatically even when only one account can search");
  const bareText = await b.text('[data-search-account="bare"]');
  const srvText = await b.text('[data-search-account="srv"]');
  const outText = await b.text('[data-search-account="out"]');
  ok(bareText.includes("`claude`") && srvText.includes("model server") && outText.includes("not signed in"),
    "ineligible accounts stand greyed with their exact reasons", JSON.stringify([bareText, srvText, outText]));
  for (const width of [390, 1280]) {
    await b.viewport(width, 844, width === 390);
    await b.settle();
    ok(await w.fits(), `no horizontal overflow at ${width}px`);
  }
  await b.click('[data-search-account="claude"] button');
  await waitFor(async () => (await value("web.search")) === "account" && (await value("web.account")) === "claude", "account saved", 10000);
  await b.wait("#settings-consent:not([hidden]) button", 10000);
  ok(true, "picking an eligible account saves both settings and asks for consent again");

  // Removed account: settings show the refusal in place.
  const cfgPath = path.join(path.dirname(homeDir), "settings.toml");
  fs.writeFileSync(cfgPath, fs.readFileSync(cfgPath, "utf8").replace('account = "claude"', 'account = "gone"'));
  await b.click("#settings-close");
  await b.click("#settings-open"); await b.wait(`${box} [role="alert"]`, 10000);
  ok(/No account named/.test(await b.text(`${box} [role="alert"]`)), "removed account is reported in place");

  // No eligible account: show the one-sentence empty state and what to do.
  fs.rmSync(path.join(homeDir, ".claude", ".credentials.json"));
  await b.click("#settings-close");
  await b.click("#settings-open"); await b.wait(`${box} [data-search-no-account]`, 10000);
  ok(/No account can search right now/.test(await b.text(`${box} [data-search-no-account]`)), "empty state explains what to do");
} catch (e) { error = e; }
await w.done(error);
