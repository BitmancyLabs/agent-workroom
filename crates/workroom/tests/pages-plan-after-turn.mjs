// seconds: 20
// fits: crates/workroom/src/engine/plan_usage/kept.rs crates/workroom/src/engine/plan_usage/mod.rs crates/workroom/web-app/src/pages/Accounts.tsx
// Accounts refreshes how much of a plan is used after a turn of an account ends, for every program that reports it,
// without pressing anything. Claude turns' live numbers stay beside the program's own until a newer answer comes.
//   node pages-plan-after-turn.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import path from "node:path";
import { startWorkroom, waitFor } from "./kitpage.mjs";

const claudeDir = (base) => `${base}/person/.claude`;
const agyAsked = (base) => `${base}/agy-asked`;
const agyUsage = (base) => `${base}/agy-usage.json`;
const claudeAsked = (base) => `${claudeDir(base)}/plan-asked`;
const agyJson = (remaining) => JSON.stringify({
  command: { name: "usage", data: { groups: [
    { display_name: "Gemini Models", buckets: [{ bucket_id: "g-week", window: "weekly", remaining_fraction: remaining }] },
  ] } },
});
const claudeJson = (weekly, slow = 0) => JSON.stringify({
  slow,
  rate_limits: { seven_day: { utilization: weekly, resets_at: "2099-01-01T00:00:00Z" } },
});

let clock;
const w = await startWorkroom("pages-plan-after-turn", { env: (base) => {
  fs.mkdirSync(claudeDir(base), { recursive: true });
  fs.writeFileSync(`${claudeDir(base)}/.credentials.json`, "made-up sign-in\n");
  fs.writeFileSync(`${claudeDir(base)}/plan-usage.json`, claudeJson(40));
  fs.writeFileSync(agyUsage(base), agyJson(1.0));
  fs.writeFileSync(agyAsked(base), "");
  fs.writeFileSync(clock = `${base}/clock`, "0");

  // Single stand-in `agy` file bound into the sandbox: answers plan commands and runs fake_acp.py for turns.
  const bin = `${base}/bin`;
  fs.mkdirSync(bin, { recursive: true });
  const fakeAcp = fs.readFileSync(path.join(import.meta.dirname, "fake_acp.py"), "utf8");
  const shim = [
    "import sys",
    "if sys.argv[1:] == ['--version']:",
    "    print('agy 1.5.22 (stand-in)'); raise SystemExit(0)",
    "if sys.argv[1:] == ['login', '--status']:",
    "    raise SystemExit(0)",
    "if sys.argv[1:] == ['usage', '--json']:",
    `    open(${JSON.stringify(agyAsked(base))}, 'a').write('asked\\n')`,
    `    print(open(${JSON.stringify(agyUsage(base))}).read(), end=''); raise SystemExit(0)`,
    "",
  ].join("\n");
  const nl = fakeAcp.indexOf("\n");
  fs.writeFileSync(`${bin}/agy`, fakeAcp.slice(0, nl + 1) + shim + fakeAcp.slice(nl + 1), { mode: 0o755 });

  return {
    HOME: `${base}/person`,
    PATH: `${bin}:${process.env.PATH}`,
    WORKROOM_AGENT_LOGIN_FILE: undefined,
    WORKROOM_TEST_CLOCK_FILE: clock,
  };
} });
const { b, ok, get, post } = w;
const AGY_ROW = "#account-list li[data-account=antigravity]";
const CLAUDE_ROW = "#account-list li[data-account=claude]";
const CLAUDE_SAID = `${CLAUDE_ROW} [data-from-turn]`;
const countLines = (file) => fs.existsSync(file) ? fs.readFileSync(file, "utf8").split("\n").filter(Boolean).length : 0;

try {
  await post("/api/settings", { key: "agent.kinds", value: "claude,antigravity" });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  await w.open("accounts");
  await b.until(`/Gemini, weekly\\s+0% used/.test(document.querySelector('${AGY_ROW}')?.innerText ?? '')`, "Antigravity's first number", 20000);
  await b.until(`/Weekly limit\\s+40% used/.test(document.querySelector('${CLAUDE_ROW}')?.innerText ?? '')`, "Claude's first number", 20000);
  const agyBefore = countLines(agyAsked(w.base));

  // Past the 1-minute turn wait, still well under the 5-minute age: ending a turn refreshes Antigravity by itself.
  fs.writeFileSync(agyUsage(w.base), agyJson(0.978));
  fs.writeFileSync(clock, "65");
  const at = await post("/api/tasks", { project_id: w.project.id, title: "Uses Gemini", kind: "antigravity", prompt: "say done" });
  await post(`/api/tasks/${at.id}/start`);
  await waitFor(async () => (await get(`/api/tasks/${at.id}`)).task.state === "idle", "the Antigravity turn to end");
  await b.until(`/Gemini, weekly\\s+2% used/.test(document.querySelector('${AGY_ROW}')?.innerText ?? '')`, "Antigravity's weekly number after the turn", 20000);
  ok(countLines(agyAsked(w.base)) === agyBefore + 1, "Antigravity was asked once more after the turn ended", `${agyBefore} -> ${countLines(agyAsked(w.base))}`);

  // A Claude turn reports newer numbers live; when it ends and the program answers slowly, those stay until a newer answer arrives.
  const ct = await post("/api/tasks", { project_id: w.project.id, title: "Claude live", prompt: "planused 0.42 0.634\nwaitfor go" });
  await post(`/api/tasks/${ct.id}/start`);
  await b.until(`(document.querySelector('${CLAUDE_SAID}')?.innerText ?? '').includes('Weekly limit 63% used')`, "Claude's live turn numbers", 20000);
  const claudeBefore = countLines(claudeAsked(w.base));
  fs.writeFileSync(`${claudeDir(w.base)}/plan-usage.json`, claudeJson(70, 6));
  fs.writeFileSync(clock, "130");
  await w.go(ct.id);
  await waitFor(async () => countLines(claudeAsked(w.base)) > claudeBefore, "Claude to be asked after its turn ended", 20000);
  ok((await b.text(CLAUDE_SAID)).includes("Weekly limit 63% used"), "Claude's live numbers stay while the program is asked", await b.text(CLAUDE_SAID));
  await b.until(`/Weekly limit\\s+70% used/.test(document.querySelector('${CLAUDE_ROW}')?.innerText ?? '')`, "Claude's newer answer from the program", 20000);
  await b.until(`!document.querySelector('${CLAUDE_SAID}')`, "Claude's older live numbers to go once the program answered", 20000);
} catch (e) { await w.done(e); }
await w.done();
