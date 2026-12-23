// seconds: 6
// fits: crates/workroom/src/engine/launchers.rs crates/workroom/src/engine/probe.rs
// An agent program that only starts another one, as a person meets it on Accounts: the row says so in plain words, on the
// page itself and not only when pointed at, with the program that really connects and where to name it. Once it is named
// there, the row says nothing of it any more.
//   node pages-launcher.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom } from "./kitpage.mjs";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const folder = fs.mkdtempSync(path.join(os.tmpdir(), "workroom-launcher-"));
const real = path.join(folder, "real-agent.py"), launcher = path.join(folder, "start-agent");
fs.copyFileSync(fileURLToPath(new URL("fake_acp.py", import.meta.url)), real);
fs.chmodSync(real, 0o755);
fs.writeFileSync(launcher, `#!/bin/sh\n${real} "$@"\nexit $?\n`, { mode: 0o755 });

const w = await startWorkroom("pages-launcher");
const { b, ok, post } = w;
const ROW = '[data-account="starter"]';

try {
  const account = { id: "starter", kind: "acp", label: "Starter", program: launcher, args: "acp", egress: "example.com:443" };
  await post("/api/accounts", account);
  await w.open("accounts");
  await b.wait(ROW, 10000);
  // Offered for tasks from here on, so Workroom asks it what it offers: the open page says what was found by itself.
  await post("/api/settings", { key: "agent.kinds", value: "claude,starter" });
  await b.wait(`${ROW} [data-launcher]`, 30000);
  const said = await b.text(ROW);
  ok(/Starts another program/.test(said) && said.includes(`${launcher} only starts another program`) && said.includes(real) && /Accounts/.test(said),
    "Accounts says on the row that the program only starts another, which one, and where to name it", said);
  await b.settle();
  await w.shot("accounts-launcher.png");
  // The two paths are long: nothing of them may be cut off or reach out of the row, on a wide screen and on a phone.
  const fits = `(() => { const p = document.querySelector('${ROW} [data-launcher]'), at = p.getBoundingClientRect(), row = document.querySelector('${ROW}').getBoundingClientRect();
    return { cut: p.scrollWidth - p.clientWidth, over: Math.max(at.right - row.right, row.left - at.left), wide: at.width, page: document.documentElement.scrollWidth - innerWidth }; })()`;
  for (const [width, height] of [[1280, 900], [390, 844]]) {
    await b.viewport(width, height, width < 600);
    const f = await b.evaluate(fits);
    ok(f.cut <= 1 && f.over <= 1 && f.page <= 0 && f.wide > 100, `the words are whole inside the row at ${width} wide`, JSON.stringify(f));
  }
  await b.viewport(0);

  await post("/api/accounts/starter", { program: real });
  await b.until(`document.querySelector('${ROW}') && !document.querySelector('${ROW} [data-launcher]')`, "the words to go once the real program is named", 30000);
  ok(!/Starts another program/.test(await b.text(ROW)), "with the real program named, the row says nothing of it", await b.text(ROW));
} catch (e) { await w.done(e); } finally { fs.rmSync(folder, { recursive: true, force: true }); }
await w.done();
