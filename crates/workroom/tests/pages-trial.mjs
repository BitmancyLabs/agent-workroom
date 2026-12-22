// A computer where the trial of Claude Code's commands hangs (hanging_sandbox.py), with Claude Code the only agent on
// offer: Workroom starts all the same once the trial's 10 seconds are up, and says why. Setup's checks say that it could
// not be found out, as a warning, and the steps go on. No process and no folder of a trial is left.
//   node pages-trial.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import path from "node:path";
import { startWorkroom } from "./kitpage.mjs";

const program = path.resolve(process.argv[2]);
process.argv[2] = path.join(import.meta.dirname, "hanging_sandbox.py");
// What hangs is found by this number among the words of every process.
const mark = `3000.${process.pid}1`;
let trials;
const w = await startWorkroom("pages-trial", { env: (base) => {
  trials = `${base}/trials`; fs.mkdirSync(trials); fs.mkdirSync(`${base}/bwrap`);
  return { FEW_NAMESPACES_OF: program, HANGING_SANDBOX_DIR: `${base}/bwrap`, HANGING_SANDBOX_MARK: mark, TMPDIR: trials };
} });
const { b, ok } = w;
const hanging = () => fs.readdirSync("/proc").filter((p) => /^\d+$/.test(p)).filter((p) => {
  try { return fs.readFileSync(`/proc/${p}/cmdline`, "utf8").includes(mark); } catch { return false; }
});
const left = () => JSON.stringify([hanging(), fs.readdirSync(trials)]);
const unknown = /Workroom could not find out whether Claude Code can run commands on this computer: .* took longer than 10 seconds/;
try {
  ok(/warning/.test(w.out()) && unknown.test(w.out()) && !/can't run commands/.test(w.out()), "Workroom starts when the trial hangs, and says that it could not find out", w.out());
  ok(left() === "[[],[]]", "nothing of the start's trial is left", left());
  await w.open("overview");
  await b.click("#settings-open"); await b.click("#setup-open"); await b.wait("#setup:not([hidden])", 5000);
  await b.click("#su-next");
  const until = Date.now() + 9000;
  while (!hanging().length && Date.now() < until) await new Promise((r) => setTimeout(r, 50));
  ok(hanging().length > 0, "the page's checks try it again, and it hangs again");
  await b.wait("#su-checks-sum", 30000);
  const row = await b.text(".su-check[data-check=commands]"), sign = await b.evaluate("document.querySelector('.su-check[data-check=commands] .sign')?.className ?? ''");
  ok(/\bwarn\b/.test(sign) && unknown.test(row), "the checks say so as a warning, with Claude Code alone on offer too", `${sign} ${row}`);
  const sum = await b.text("#su-checks-sum");
  ok(/whether Claude Code can run commands here is not known/.test(sum) && !/something blocks|can't/.test(sum), "the sum says that it is not known, and calls nothing blocking", sum);
  ok(left() === "[[],[]]", "nothing of the page's trial is left", left());
  await w.shot("setup-trial.png");
  await b.click("#su-next"); await b.wait("#su-accounts-now", 20000);
  ok(/Step 3 of 8/.test(await b.text("#su-stepno")), "setup goes on", await b.text("#su-stepno"));
  await w.done();
} catch (e) { await w.done(e); }
