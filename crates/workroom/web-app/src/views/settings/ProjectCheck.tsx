/* eslint-disable @typescript-eslint/no-explicit-any */
import { queryClient } from "../../lib/query";
import { ago, dateTime, restEnds } from "../../lib/time";
import { afterTurns, checkWhen, finishButton, type CheckWhen } from "../../lib/words";
import { Switch } from "@/components/ui/switch";
import { CardFoot, CardRow, CommandRow, useCardSave, useField } from "./cards";

// What a check's failure leads to, by the number of turns the agent may take to fix it (`check_fix`; 2 when not set).
const fixWords = (n: string) => n === "0" ? "Never: wait for me" : n === "1" ? "Agent tries once more" : `Agent tries up to ${n} more times${n === "2" ? " (the default)" : ""}`;

// How the last build made ready for new tasks went (`ready_said`, engine/ready.rs), in a line; what a failed one printed
// is folded under it.
function ReadyLine({ p }: { p: any }) {
  if (!p.ready_build) return null;
  let said: any = null;
  try { said = JSON.parse(p.ready_said || "null"); } catch { /* none yet */ }
  const gb = (n: number) => n >= 1e9 ? `${(n / 1e9).toFixed(1)} GB` : `${Math.max(1, Math.round(n / 1e6))} MB`;
  if (!p.check_command && !p.quick_check) return <p id="ps-check-ready-said" className="dim small">Nothing is built yet: agents run tests of their own only in a project with a check or a quick check.</p>;
  if (!said) return <p id="ps-check-ready-said" className="dim small">Not built yet: Workroom does it in the background, after the commands that wait already, and not while this project's command after Finish runs.</p>;
  if (said.state === "made") return <p id="ps-check-ready-said" className="dim small">{`Ready: built ${ago(said.ts)} in ${Math.max(1, Math.round(said.ms / 1000))} s, ${gb(said.bytes)}. New tasks start from a copy of it.`}</p>;
  // One that is to take a damaged one's place has none before it, and is tried again by itself (`again_in`, in seconds).
  const next = !said.damaged ? "New tasks use the one before it, if there is one. Workroom tries again when the project changes."
    : !said.commit ? "Workroom makes a new one by itself. Until it is there, new tasks build everything themselves."
    : `Until there is one, new tasks build everything themselves. Workroom tries again after ${restEnds(said.ts + (said.again_in ?? 3600))}, or when the project changes.`;
  return (
    <div id="ps-check-ready-said" className="small">
      <p>{`The last build did not work: ${said.why}. ${next}`}</p>
      {said.output ? <details><summary>What it printed</summary><pre className="whitespace-pre-wrap break-words">{said.output}</pre></details> : null}
    </div>
  );
}

// That GitHub refused the last ask to run what failed once more, for a right the key lacks: a line for each sign-in, gh's
// and git's (`check_ci_refused`, engine/check_ci.rs). A line goes away with the next ask of that sign-in that GitHub
// takes, and all do when the setting is turned off.
function AgainRefused({ p }: { p: any }) {
  let said: any = {};
  try { said = JSON.parse(p.check_ci_refused || "{}"); } catch { /* none */ }
  const refused = Object.entries<any>(said).filter(([, r]) => r.why);
  if (!refused.length) return null;
  return <div id="ps-check-ci-again-refused">{refused.map(([who, r]) =>
    <p key={who} className="warn-text small">{`GitHub refused this the last time, ${dateTime(r.ts)}, so what failed was not run once more. ${r.why}`}</p>)}</div>;
}

// The command Workroom runs on a task's work after each turn of the agent: any command that ends with 0 when the work is
// fine (tests, a linter, a build, a spell check). Empty means no check. It gets the files of the task's commit; a
// prepare step runs first, and the folders named last (ignored ones, such as installed packages) are carried in from
// the task's work copy. Saved together, with one button, as the server takes them.
export function ProjectCheck({ p }: { p: any }) {
  const card = useCardSave(`/api/projects/${p.id}/check-command`);
  const [command, setCommand] = useField(card, p.check_command ?? "");
  const [prepare, setPrepare] = useField(card, p.check_prepare ?? "");
  const [carry, setCarry] = useField(card, p.check_carry ?? "");
  const [when, setWhen] = useField<CheckWhen>(card, checkWhen(p));
  const [quick, setQuick] = useField(card, p.quick_check ?? "");
  const sameQuick = quick.trim() === (p.quick_check ?? "");
  const [ready, setReady] = useField(card, p.ready_build ?? "");
  const sameReady = ready.trim() === (p.ready_build ?? "");
  // How many times in a row a failed check goes back to the agent (empty in the row: 2), and what it may use.
  const savedRounds = p.check_fix === undefined || p.check_fix === null || p.check_fix === "" ? "2" : String(p.check_fix);
  const [rounds, setRounds] = useField(card, savedRounds);
  const savedNeeds = String(p.check_needs ?? "").split(",").filter(Boolean);
  const [nested, setNested] = useField(card, savedNeeds.includes("nested"));
  const [browsers, setBrowsers] = useField(card, savedNeeds.includes("browsers"));
  const savedCi = p.check_ci === "github";
  const [inCi, setInCi] = useField(card, savedCi);
  // Whether the project's CI runs what failed once more before the check counts as failed; only with the check in CI.
  const savedAgain = p.check_ci_again === "once";
  const [again, setAgain] = useField(card, savedAgain);
  const { why, save } = card;
  const same = command.trim() === (p.check_command ?? "") && prepare.trim() === (p.check_prepare ?? "") && carry.trim() === (p.check_carry ?? "")
    && when === checkWhen(p) && rounds === savedRounds && nested === savedNeeds.includes("nested") && browsers === savedNeeds.includes("browsers") && inCi === savedCi && (!inCi || again === savedAgain) && sameQuick && sameReady;
  const onSave = () => {
    // The rounds and the needs go only when changed, so a save of the command alone records nothing more.
    const needsNow = [...(nested ? ["nested"] : []), ...(browsers ? ["browsers"] : [])];
    void save({ command, prepare, carry, when,
      ...(rounds !== savedRounds ? { fix_rounds: Number(rounds) } : {}),
      ...(needsNow.join(",") !== savedNeeds.join(",") ? { needs: needsNow } : {}),
      ...(inCi !== savedCi ? { in_ci: inCi } : {}), ...(inCi && again !== savedAgain ? { ci_again: again } : {}), ...(sameQuick ? {} : { quick }), ...(sameReady ? {} : { ready }) }, {
      said: !command.trim() ? (quick.trim() ? "Saved: a quick check for the agent, and no check after its turns." : "Saved: no check.") : when === "asked" ? "Saved: Workroom runs it when you ask, with Run the check on a task."
        : when === "finish" ? (quick.trim() ? `Saved: Workroom runs the quick check after each turn, and the check when you press ${finishButton(p)}.` : `Saved: Workroom runs the check when you press ${finishButton(p)}. With no quick check, nothing runs after a turn.`)
        : "Saved: Workroom runs it after each turn of the agent.",
      // A task's page shows its project's check: the tasks are asked for again.
      afterState: () => void queryClient.invalidateQueries({ queryKey: ["task"] }),
    });
  };
  const field = (id: string, label: string, help: string, value: string, set: (x: string) => void, placeholder: string) => (
    <CommandRow name={`check.${id}`} id={`ps-check-${id}`} label={label} help={help} value={value} placeholder={placeholder} same={same}
      onChange={set} onSave={onSave} />
  );
  return (
    <section className="settings-sec" data-section="check" id="ps-check"><h3 className="text-balance">Check after each turn</h3>
      {when === "finish" ? <p className="dim small">{`${quick.trim() ? "Workroom runs the quick check itself on what a task has changed after each turn of the agent, and the check on all of it" : "There is no quick check, so nothing runs after a turn. Workroom runs the check on all of a task's work"} when you press ${finishButton(p)}, in a sandbox with no network and no sign-in. The work goes in once the check has passed. If it fails, the agent gets it and the task leaves the line: finish it again then. While a workflow of your own goes on with a task, that says what comes next, and the agent is sent nothing.`}</p>
        : <p className="dim small">Workroom runs this itself on the files of a task's commit after each turn of the agent, in a sandbox with no network and no sign-in, and shows whether it passed. Nothing is merged or refused because of it.</p>}
      {field("command", "Check command", "Any command that ends with 0 when the work is fine: tests, a linter, a build. Every part of it counts: in make test | tee log, the end of make test too. Write || true after a part that may fail. Run by bash, or by sh where the machine has no bash. Empty: no check.", command, setCommand, "e.g. make test (none)")}
      {/* Right under the command: what Workroom does when it fails is the first thing to know about a check. */}
      <CardRow name="check.fix" label="When the check fails" htmlFor="ps-check-fix" help={`Workroom gives the agent what failed and lets it try again, up to this many turns in a row, before the task waits for you. Each of those turns uses your agent's usage. What the quick check finds after a turn goes back the same way, and is counted alone. A message of yours starts the count again. ${when === "finish" ? "While a workflow of your own goes on with a task, that" : "For a task on a workflow of your own, the workflow"} says what comes next instead. Never: every failure waits for you.`}>
        <select id="ps-check-fix" value={rounds} onChange={(e) => setRounds(e.target.value)}>
          {["0", "1", "2", "3", "4", "5"].map((n) => <option key={n} value={n}>{fixWords(n)}</option>)}</select>
      </CardRow>
      {field("quick", "Quick check", "A command the agent can run while it works, with or without a check above. Workroom gives it the files the task has changed so far, and the agent and you get what it prints. End with 0 when it finds nothing and with 1 when it finds something. It never counts as the check. WORKROOM_CHANGED_FILES names a file with the list, each name ended by a zero byte; the full description is in docs/quick-check.md.", quick, setQuick, "e.g. sh look-for-words.sh (none)")}
      {field("prepare", "Prepare first", "Run before the check, such as an install or a build. When it fails, the check could not run: not the same as failing.", prepare, setPrepare, "e.g. npm ci (none)")}
      {field("ready", "Build ahead for new tasks", "For a project that takes long to build: the command that builds it. Workroom keeps one build ready, made by itself in the background when the project's main version has changed. The tests an agent runs in a new task then start from a copy of it instead of from nothing. The check above never uses it. It takes disk space for that one build and a copy for each open task; the full description is in docs/ready-build.md.", ready, setReady, "e.g. make build (none)")}
      <ReadyLine p={p} />
      {field("carry", "Folders it needs from the work", "The check gets the commit's files only. Ignored folders it needs from the task's work copy, such as installed packages, separated by commas.", carry, setCarry, "e.g. node_modules (none)")}
      <CardRow name="check.when" label="When it runs" htmlFor="ps-check-when" help={`After each turn that changed something, for a check that is quick. At ${finishButton(p)}, for one that takes long: the quick check then runs after each turn, and the check once, on exactly the work you finish; it waits in line until the check has passed. That check starts from nothing that an earlier version of the task built; one after a turn goes on from it, which is quicker. To choose this, set both a check and a quick check. If the quick check goes later, the check still runs before any work goes in. Or only when you ask, with Run the check on a task, which you can always do.`}>
        <select id="ps-check-when" value={when} onChange={(e) => setWhen(e.target.value as CheckWhen)}>
          <option value="turn">After each turn</option>
          <option value="finish" disabled={!command.trim() || (!quick.trim() && checkWhen(p) !== "finish")}>{`At ${finishButton(p)}, ${afterTurns(quick.trim() || checkWhen(p) !== "finish")}`}</option>
          <option value="asked">Only when asked</option></select>
      </CardRow>
      <CardRow name="check.nested" label="It starts sandboxes of its own" htmlFor="ps-check-nested" help="For tests that start bubblewrap, a container or a browser with its own sandbox. The check may then make namespaces of its own inside its sandbox, which lets the code it runs reach more of this machine's kernel; it still has no network and no sign-in. Turn it on only for a project whose tests need it.">
        <Switch id="ps-check-nested" checked={nested} onCheckedChange={setNested} aria-label="The check starts sandboxes of its own" />
      </CardRow>
      <CardRow name="check.ci" label="Run it in the project's CI on GitHub" htmlFor="ps-check-ci" help="Instead of on this machine: Workroom pushes the files of each commit to check, as you, to the branch workroom-check/TASK of the project's GitHub remote, reads how its checks ended (with gh), then deletes the branch. The commit is as public as the repository. In CI the agent's code runs outside Workroom's sandbox, with the network and with any secret your CI gives a push to those branches: give them none. A commit that changes .github/ is not pushed; it can still change what the tests run (the Makefile, the tests themselves), so a passed check in CI is no more proof than one here. The project's CI must run on pushes to workroom-check/* branches. The agent's own runs of single tests (run_check) stay on this machine.">
        <Switch id="ps-check-ci" checked={inCi} onCheckedChange={setInCi} aria-label="Run the check in the project's CI on GitHub" />
      </CardRow>
      {inCi ? <CardRow name="check.ci-again" label="Run what failed in CI once more" htmlFor="ps-check-ci-again" help="For tests that fail now and then without a fault in the work. When a check in the project's CI fails and none of its lines names a file the task changed, Workroom asks GitHub to run what failed once more, and only the second time counts. A check that passes then has passed, and Workroom still says what failed the first time. A failure that names a changed file counts at once. What it costs: Workroom waits for all of the commit's checks before it asks, the second run takes its time, and a real fault that names no changed file reaches the agent only after it. Both runs together have the time a check may take: an hour, unless you changed it in Settings. The same holds for a check that fails later, on the pull request that Workroom opened for a task: the task waits until the second run has ended, up to two hours, and only then does its agent get the failure. Where GitHub merges finished work by itself and takes it out of its line for merging (its merge queue), the work goes back in line once by itself. With this on, it does so a second time if nothing that failed there names a changed file, or if time ran out there before anything failed. The task's conversation says so each time. Off: every failure counts at once, and work goes back in that line only once.">
        <Switch id="ps-check-ci-again" checked={again} onCheckedChange={setAgain} aria-label="Run what failed in the project's CI once more" />
      </CardRow> : null}
      {inCi ? <AgainRefused p={p} /> : null}
      <CardRow name="check.browsers" label="It uses a browser" htmlFor="ps-check-browsers" help="Shows the check this machine's Playwright browsers, read-only (PLAYWRIGHT_BROWSERS_PATH), and its fonts, for page tests.">
        <Switch id="ps-check-browsers" checked={browsers} onCheckedChange={setBrowsers} aria-label="The check uses a browser" />
      </CardRow>
      <CardFoot id="ps-check-save" words="Save the check" same={same} why={why} onSave={onSave} />
    </section>
  );
}
