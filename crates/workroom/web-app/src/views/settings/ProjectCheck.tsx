/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { api } from "../../lib/api";
import { loadState } from "../../lib/appState";
import { queryClient } from "../../lib/query";
import { toast } from "../../lib/toast";
import { Switch } from "@/components/ui/switch";

// What a check's failure leads to, by the number of turns the agent may take to fix it (`check_fix`; 2 when not set).
const fixWords = (n: string) => n === "0" ? "Never: wait for me" : n === "1" ? "Agent tries once more" : `Agent tries up to ${n} more times${n === "2" ? " (the default)" : ""}`;

// The command Workroom runs on a task's work after each turn of the agent: any command that ends with 0 when the work is
// fine (tests, a linter, a build, a spell check). Empty means no check. It gets the files of the task's commit; a
// prepare step runs first, and the folders named last (ignored ones, such as installed packages) are carried in from
// the task's work copy. Saved together, with one button, as the server takes them.
export function ProjectCheck({ p }: { p: any }) {
  const [command, setCommand] = useState(p.check_command ?? "");
  const [prepare, setPrepare] = useState(p.check_prepare ?? "");
  const [carry, setCarry] = useState(p.check_carry ?? "");
  const [asked, setAsked] = useState(p.check_when === "asked");
  const [quick, setQuick] = useState(p.quick_check ?? "");
  const sameQuick = quick.trim() === (p.quick_check ?? "");
  // How many times in a row a failed check goes back to the agent (empty in the row: 2), and what it may use.
  const savedRounds = p.check_fix === undefined || p.check_fix === null || p.check_fix === "" ? "2" : String(p.check_fix);
  const [rounds, setRounds] = useState(savedRounds);
  const savedNeeds = String(p.check_needs ?? "").split(",").filter(Boolean);
  const [nested, setNested] = useState(savedNeeds.includes("nested"));
  const [browsers, setBrowsers] = useState(savedNeeds.includes("browsers"));
  const savedCi = p.check_ci === "github";
  const [inCi, setInCi] = useState(savedCi);
  const [why, setWhy] = useState("");
  const same = command.trim() === (p.check_command ?? "") && prepare.trim() === (p.check_prepare ?? "") && carry.trim() === (p.check_carry ?? "")
    && asked === (p.check_when === "asked") && rounds === savedRounds && nested === savedNeeds.includes("nested") && browsers === savedNeeds.includes("browsers") && inCi === savedCi && sameQuick;
  const save = async () => {
    setWhy("");
    try {
      // The rounds and the needs go only when changed, so a save of the command alone records nothing more.
      const needsNow = [...(nested ? ["nested"] : []), ...(browsers ? ["browsers"] : [])];
      await api("POST", `/api/projects/${p.id}/check-command`, { command, prepare, carry, when: asked ? "asked" : "turn",
        ...(rounds !== savedRounds ? { fix_rounds: Number(rounds) } : {}),
        ...(needsNow.join(",") !== savedNeeds.join(",") ? { needs: needsNow } : {}),
        ...(inCi !== savedCi ? { in_ci: inCi } : {}), ...(sameQuick ? {} : { quick }) });
      toast(!command.trim() ? (quick.trim() ? "Saved: a quick check for the agent, and no check after its turns." : "Saved: no check.") : asked ? "Saved: Workroom runs it when you ask, with Run the check on a task."
        : "Saved: Workroom runs it after each turn of the agent.");
      await loadState().catch(() => {});
      void queryClient.invalidateQueries({ queryKey: ["task"] });
    } catch (e) { setWhy((e as Error).message); }
  };
  const field = (id: string, label: string, help: string, value: string, set: (x: string) => void, placeholder: string) => (
    <div className="setting" data-key={`check.${id}`}>
      <div className="setting-text"><label className="setting-label" htmlFor={`ps-check-${id}`}>{label}</label><div className="setting-help">{help}</div></div>
      <div className="setting-control"><input id={`ps-check-${id}`} type="text" className="mono" value={value} placeholder={placeholder} autoComplete="off" spellCheck={false}
        onChange={(e) => { set(e.target.value); setWhy(""); }} onKeyDown={(e) => { if (e.key === "Enter" && !same) void save(); }} /></div>
    </div>
  );
  return (
    <section className="settings-sec" data-section="check" id="ps-check"><h3 className="text-balance">Check after each turn</h3>
      <p className="dim small">Workroom runs this itself on the files of a task's commit after each turn of the agent, in a sandbox with no network and no sign-in, and shows whether it passed. Nothing is merged or refused because of it.</p>
      {field("command", "Check command", "Any command that ends with 0 when the work is fine: tests, a linter, a build. Run by bash, or by sh where the machine has no bash. Empty: no check.", command, setCommand, "e.g. make test (none)")}
      {/* Right under the command: what Workroom does when it fails is the first thing to know about a check. */}
      <div className="setting" data-key="check.fix">
        <div className="setting-text"><label className="setting-label" htmlFor="ps-check-fix">When the check fails</label><div className="setting-help">Workroom gives the agent what failed and lets it try again, up to this many turns in a row, before the task waits for you. Each of those turns uses your agent's usage. A message of yours starts the count again. Never: every failure waits for you.</div></div>
        <div className="setting-control"><select id="ps-check-fix" value={rounds} onChange={(e) => { setRounds(e.target.value); setWhy(""); }}>
          {["0", "1", "2", "3", "4", "5"].map((n) => <option key={n} value={n}>{fixWords(n)}</option>)}</select></div>
      </div>
      {field("quick", "Quick check", "A command the agent can run while it works, with or without a check above. Workroom gives it the files the task has changed so far, and the agent and you get what it prints. End with 0 when it finds nothing and with 1 when it finds something. It never counts as the check. WORKROOM_CHANGED_FILES names a file with the list, each name ended by a zero byte; the full description is in docs/quick-check.md.", quick, setQuick, "e.g. sh look-for-words.sh (none)")}
      {field("prepare", "Prepare first", "Run before the check, such as an install or a build. When it fails, the check could not run: not the same as failing.", prepare, setPrepare, "e.g. npm ci (none)")}
      {field("carry", "Folders it needs from the work", "The check gets the commit's files only. Ignored folders it needs from the task's work copy, such as installed packages, separated by commas.", carry, setCarry, "e.g. node_modules (none)")}
      <div className="setting" data-key="check.when">
        <div className="setting-text"><label className="setting-label" htmlFor="ps-check-asked">Only when asked</label><div className="setting-help">Off: Workroom runs the check after each turn of the agent that committed work. On: only when you ask, with Run the check on a task, for a check that takes long.</div></div>
        <div className="setting-control"><Switch id="ps-check-asked" checked={asked} onCheckedChange={(on) => { setAsked(on); setWhy(""); }} aria-label="Run the check only when asked" /></div>
      </div>
      <div className="setting" data-key="check.nested">
        <div className="setting-text"><label className="setting-label" htmlFor="ps-check-nested">It starts sandboxes of its own</label><div className="setting-help">For tests that start bubblewrap, a container or a browser with its own sandbox. The check may then make namespaces of its own inside its sandbox, which lets the code it runs reach more of this machine's kernel; it still has no network and no sign-in. Turn it on only for a project whose tests need it.</div></div>
        <div className="setting-control"><Switch id="ps-check-nested" checked={nested} onCheckedChange={(on) => { setNested(on); setWhy(""); }} aria-label="The check starts sandboxes of its own" /></div>
      </div>
      <div className="setting" data-key="check.ci">
        <div className="setting-text"><label className="setting-label" htmlFor="ps-check-ci">Run it in the project's CI on GitHub</label><div className="setting-help">Instead of on this machine: Workroom pushes the files of each commit to check, as you, to the branch workroom-check/TASK of the project's GitHub remote, reads how its checks ended (with gh), then deletes the branch. The commit is as public as the repository. In CI the agent's code runs outside Workroom's sandbox, with the network and with any secret your CI gives a push to those branches: give them none. A commit that changes .github/ is not pushed; it can still change what the tests run (the Makefile, the tests themselves), so a passed check in CI is no more proof than one here. The project's CI must run on pushes to workroom-check/* branches. The agent's own runs of single tests (run_check) stay on this machine.</div></div>
        <div className="setting-control"><Switch id="ps-check-ci" checked={inCi} onCheckedChange={(on) => { setInCi(on); setWhy(""); }} aria-label="Run the check in the project's CI on GitHub" /></div>
      </div>
      <div className="setting" data-key="check.browsers">
        <div className="setting-text"><label className="setting-label" htmlFor="ps-check-browsers">It uses a browser</label><div className="setting-help">Shows the check this machine's Playwright browsers, read-only (PLAYWRIGHT_BROWSERS_PATH), and its fonts, for page tests.</div></div>
        <div className="setting-control"><Switch id="ps-check-browsers" checked={browsers} onCheckedChange={(on) => { setBrowsers(on); setWhy(""); }} aria-label="The check uses a browser" /></div>
      </div>
      <div className="row"><span className="grow" /><button id="ps-check-save" type="button" disabled={same} onClick={() => void save()}>Save the check</button></div>
      {why && <p className="del small" role="alert">{why}</p>}
    </section>
  );
}
