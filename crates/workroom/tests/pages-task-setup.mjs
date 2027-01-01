// A project's setup: a command of the person's that Workroom runs on a task's work copy before its agent starts in a
// new sandbox, as a person sets it up and sees it: written in the project's settings, run before the first turn of a
// task, and said in the task's conversation with what it installed there for the agent.
//   node pages-task-setup.mjs WORKROOM [PICTURE-FOLDER]
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { startWorkroom, waitFor } from "./kitpage.mjs";

// A newer Python on this computer, where uv keeps them, for when the project asks for one.
const pythons = fs.mkdtempSync(path.join(os.tmpdir(), "wr-uv-pythons-"));
fs.mkdirSync(`${pythons}/cpython-3.99.1-linux-x86_64-gnu/bin`, { recursive: true });
fs.writeFileSync(`${pythons}/cpython-3.99.1-linux-x86_64-gnu/bin/python3`, "#!/bin/sh\necho Python 3.99.1\n", { mode: 0o755 });
const w = await startWorkroom("pages-task-setup", { env: (base) => ({ UV_PYTHON_INSTALL_DIR: pythons, PIP_CONFIG_FILE: `${base}/pip.conf` }) });
const { b, ok, get, post } = w;
const pid = w.project.id;
const COMMAND = "mkdir -p deps && echo installed-before-the-agent > deps/lib.txt";

try {
  await w.open("tasks");
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait("#ps-setup-command", 10000);
  ok(/before the agent starts/.test(await b.text("#ps-setup")) && /no network/.test(await b.text("#ps-setup"))
    && await b.evaluate("document.querySelector('#ps-setup-save').disabled"),
    "a project's settings have its setup, empty, saying when and where it runs", await b.text("#ps-setup"));
  await b.type("#ps-setup-command", COMMAND);
  await b.click("#ps-setup-save");
  await waitFor(async () => (await get("/api/state")).projects.find((p) => p.id === pid)?.task_setup === COMMAND, "the setup to be saved", 10000);
  const set = (await get("/api/record?limit=50")).entries.filter((e) => e.action === "project.task_setup");
  ok(set.length === 1 && set[0].actor === "person" && set[0].detail.command === COMMAND, "the setup is kept on the project, and the record says who set it", JSON.stringify(set));
  await w.shot("task-setup-setting.png");

  // A new task: the setup runs before its agent starts, and the agent finds what it installed.
  const id = (await post("/api/tasks", { project_id: pid, title: "Uses the packages", prompt: "cat deps/lib.txt" })).id;
  await post(`/api/tasks/${id}/start`);
  await waitFor(async () => (await get(`/api/tasks/${id}`)).task.state === "idle", "the task's turn to end");
  await b.goto(`${w.url}#task-${id}`);
  await b.wait(`#t-key[data-id="${id}"]`, 20000);
  await b.until("/The project's setup ended with 0/.test(document.querySelector('#stream').textContent)", "the setup's end in the conversation");
  const stream = await b.text("#stream");
  const said = await b.evaluate("document.querySelector('#stream').textContent");
  ok(/Running the project's setup before the agent starts/.test(said) && /installed-before-the-agent/.test(stream),
    "the conversation says the setup ran before the agent, and the agent read what it installed", said.slice(-1200));
  await w.shot("task-setup-ran.png");

  // Emptied: nothing runs.
  await b.goto(`${w.url}#tasks`);
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait("#ps-setup-command", 10000);
  await b.until(`document.querySelector('#ps-setup-command').value === ${JSON.stringify(COMMAND)}`, "the saved setup in its field");
  await b.type("#ps-setup-command", "");
  await b.click("#ps-setup-save");
  await waitFor(async () => (await get("/api/state")).projects.find((p) => p.id === pid)?.task_setup === "", "the setup to be taken away", 10000);
  ok(true, "the setup can be taken away");

  // A project whose list pins Python packages: its settings offer to download them once, and say what was downloaded.
  const index = `${w.base}/packages-index`; fs.mkdirSync(index);
  const sha = execFileSync("python3", ["-c", `
import base64, hashlib, sys, zipfile
files = {"demo_pkg/__init__.py": "WHO = 1\\n",
         "demo_pkg-0.1.dist-info/METADATA": "Metadata-Version: 2.1\\nName: demo-pkg\\nVersion: 0.1\\n",
         "demo_pkg-0.1.dist-info/WHEEL": "Wheel-Version: 1.0\\nRoot-Is-Purelib: true\\nTag: py3-none-any\\n"}
rec = [p + ",sha256=" + base64.urlsafe_b64encode(hashlib.sha256(t.encode()).digest()).rstrip(b"=").decode() + "," + str(len(t)) for p, t in files.items()]
files["demo_pkg-0.1.dist-info/RECORD"] = "\\n".join(rec + ["demo_pkg-0.1.dist-info/RECORD,,"]) + "\\n"
out = sys.argv[1] + "/demo_pkg-0.1-py3-none-any.whl"
with zipfile.ZipFile(out, "w") as z:
    [z.writestr(p, t) for p, t in files.items()]
print(hashlib.sha256(open(out, "rb").read()).hexdigest())`, index]).toString().trim();
  // Where packages come from is the person's own word, in pip's settings.
  fs.writeFileSync(`${w.base}/pip.conf`, `[global]\nfind-links = ${index}\nno-index = true\n`);
  fs.writeFileSync(`${w.repo}/requirements-ci.txt`, `demo-pkg==0.1 --hash=sha256:${sha}\n`);
  execFileSync("git", ["-C", w.repo, "add", "requirements-ci.txt"]);
  execFileSync("git", ["-C", w.repo, "-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-q", "-m", "pinned packages"]);
  // The page opened afresh, as a person coming back to it: the settings read the project's folder as it is now.
  await b.goto(`${w.url}#tasks`);
  await b.reload();
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait("#ps-packages-get", 10000);
  const before = await b.text("#ps-packages");
  ok(/1 package from requirements-ci\.txt, for Python 3\.\d+\.\d+, the one agents have/.test(before) && /no network/.test(before)
    && /Not downloaded yet/.test(before) && !(await b.evaluate("document.querySelector('#ps-packages-list').open")),
    "a project with a list of Python packages is offered their download, saying what it would download, for which Python, why, and that nothing is downloaded yet", before);
  await b.click("#ps-packages-list summary");
  ok(/demo-pkg 0\.1/.test(await b.text("#ps-packages-list")), "the packages it would download are listed by name and version", await b.text("#ps-packages-list"));
  await b.click("#ps-packages-get");
  await b.until("/1 file,/.test(document.querySelector('#ps-packages-said')?.textContent ?? '')", "the download to be said", 60000);
  const after = await b.text("#ps-packages-said");
  const rec = (await get("/api/record?limit=50")).entries.filter((e) => e.action === "project.packages");
  ok(/for Python \d+\.\d+/.test(after) && rec.length === 1 && rec[0].actor === "person" && rec[0].detail.ok === true
    && /Download again/.test(await b.text("#ps-packages-get")),
    "pressing it downloads the packages, says how many and for which Python, and the record says who did it", `${after} ${JSON.stringify(rec)}`);
  await b.evaluate("document.querySelector('#ps-packages').scrollIntoView({ block: 'start' })");
  await w.shot("task-setup-packages.png");

  // A list whose checksum is not the file's: one plain sentence, with what pip printed folded away behind Details.
  fs.writeFileSync(`${w.repo}/requirements-ci.txt`, `demo-pkg==0.1 --hash=sha256:${"0".repeat(64)}\n`);
  await b.click("#ps-packages-get");
  await b.wait("#ps-packages-failed", 60000);
  const failed = await b.evaluate("document.querySelector('#ps-packages-failed p').textContent");
  ok(/did not work/.test(failed) && /demo-pkg 0\.1: the file for Python/.test(failed) && !/sha256|http|ERROR/.test(failed)
    && !(await b.evaluate("document.querySelector('#ps-packages-failed details').open"))
    && /sha256/.test(await b.evaluate("document.querySelector('#ps-packages-failed pre').textContent")),
    "a failed download says what went wrong in one plain sentence, with what pip printed folded away behind Details", failed);
  await b.evaluate("document.querySelector('#ps-packages').scrollIntoView({ block: 'start' })");
  await w.shot("task-setup-packages-failed.png");
  execFileSync("git", ["-C", w.repo, "checkout", "--", "requirements-ci.txt"]);

  // A project that asks for a newer Python than agents have: the download waits, and one button shows the newer
  // Python this computer has to agents.
  fs.writeFileSync(`${w.repo}/pyproject.toml`, '[project]\nname = "x"\nrequires-python = ">=3.99"\n');
  await b.click("#ps-close");
  await b.reload();
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait("#ps-packages-gap", 10000);
  const gap = await b.text("#ps-packages-gap");
  ok(/asks for Python 3\.99 or newer/.test(gap) && /would not fit/.test(gap) && /Python 3\.99\.1 is on this computer/.test(gap)
    && await b.evaluate("document.querySelector('#ps-packages-get').disabled"),
    "a project asking for a newer Python than agents have says so, and the download waits", gap);
  await b.evaluate("document.querySelector('#ps-packages').scrollIntoView({ block: 'start' })");
  await w.shot("task-setup-packages-python.png");
  await b.click("#ps-packages-python");
  await b.until("!document.querySelector('#ps-packages-gap') && /for Python 3\\.99\\.1/.test(document.querySelector('#ps-packages-what')?.textContent ?? '')", "the newer Python to be shown to agents", 20000);
  const tools = (await get(`/api/projects/${pid}/settings`)).settings.find((r) => r.key === "agent.tools");
  ok(String(tools.value).includes("cpython-3.99.1"), "one button adds that Python to the project's tool folders", JSON.stringify(tools));
} catch (e) { await w.done(e); }
await w.done();
