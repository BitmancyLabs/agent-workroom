// Setup's checks on a computer where Claude Code cannot run commands and another agent on offer can work
// (few_namespaces.py): the page says so as a warning, "How to fix" shows what to do, the sum under the checks names it
// and does not say that nothing blocks agents, and the steps go on. Once Claude Code is the only agent on offer, the
// same is what blocks.
//   node pages-commands.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import path from "node:path";
import { startWorkroom } from "./kitpage.mjs";

const program = path.resolve(process.argv[2]);
process.argv[2] = path.join(import.meta.dirname, "few_namespaces.py");
// A stand-in named as Copilot CLI's program is, alone in a folder at the front of the PATH.
const bin = fs.mkdtempSync("/var/tmp/workroom-commands-bin-");
process.on("exit", () => fs.rmSync(bin, { recursive: true, force: true }));
fs.writeFileSync(`${bin}/copilot`, "#!/bin/sh\ncase \"$1\" in --version) echo 'GitHub Copilot CLI 1.0.129 (stand-in)';; *) exit 2;; esac\n", { mode: 0o755 });
const w = await startWorkroom("pages-commands", { env: { FEW_NAMESPACES_OF: program, PATH: `${bin}:${process.env.PATH}` } });
const { b, ok, post } = w;
const sum = () => b.text("#su-checks-sum");
const sign = () => b.evaluate("document.querySelector('.su-check[data-check=commands] .sign')?.className ?? 'no such check'");
const again = async () => {
  await b.evaluate("[...document.querySelectorAll('#su-checks button')].find((x) => x.textContent === 'Check again').click()");
  await b.until("!document.querySelector('#su-checks-sum')", "the checks to begin again", 5000);
  await b.wait("#su-checks-sum", 30000);
};
try {
  await post("/api/settings", { key: "agent.kinds", value: "copilot" });
  await w.open("overview");
  await b.click("#settings-open"); await b.click("#setup-open"); await b.wait("#setup:not([hidden])", 5000);
  await b.click("#su-next"); await b.wait("#su-checks-sum", 30000);
  const words = await b.text(".su-check[data-check=commands]");
  ok(/\bwarn\b/.test(await sign()) && /Claude Code can't run commands on this computer/.test(words), "the checks warn that Claude Code can't run commands here", `${await sign()} ${words}`);
  await b.click(".su-check[data-check=commands] button");
  const fix = await b.text(".su-check[data-check=commands] .pc-fix");
  ok(/user\.max_user_namespaces/.test(fix) && /Other agents are not affected/.test(fix), "How to fix shows what to do, for what stopped it", fix);
  ok(/Claude Code can't run commands here; nothing blocks the other agents/.test(await sum()), "the sum names Claude Code, and says the other agents are not blocked", await sum());
  await w.shot("setup-commands.png");
  await b.click("#su-next"); await b.wait("#su-accounts-now", 20000);
  ok(/Step 3 of 8/.test(await b.text("#su-stepno")), "setup goes on", await b.text("#su-stepno"));

  await post("/api/settings", { key: "agent.kinds", unset: true });
  await b.click("#su-back"); await b.wait("#su-checks-sum", 30000); await again();
  ok(/\bbad\b/.test(await sign()) && /something blocks agents/.test(await sum()), "with Claude Code alone on offer, it blocks", `${await sign()} ${await sum()}`);

  // Workroom runs behind a program of the test's here: stopped as every page test stops it, nothing of it stays.
  const running = () => fs.readdirSync("/proc").filter((p) => /^\d+$/.test(p)).flatMap((p) => {
    try { const said = fs.readFileSync(`/proc/${p}/cmdline`, "utf8").replaceAll("\0", " "); return said.includes(`${w.base}/data`) ? [`${p}: ${said}`] : []; } catch { return []; }
  });
  const before = running();
  await b.send("Page.navigate", { url: "about:blank" }); await w.stop();
  ok(before.some((p) => p.includes(`${program} start`)) && running().length === 0, "once the test stops it, nothing of Workroom is left running", JSON.stringify([before, running()]));
  await w.done();
} catch (e) { await w.done(e); }
