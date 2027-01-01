// What went wrong, as a person reads it: one short plain line, never a program's output. The case that once filled a
// task's head and ran over its conversation: the person's own push check refusing every commit, naming each one's
// address. The check's line in the head, the check's block in the conversation and Push branch's note each say one
// short line; the whole of what was said is under Details; at every window width (a phone, Noah's half screen, a wide
// window) nothing runs into anything else, off the side, or past two lines in the head.
//   node pages-plain-words.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { startWorkroom, waitFor } from "./kitpage.mjs";
import { OVERLAPS } from "./overlap.mjs";

// gh must be there for a check in CI; this one is never reached, since the push is refused first.
const tools = fs.mkdtempSync(path.join(os.tmpdir(), "plain-words-gh-"));
fs.writeFileSync(path.join(tools, "gh"), "#!/bin/sh\necho 'not faked' >&2\nexit 1\n", { mode: 0o755 });
const w = await startWorkroom("pages-plain-words", { env: { PATH: `${tools}:${process.env.PATH}` } });
const { b, ok, get, post } = w;
const pid = w.project.id;
const repo = w.project.path;
const git = (...args) => execFileSync("git", args, { encoding: "utf8" });
// The project's remote is a repository on GitHub, as its address says; git is pointed at a local one in its place.
const remote = path.join(w.base, "remote-plain.git");
git("init", "-q", "--bare", "-b", "main", remote);
const url = "https://github.com/acme/widget";
git("-C", repo, "remote", "add", "origin", url);
// The person's own git name: what is pushed goes in it (a machine with none has no commit to push).
git("-C", repo, "config", "user.name", "Pat Person");
git("-C", repo, "config", "user.email", "pat@example.invalid");
git("-C", repo, "config", `url.${remote}.insteadOf`, url);
git("-C", repo, "push", "-q", "origin", "main");
// The person's push check: it refuses every commit by an address not on its list, and names each one.
const lines = Array.from({ length: 30 }, (_, i) => `echo '  commit ${String(i).padStart(12, "0")} author: [identity] an address that is not on your list (not shown)' >&2\n`).join("");
fs.writeFileSync(path.join(repo, ".git/hooks/pre-push"), "#!/bin/sh\necho 'push-check: refused, nothing was pushed (acme/widget is public).' >&2\n" + lines
  + "echo 'Change the commits (git commit --amend, git rebase) and push again.' >&2\nexit 1\n", { mode: 0o755 });
const LINE = "your push check on this computer stopped it and nothing was sent: an email address on the commits is not on its allowed list";

// Every width a person has: a phone, a narrow window, Noah's half screen, a wide one.
const SIZES = [[390, 844], [710, 865], [950, 865], [1440, 900]];
async function eachSize(what, fn) {
  for (const [width, height] of SIZES) {
    await b.viewport(width, height, width < 640);
    await b.settle();
    await fn(`${width}x${height}`);
    await w.shot(`plain-words-${what}-${width}.png`);
  }
  await b.viewport(0);
}
const sideways = "document.documentElement.scrollWidth - document.documentElement.clientWidth";

try {
  await post(`/api/projects/${pid}/check-command`, { command: "true", in_ci: true });
  const id = (await post("/api/tasks", { project_id: pid, title: "Plain words", prompt: "writenow calc.txt fine", mode: "accept-edits" })).id;
  await post(`/api/tasks/${id}/start`);
  const end = await waitFor(async () => {
    const v = await get(`/api/tasks/${id}`);
    return v.task.state === "idle" && v.events.filter((e) => e.kind === "check" && e.data.state !== "running").at(-1)?.data;
  }, "the check to end", 90000);
  ok(end.state === "error" && end.why.startsWith(LINE) && end.why.length <= 200 && !end.why.includes("\n") && (end.output.match(/\[identity\]/g) ?? []).length === 30,
    "the refused push is one plain sentence; every word the push check said is in the check's output", JSON.stringify(end).slice(0, 600));

  await b.goto(`${w.url}#task-${id}`);
  await b.wait(`#t-key[data-id="${id}"]`, 20000);
  await b.until("!!document.querySelector('#stream .event.check')", "the check in the conversation", 20000);
  await eachSize("check", async (size) => {
    const head = await b.evaluate("(() => { const e = document.querySelector('#t-check'); const r = e.getBoundingClientRect(); return { text: e.innerText, h: r.height, line: parseFloat(getComputedStyle(e).lineHeight) || 18 }; })()");
    ok(/check could not run/.test(head.text) && /your push check on this computer/.test(head.text) && !/commit 0000|\[identity\]|git push|under Details/.test(head.text) && head.h <= head.line * 2 + 6,
      `${size}: the head says the check's line in at most two lines, none of the push check's words`, JSON.stringify(head));
    const block = await b.evaluate("(() => { const e = document.querySelector('#stream .event.check'); const d = e.querySelector('details.check-output'); return { line: e.querySelector(':scope > span').innerText, open: d.open, summary: d.querySelector('summary').innerText, wide: e.scrollWidth - e.clientWidth }; })()");
    ok(block.line.startsWith("✕ The check could not run: your push check") && block.line.length < 260 && !block.open && block.summary === "Details" && block.wide <= 1,
      `${size}: the conversation's check says the same line, its words folded under Details, nothing wider than the conversation`, JSON.stringify(block));
    ok(await b.evaluate(sideways) <= 0, `${size}: the page does not scroll sideways`, String(await b.evaluate(sideways)));
    const over = await b.evaluate(OVERLAPS);
    ok(over.length === 0, `${size}: nothing on the task's page runs into anything else`, over.slice(0, 6).join(" | "));
  });
  // Opened, Details has all of it, in a box of its own that scrolls; the page still does not widen.
  await b.click("#stream .event.check details.check-output > summary");
  const opened = await b.evaluate("(() => { const d = document.querySelector('#stream .event.check details.check-output'); const pre = d.querySelector('pre'); return { open: d.open, ids: (pre.textContent.match(/\\[identity\\]/g) ?? []).length, high: pre.getBoundingClientRect().height }; })()");
  ok(opened.open && opened.ids === 30 && opened.high <= 280 && await b.evaluate(sideways) <= 0,
    "Details unfolds every word the push check said, in its own scrolling box", JSON.stringify(opened));

  // Push branch, refused by the same check: its note is one plain line, what git printed under Details.
  await b.click('#tabs [data-tab="changes"]');
  await b.wait("#fin-push", 10000);
  await b.click("#fin-push");
  await b.wait("#publish-commands", 5000);
  await w.answer("Push");
  await b.click('#tabs [data-tab="session"]').catch(() => {});
  await b.until("[...document.querySelectorAll('#stream .event.warn')].some((e) => /^Not done:/.test(e.innerText))", "the push's note", 30000);
  await eachSize("push", async (size) => {
    const note = await b.evaluate("(() => { const e = [...document.querySelectorAll('#stream .event.warn')].find((x) => /^Not done:/.test(x.innerText)); const d = e.querySelector('details.said-more'); return { line: e.querySelector('.said-line').innerText, details: !!d && !d.open, all: d?.querySelector('pre').textContent ?? '', wide: e.scrollWidth - e.clientWidth }; })()");
    ok(note.line === `Not done: ${LINE}. Its words are under Details.` && note.details && (note.all.match(/\[identity\]/g) ?? []).length === 30 && note.wide <= 1,
      `${size}: Push branch refused says one plain line, with what git printed under Details`, JSON.stringify({ ...note, all: note.all.slice(0, 200) }));
    ok(await b.evaluate(sideways) <= 0, `${size}: the page does not scroll sideways with the push's note`, String(await b.evaluate(sideways)));
  });
  await w.done();
} catch (e) {
  await w.done(e);
} finally {
  fs.rmSync(tools, { recursive: true, force: true });
}
