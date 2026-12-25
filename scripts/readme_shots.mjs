// The README's pictures, taken from a made-up demo, never from a real Workroom: a plant shop that does not exist, its
// projects, agents, accounts and tasks, all invented here. The agents are the tests' stand-in for Claude Code
// (crates/workroom/tests/fake_claude.py), told what to say by SAYS below, so no model runs and nothing of this machine is
// read. The pictures land in docs/assets/, in light and dark:
//   make readme-shots      (or: node scripts/readme_shots.mjs target/debug/workroom docs/assets [ONE-PICTURE])
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { bootWorkroom, git, sleep, waitFor } from "../crates/workroom/tests/kitpage.mjs";
import { openBrowser } from "../crates/workroom/tests/browser.mjs";

const [, , , out = "docs/assets", only] = process.argv;
const TESTS = path.resolve(import.meta.dirname, "../crates/workroom/tests");

// What each agent does: by words of the task, and by the step's prompt where the task is in a workflow. The commands
// are fake_claude.py's; the first line whose words are all in the message is taken.
const PLAN = "You are planning an item", BUILD = "Do the work the plan below", CHECK = "You are checking work", DRAFT = "Write the draft the item asks for";
const lines = (...l) => l.join("\\n");
const SAYS = [
  [["gift card", PLAN], ["cost 0.31", "read src/checkout.js", `md ${lines("**The plan**", "", "1. Add a gift card field under the address.", "2. Take the card's balance off the total, never below $0.",
    "3. Say what is left on the card on the receipt.", "", "**Done when**", "", "1. A $20 card on a $34 order leaves $14 to pay.", "2. A $50 card on a $34 order leaves $16 on the card.", "3. The tests pass.")}`, "outcome ready"]],
  [["gift card", BUILD], ["cost 1.84", "read src/checkout.js", "md I'll start with the total, then the receipt.",
    `writenow src/giftcard.js ${lines("// Take a gift card off an order's total. What is left stays on the card.", "export function redeem(total, card) {", "  const used = Math.min(total, card.balance);", "  return { pay: total - used, left: card.balance - used };", "}")}`,
    `writenow src/checkout.js ${lines('import { redeem } from "./giftcard.js";', "", "export function checkout(items, card) {", "  const sum = items.reduce((all, item) => all + item.price * item.count, 0);", "  if (!card) return { pay: sum, left: 0 };", "  return redeem(sum, card);", "}")}`,
    `md ${lines("The total and the receipt are in:", "", "- A $20 card on a $34 order leaves **$14** to pay.", "- A $50 card on a $34 order leaves **$16** on the card.", "", "The tests are left. May I run them?")}`,
    "bashd Run the shop's tests|make test", "outcome done"]],
  [["out of stock", PLAN], ["cost 0.22", "md Show a label on the plant's page and stop it going in the basket.", "outcome ready"]],
  [["out of stock", BUILD], ["cost 0.97", `writenow src/stock.js ${lines("export const label = (plant) => (plant.count > 0 ? \"In stock\" : \"Back soon\");", "export const canBuy = (plant) => plant.count > 0;")}`, "md The label is on the plant's page, and a plant with none left can't go in the basket.", "outcome done"]],
  [["out of stock", CHECK], ["read src/stock.js", `md ${lines("Both lines of the plan hold.", "", "1. The label shows on the plant's page: **holds**.", "2. A plant with none left can't go in the basket: **holds**.", "", "Nothing outside the plan was changed.")}`, "outcome approve"]],
  [["tax", PLAN], ["cost 0.18", "md Round once, on the sum, not on each line.", "outcome ready"]],
  [["tax", BUILD], ["cost 0.64", "writenow src/tax.js export const tax = (sum) => Math.round(sum * 8.25) / 100;", "md The tax is rounded once now, on the sum.", "outcome done"]],
  [["tax", CHECK], ["read src/tax.js", "md Every line of the plan holds. The three orders that were a cent off now come out right.", "outcome approve"]],
  [["for later", PLAN], ["cost 0.27", "md A heart on each plant, and a page that lists the plants with one.", "outcome ready"]],
  [["photo", PLAN], ["cost 0.24", "md Smaller pictures first, the large one when it is opened.", "outcome ready"]],
  [["photo", BUILD], ["cost 0.52", "read src/photos.js", "md I'm making a small copy of each picture, so that a page of twenty loads at once.", "waitfor go", "outcome done"]],
  [["newsletter", DRAFT], ["cost 0.12", `writenow january.md ${lines("# What to do with your plants in January", "", "Water less, dust the leaves, and leave the repotting until March.")}`,
    `md ${lines("The January letter is written: 180 words, with one link to the winter care guide.", "", "> **What to do with your plants in January**", "> Water less, dust the leaves, and leave the repotting until March.")}`, "outcome done"]],
  [["courier", DRAFT], ["md I'm putting the three price lists into one table.", "waitfor go", "outcome done"]],
];
const files = {
  "README.md": "# The plant shop\n",
  Makefile: "test:\n\t@echo '14 tests passed'\n",
  "src/checkout.js": "export function checkout(items) {\n  const sum = items.reduce((all, item) => all + item.price * item.count, 0);\n  return { pay: sum };\n}\n",
  "src/photos.js": "export const photo = (plant) => `/photos/${plant.id}.jpg`;\n",
};

const inDays = (n) => new Date(Date.now() + n * 86400e3).toISOString().slice(0, 19) + "Z";

// The stand-in with its script in it: the page shows the person's own words, and the agent acts on these.
function agent(folder) {
  const file = path.join(folder, "claude");
  const whole = fs.readFileSync(path.join(TESTS, "fake_claude.py"), "utf8");
  const from = '    state["turns"] += 1\n    save_state(state)\n';
  const model = 'MODEL_ID = "stand-in-model"';
  if (whole.split(from).length !== 2 || !whole.includes(model)) throw new Error("fake_claude.py has changed: say here where a turn's prompt is read");
  const says = Buffer.from(JSON.stringify(SAYS)).toString("base64");
  fs.writeFileSync(file, whole.replace(model, 'MODEL_ID = os.environ.get("ANTHROPIC_MODEL") or "claude-opus-5-6"')
    .replace("9.9.9 (stand-in for Claude Code)", "2.1.358 (Claude Code)").replace(/2031-01-01T05:00:00Z/g, inDays(0.1)).replace(/2031-01-08T00:00:00Z/g, inDays(4)).replace("2031-01-01T00:00:00Z", inDays(300))
    // One of the two sign-ins has used less of its plan.
    .replace(/"(utilization|percent)": (37|85)/g, (_, key, n) => `"${key}": (${n === "37" ? 12 : 41} if "studio" in os.environ.get("CLAUDE_CONFIG_DIR", "") else ${n})`)
    .replace(from, `    import base64\n    prompt = "\\n".join(["quiet"] + next((does for words, does in json.loads(base64.b64decode("${says}")) if all(w in prompt for w in words)), ["md Done."]))\n${from}`), { mode: 0o755 });
  return file;
}

// The banner, drawn in the page itself so that it has the page's own letters. Styles are set one by one: the page's
// rules let no style in from text.
function banner(dark) {
  const el = (tag, style, ...inside) => { const e = document.createElement(tag); Object.assign(e.style, style); e.append(...inside); return e; };
  const mark = new DOMParser().parseFromString('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="68" height="68" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round"><path d="M12 3v4M12 17v4M3 12h4M17 12h4"/><circle cx="12" cy="12" r="4"/></svg>', "image/svg+xml").documentElement;
  const [ink, quiet, blue] = dark ? ["#f4f4f5", "#a8a8b0", "#6ba1ff"] : ["#0b0b0d", "#55555e", "#2c71e6"];
  for (const e of [document.documentElement, document.body]) e.style.background = "transparent";
  document.body.replaceChildren(el("div", { display: "flex", alignItems: "center", justifyContent: "center", gap: "44px", height: "300px" },
    el("div", { width: "124px", height: "124px", borderRadius: "30px", background: "#2c71e6", display: "grid", placeItems: "center" }, mark),
    el("div", {},
      el("div", { font: "700 88px/1 Inter, sans-serif", letterSpacing: "-0.035em", color: ink }, "Workroom"),
      el("div", { font: "400 30px/1.2 Inter, sans-serif", color: quiet, marginTop: "18px" }, "Your AI subscriptions and models, working as one team."),
      el("div", { font: "500 18px/1.2 ui-monospace, monospace", color: blue, marginTop: "16px" }, "your logins · your models · your workflows · your machine"))));
}

const modelServer = http.createServer((req, res) => { res.writeHead(200, { "content-type": "application/json" }); res.end('{"data":[{"id":"qwen4-35b"}]}'); });
await new Promise((r) => modelServer.listen(8010, "127.0.0.1", r));

let w, b;
async function demo() {
  w = await bootWorkroom("readme", { files: { "README.md": "# x\n" }, env: (base) => {
    // A home of the demo's own, with two sign-ins that are empty files.
    const home = path.join(base, "home"), bin = path.join(home, "bin");
    for (const folder of [bin, `${home}/.claude`, `${home}/logins/studio`]) fs.mkdirSync(folder, { recursive: true });
    for (const folder of [".claude", "logins/studio"]) fs.writeFileSync(`${home}/${folder}/.credentials.json`, "{}");
    return { HOME: home, WORKROOM_AGENT_PROGRAM: agent(bin), WORKROOM_AGENT_LOGIN_FILE: undefined, WORKROOM_AGENT_EGRESS: undefined, WORKROOM_RULES_EDITS: "allow" };
  } });
  const { get, post, base } = w;
  const accept = async () => post("/api/consent", { hash: (await get("/api/consent")).hash });
  const { id: org } = (await post("/api/orgs", { name: "Fern & Kettle", about: "A small plant shop: its site, its letters, its orders", notes: "Write plainly. Prices are in dollars." })).org;
  await post("/api/orgs", { name: "Side projects", about: "Weekend things" });
  await post("/api/accounts", { id: "studio", kind: "claude", label: "Work plan", login_dir: "~/logins/studio", offer: true });
  await post("/api/accounts", { id: "qwen", kind: "claude", label: "Qwen on this computer", base_url: `http://127.0.0.1:${modelServer.address().port}`, model: "qwen4-35b", context_tokens: 131072, offer: true });
  await accept();
  const agents = [["Planner", "Writes the plan and says when it is done", "studio"], ["Builder", "Makes the change the plan asks for", ""], ["Reviewer", "Checks the work against the plan", "qwen"], ["Writer", "Writes the shop's letters and posts", "qwen"]];
  for (const [name, about, account] of agents) await post(`/api/orgs/${org}/agents`, { name, about, kind: "claude", account, instructions: about });
  for (const id of ["plan-build-review", "draft-and-approve"]) await post(`/api/orgs/${org}/workflow-examples/${id}`, {});
  await post("/api/budgets", { id: "shop-month", scope: `org:${org}`, measure: "usd", limit: 40, period: "month" });
  const project = async (name, workflow, of) => {
    const folder = path.join(base, "home", name); fs.mkdirSync(folder, { recursive: true });
    for (const [file, text] of Object.entries(of)) { fs.mkdirSync(path.dirname(path.join(folder, file)), { recursive: true }); fs.writeFileSync(path.join(folder, file), text); }
    git(folder, "init", "-q", "-b", "main"); git(folder, "add", "-A"); git(folder, "commit", "-q", "-m", "first");
    const p = await post("/api/projects", { path: folder, start_tracking: false, org });
    await post(`/api/projects/${p.id}/settings`, { key: "workflow", value: workflow });
    return p.id;
  };
  const shop = await project("Shop site", "plan-build-review", files);
  const letters = await project("Newsletter", "draft-and-approve", { "README.md": "# Letters\n" });
  await accept();
  const task = async (project_id, title, prompt, to) => { const { id } = await post("/api/tasks", { project_id, title, prompt }); if (to) await post(`/api/tasks/${id}/move`, { step: to }); return id; };
  const at = (id, step) => waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.workflow?.step === step || v.workflow?.step?.id === step; }, `task ${id} to come to ${step}`);
  const say = (id, word) => waitFor(async () => { await post(`/api/tasks/${id}/outcome`, { word }); return true; }, `${word} for task ${id}`);
  const tasks = { shop, letters, org };
  await task(shop, "Put the opening hours in the footer", "Show the opening hours at the foot of every page.");
  await task(shop, "Ask for a review a week after an order", "Send one friendly mail a week after an order has come.");
  tasks.tax = await task(shop, "Fix the tax rounding on the receipt", "The tax on the receipt is a cent off for some orders.", "plan");
  await at(tasks.tax, "plan-ok"); await say(tasks.tax, "approve"); await at(tasks.tax, "approval"); await say(tasks.tax, "approve");
  tasks.stock = await task(shop, "Say when a plant is out of stock", "Say on the plant's page when it is out of stock, and don't let it go in the basket.", "plan");
  await at(tasks.stock, "plan-ok"); await say(tasks.stock, "approve"); await at(tasks.stock, "approval");
  tasks.later = await task(shop, "Let people keep a plant for later", "People ask for a way to keep plants for later.", "plan");
  await at(tasks.later, "plan-ok");
  tasks.photos = await task(shop, "Make the photo pages load faster", "The photo pages are slow on a phone. Make them load faster.", "plan");
  await at(tasks.photos, "plan-ok"); await say(tasks.photos, "approve");
  tasks.january = await task(letters, "Write the January newsletter", "Write the January newsletter: what to do with house plants this month. Under 200 words.", "draft");
  tasks.courier = await task(letters, "Compare three courier prices", "Compare the prices of three couriers for a 2 kg parcel.", "draft");
  await at(tasks.january, "approval");
  tasks.gift = await task(shop, "Let people pay with a gift card", "Let people pay with a gift card at the checkout. If the card holds more than the order costs, what is left stays on it.", "plan");
  await at(tasks.gift, "plan-ok"); await say(tasks.gift, "approve");
  await waitFor(async () => (await get(`/api/tasks/${tasks.gift}`)).permissions.length, "the builder's question");
  return tasks;
}

try {
  const t = await demo();
  b = await openBrowser(`${w.base}/chrome`);
  await b.send("Emulation.setScrollbarsHidden", { hidden: true });
  await b.goto(w.url);
  await b.evaluate(`localStorage.setItem("workroom.setup", "done"); localStorage.setItem("workroom.org", ${JSON.stringify(t.org)})`);
  // Each picture's name, its place in the page, the size of its window, and what is pressed first.
  const SHOTS = [
    ["overview", "overview", 1280, 800],
    ["task", `task-${t.gift}`, 1280, 800],
    ["board", "board?workflow=plan-build-review", 1500, 938],
    ["accounts", "accounts", 1500, 938],
    ["workflow", `workflows/${t.org}/draft-and-approve`, 1280, 800, ".react-flow__controls-fitview"],
  ];
  fs.mkdirSync(out, { recursive: true });
  const shoot = async (file) => {
    const { data } = await b.send("Page.captureScreenshot", { format: "webp", quality: 85 });
    fs.writeFileSync(file, Buffer.from(data, "base64"));
    console.log(file);
  };
  for (const scheme of ["light", "dark"]) {
    await b.media([{ name: "prefers-color-scheme", value: scheme }]);
    for (const [name, place, width, height, press] of SHOTS.filter(([n]) => !only || n === only)) {
      await b.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 2, mobile: false });
      await b.goto(`${w.url}#${place}`); await b.reload();
      await b.settle(); await sleep(2500);
      if (press) { await b.evaluate(`document.querySelector(${JSON.stringify(press)}).click()`); await sleep(1000); }
      await b.settle();
      const file = path.join(out, `${name}-${scheme}.webp`);
      await shoot(file);
    }
  }
  // Last, because the page is gone once a banner is drawn over it.
  if (!only || only === "banner") {
    await b.send("Emulation.setDeviceMetricsOverride", { width: 1280, height: 300, deviceScaleFactor: 2, mobile: false });
    await b.send("Emulation.setDefaultBackgroundColorOverride", { color: { r: 0, g: 0, b: 0, a: 0 } });
    if (only) await b.goto(w.url);
    for (const scheme of ["light", "dark"]) {
      await b.evaluate(`(${banner})(${scheme === "dark"})`);
      await sleep(300);
      await shoot(path.join(out, `banner-${scheme}.webp`));
    }
  }
  if (b.errors.length) throw new Error(`the page said: ${b.errors.join(" | ")}`);
} catch (e) { console.error("%s\n%s", e?.stack ?? e, w?.out().slice(-1500) ?? ""); process.exitCode = 1; }
await b?.close(); await w?.stop(); modelServer.close();
process.exit();
