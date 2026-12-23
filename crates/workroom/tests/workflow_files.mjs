// Workflow files as people may write them, and changes to them as the Workflows page makes them, by chance but the same
// every time from one seed. tests/web-lib.mjs makes each change to the file's text and has a YAML reader say what came
// of it. A comment made here has a number (`# note 7.`), so that a lost one can be named.

const IDS = ["todo", "build", "review", "done", "new-step", "a", "a-b", "on", "no"];
const WORDS = ["ok", "fail", "needs work", "yes", "a:b", "a: b", "ok #1", "\"q\"", "it's", "true", "$1", "-x"];
const TEXTS = ["New name", "a: b", "$1 $&", "it's", "two # x", "two\nlines", "#x", "- y", "3"];

export function workflowFiles(seed) {
  const random = () => { seed = (seed * 1664525 + 1013904223) >>> 0; return seed / 2 ** 32; };
  const chance = (p) => random() < p;
  const upTo = (n) => 1 + Math.floor(random() * n);
  const pick = (list) => list[Math.floor(random() * list.length)];
  const some = (list, n) => [...new Set(Array.from({ length: n }, () => pick(list)))];
  const shuffled = (list) => list.map((x) => [random(), x]).sort((x, y) => x[0] - y[0]).map((x) => x[1]);
  const spaces = (n) => " ".repeat(n);
  let notes = 0;
  const comment = () => `# note ${++notes}.`;
  const note = () => (chance(0.25) ? `  ${comment()}` : "");

  // A word as it may be written: plain where YAML takes it so, or in either kind of quotes.
  const inQuotes = (word) => (chance(0.5) ? JSON.stringify(word) : `'${word.replace(/'/g, "''")}'`);
  const written = (word) => (/^[a-z$][^#"]*$/i.test(word) && !/: |^true$/.test(word) && chance(0.6) ? word : inQuotes(word));
  const inFlow = (word) => (/^[a-z][\w -]*$/.test(word) && word !== "true" && chance(0.7) ? word : JSON.stringify(word));

  // Texts over several lines, with lines in them that look like something else. `at` is how deep the key is.
  const longText = (at) => pick([
    `|\n${at}  - id: x\n${at}  # the end`,
    `|-\n${at}  # first\n${at}    deep\n\n${at}  x: {move_to: todo}`,
    `>\n${at} folded\n${at} # y\n`,
    `|2\n${at}    deep\n${at}  # y`,
    `"one\n${at}  # two"${note()}`,
    `plain${note()}`,
    `plain\n${at}  over two lines${note()}`,
    `"go on with {move_to: ${pick(IDS)}}"${note()}`,
  ]);

  function outcomes(at, step) {
    const entries = some(WORDS, upTo(3)).map((word) => [word, step()]);
    if (chance(0.1)) return `outcomes: {}${note()}`;
    if (chance(0.15)) return `outcomes: {${entries.map(([word, to]) => `${inFlow(word)}: ${inFlow(to)}`).join(", ")}}${note()}`;
    const deeper = at + spaces(pick([1, 2, 2, 4]));
    return [`outcomes:${note()}`, ...entries.flatMap(([word, to]) => [`${deeper}${written(word)}: ${written(to)}${note()}`, ...(chance(0.1) ? [`${deeper}${comment()}`] : [])])].join("\n");
  }

  function triggers(at, step) {
    if (chance(0.1)) return `on: ${pick(["{}", "{ }"])}${note()}`;
    if (chance(0.1)) return `on: {enter: [start_agent]}${note()}`;
    const action = () => pick(["start_agent", "use_outcome", "\"start_agent\"", `{move_to: ${inFlow(step())}}`, `{ "move_to": ${inFlow(step())} }`, `{run_command: "a, {move_to: ${step()}}"}`]);
    const oneLine = () => `[${Array.from({ length: upTo(3) }, action).join(pick([", ", ","]))}${pick(["", "", " "])}]${note()}`;
    const block = () => {
      const deep = at + spaces(pick([2, 4, 4, 5]));
      const item = () => pick([action(), `move_to: ${written(step())}`, `run_command: |\n${deep}    # hi\n${deep}    - start_agent`]);
      return `${note()}\n${Array.from({ length: upTo(3) }, () => `${deep}- ${item()}`).join("\n")}`;
    };
    return [`on:${note()}`, ...some(["enter", "turn_end", "comment"], 2).map((trigger) => `${at}  ${trigger}:${chance(0.5) ? ` ${oneLine()}` : block()}`)].join("\n");
  }

  function stepOf(id, at, step) {
    const stall = [`on_stall: ${written(step())}${note()}`, `stall_after: 2h${note()}`];
    const keys = [`id: ${written(id)}${note()}`, `name: ${pick(["To do", "It's on", "\"A: b\"", "a \"b\" c"])}${note()}`, `category: active${note()}`];
    if (chance(0.2)) keys.push(`agent: bob${note()}`);
    if (chance(0.3)) keys.push(`prompt: ${longText(at)}`);
    if (chance(0.2)) keys.push(`on_cap: ${written(step())}${note()}`);
    if (chance(0.2)) keys.push(...(chance(0.5) ? stall : stall.reverse()));
    if (chance(0.2)) keys.push(`show:${note()}\n${at}${pick(["", "  "])}- diff${note()}`);
    if (chance(0.65)) keys.push(outcomes(at, step));
    if (chance(0.65)) keys.push(triggers(at, step));
    return chance(0.4) ? shuffled(keys) : keys;
  }

  function file() {
    const ids = chance(0.05) ? [] : some(IDS, upTo(4)), step = () => pick(ids);
    const lines = [];
    if (chance(0.6)) lines.push(`schema: 1${note()}`);
    if (chance(0.6)) lines.push(`id: w${note()}`);
    lines.push(pick([`name: ${inQuotes("My flow")}${note()}`, `name: It's mine${note()}`, "name: |\n  My\n  # flow", `name: "two\n  lines"${note()}`, "about: x"]));
    if (ids.length && chance(0.75)) lines.push(`${pick(["start:", "start:", "\"start\":", "start :"])} ${written(step())}${note()}`);
    if (chance(0.3)) lines.push(pick(["", comment()]));
    lines.push(ids.length ? `steps:${note()}` : `${pick(["steps: []", "steps:"])}${note()}`);
    const list = spaces(pick([0, 2, 2, 4])), dash = `-${spaces(pick([1, 1, 1, 2, 3]))}`, at = list + spaces(dash.length);
    for (const id of ids) {
      if (chance(0.3)) lines.push(pick(["", list + comment(), comment()]));
      if (chance(0.04)) { lines.push(`${list}- {id: ${inFlow(id)}, name: n, category: active, outcomes: {ok: ${inFlow(step())}}}${note()}`); continue; }
      stepOf(id, at, step).forEach((key, n) => {
        lines.push((n ? at : list + dash) + key);
        if (chance(0.05)) lines.push(pick(["", at + comment(), comment()]));
      });
    }
    if (chance(0.3)) lines.push(pick(["", "schedules:\n- id: s\n  every: day", comment()]));
    const text = lines.join("\n") + pick(["", "\n"]);
    return chance(0.12) ? text.replaceAll("\n", "\r\n") : text;
  }

  // A change the page could make to a file that says `doc`.
  function changeTo(doc) {
    const steps = doc.steps ?? [], ids = steps.map((s) => s.id);
    const added = { op: "add", step: pick(IDS.filter((id) => !ids.includes(id))), name: pick(["New step", "A: b"]), category: "active" };
    const top = { op: "top", key: pick(["name", "about", "start"]), value: pick(TEXTS) };
    if (!steps.length) return pick([added, top]);
    const step = pick(ids), words = Object.keys(steps.find((s) => s.id === step).outcomes ?? {});
    const word = words.length && chance(0.8) ? pick(words) : pick(WORDS);
    const key = (name, ...values) => ({ op: "key", step, key: name, value: pick(values) });
    const action = (trigger, name) => ({ op: "action", step, trigger, action: name, on: chance(0.5) });
    return pick([
      added, top, { op: "remove", step }, { op: "remove", step }, { op: "rename-step", step, to: added.step }, { op: "rename-step", step, to: added.step },
      key("name", ...TEXTS), key("manual", true, false, undefined), key(pick(["agent", "prompt", "about", "on_cap", "on_stall", "stall_after"]), undefined, "", ...TEXTS),
      { op: "outcome", step, word, to: pick(ids) }, { op: "drop-outcome", step, word }, { op: "rename-outcome", step, word, to: pick(WORDS.filter((w) => !words.includes(w))) },
      action("enter", "start_agent"), action("turn_end", "use_outcome"),
    ]);
  }

  return { file, changeTo };
}
