// The stand-in services of servicelib.py, for a page test: one of each host's name, and the `env` a Workroom reaches
// them with. `set(host, { tools, status })` changes what one offers or answers from then on. A host written as NAME@DOOR is
// signed in to at DOOR: `approve(DOOR, address)` is the person who says yes there, and gives where the browser is sent back to.
import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { createInterface } from "node:readline";

export async function startServices(...hosts) {
  const folder = fs.mkdtempSync("/var/tmp/workroom-services-");
  const child = spawn("python3", [path.join(import.meta.dirname, "servicelib.py"), path.join(folder, "web"), ...hosts], { stdio: ["pipe", "pipe", "inherit"] });
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  const heard = async () => { const { value, done } = await lines.next(); if (done) throw new Error("the stand-in services did not start or have ended (they need python3 and openssl)"); return value; };
  process.on("exit", () => { child.kill(); fs.rmSync(folder, { recursive: true, force: true }); });
  const env = JSON.parse(await heard());
  return { env, set: async (host, fields) => { child.stdin.write(`${JSON.stringify({ host, ...fields })}\n`); await heard(); },
    approve: async (host, address, rights) => { child.stdin.write(`${JSON.stringify({ host, approve: address, rights })}\n`); return JSON.parse(await heard()); },
    /** Every secret a place gave so far. */
    words: async (host) => { child.stdin.write(`${JSON.stringify({ host, words: true })}\n`); return JSON.parse(await heard()); } };
}

export const tool = (name, description, more = {}) => ({ name, description, inputSchema: { type: "object", properties: { text: { type: "string" } } }, ...more });
