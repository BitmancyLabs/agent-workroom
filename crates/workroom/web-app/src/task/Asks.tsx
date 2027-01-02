// What the agent waits on: a permission to use a tool, or a question for the person. One card a request.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { CHAT_WORDS } from "../lib/chats";
import { writtenBy } from "../lib/commandWrites";
import { Markdown } from "../lib/Markdown";
import { useEffect, useRef, useState } from "react";
import { act, api, takenOut } from "../lib/api";
import { agentName, capital, COMMAND_TOOLS, commandIn, finishWaits, local, ordinal } from "../lib/words";
import { ago, useNow } from "../lib/time";
import { searchOf, searchWords } from "../lib/searches";
import { saidPlain, sentWords, ServiceAsk } from "./ServiceAsk";
import { writtenOut } from "../lib/unseen";
import { CUT, Exactly, Fold, Says, SaysOut, type Shown } from "./WaitCard";

const EDIT_TOOLS = ["Write", "Edit", "MultiEdit", "NotebookEdit"];
// A request of an ACP agent's that says of no known kind what it is. Only the agent's own title does, where it gave one.
export const UNNAMED = "acp:other";
const CHANGE_TOOLS = [...EDIT_TOOLS, "acp:edit", "acp:delete", "acp:move"];

// One answer a request: a second tap while the first is on its way sends nothing. False when it was not sent.
const answering = new Set<string | number>();
export async function answer(id: string | number, body: Record<string, unknown>): Promise<boolean> {
  if (answering.has(id)) return true;
  answering.add(id);
  const sent = !!(await act(() => api("POST", `/api/permissions/${id}/answer`, body)));
  if (sent) setTimeout(() => answering.delete(id), 3000); else answering.delete(id);
  return sent;
}

// The answer a card sends; its buttons are off while it is on its way, and until the card goes. One that was not sent
// can be sent again at once; `mend` then takes out of the card's own words what the person chose to (lib/keyNotice.ts).
export function useAnswer(id: string | number, mend?: (out: (words: string) => string) => void): [boolean, (body: Record<string, unknown>) => void] {
  const [busy, setBusy] = useState(false);
  return [busy, (body) => {
    setBusy(true);
    void answer(id, body).then((sent) => { if (sent) setTimeout(() => setBusy(false), 3000); else { setBusy(false); mend?.(takenOut()); } });
  }];
}

// What the agent wants, in a few words: the card's title, and what "always allow" lets it do.
export function askTitle(p: any): [string, string] {
  if (COMMAND_TOOLS.includes(p.tool)) return ["wants to run a command", "run commands"];
  if (p.tool === "Write") return ["wants to write a file", "change files"];
  if (CHANGE_TOOLS.includes(p.tool)) return ["wants to change a file", "change files"];
  if (["WebFetch", "acp:fetch"].includes(p.tool)) return ["wants to read a web page", "read web pages"];
  const search = searchOf(p.tool);
  if (search) return searchWords(search);
  if (p.tool === UNNAMED) return ["wants to do something Workroom has no name for", "do things Workroom has no name for"];
  // A tool the person added, by its own name and the one they gave where it comes from (`mcp__ID__TOOL`).
  const added = /^mcp__([a-z0-9-]+?)__(.+)$/.exec(String(p.tool));
  const name = added ? `${added[2]} of ${p.service?.to ?? added[1]}` : String(p.tool).replace(/^acp:/, "");
  return [`wants to use ${name}`, `use ${name}`];
}
// A search or a page to read, in plain words: what exactly is asked for (and whatever else the request holds, so that
// nothing is left out), and, when Workroom does it for the agent, where the words go or who reads the address.
export function webAsk(p: any): { text: string; note: string } | null {
  const i = p.input ?? {};
  const search = searchOf(p.tool);
  const main = search ? i.query : p.tool === "WebFetch" ? i.url : null;
  if (typeof main !== "string" || !main) return null;
  const known = ["query", "url", "results", "goes_to", "read_by"];
  const rest = Object.entries(i).filter(([k]) => !known.includes(k)).map(([k, v]) => `${k}: ${typeof v === "string" ? v : JSON.stringify(v)}`);
  const note = i.goes_to ? `Workroom sends these words to ${i.goes_to} and gives the agent up to ${i.results} results.`
    : i.read_by ? "Workroom reads this address, outside the sandbox, and gives the agent the page's text." : "";
  return { text: [main, ...rest].join("\n"), note };
}
// An "always allow" already given, in the words it was offered in: `r` is a row of the task's `task_rules`.
export const grantWords = (r: { tool: string; prefix?: string }) => (r.prefix ? `Run commands that start with “${r.prefix}”`
  : COMMAND_TOOLS.includes(r.tool) ? "Run any command" : capital(askTitle(r)[1]));
const diffLines = (mark: "-" | "+", text: string) => text.split("\n").map((l) => `${mark} ${l}`);
const placesWords = (net: string[]) => net.map((x) => x.replace(/:443$/, "")).join(", ");
// Where the asking agent works and what it reaches, as the server made its sandbox: its own account's places (the
// task view's `network`, from its account, not what new work runs as), what a command it runs reaches (`commands`:
// nothing but the places opened to commands, and for Claude Code not those; all of a model server of the person's own), and a
// quick chat's scratch folder, or a team chat agent's (its chat is a quick chat), not a copy of a project. `network`
// null: the settings no longer offer what it runs as, and its sandbox is not made again, so nothing is said about it.
// `open`: it works with no sandbox, by the person's choice, and nothing holds it to its folder or to those places.
// `tries`: the turn that asks tries things in a copy, and nothing of it is kept (`access: try` on its step).
// `unnamed`: who asks is hidden, and a place can say who it is, so it is said only that there are some.
export type Place = { chat: boolean; room?: boolean; open?: boolean; finished?: boolean; tries?: boolean; unnamed?: boolean; network: string[] | null; commands: string[] | null };
export const placeOf = (v: any, room = false): Place => ({ chat: !!v?.chat, room: room || !!v?.task?.room, open: !!v?.no_sandbox, finished: !!v?.task && finishWaits(v.task), network: Array.isArray(v?.network) ? v.network : null,
  commands: Array.isArray(v?.commands_network) ? v.commands_network : Array.isArray(v?.network) ? v.network : null });
const sameList = (a: string[], b: string[]) => a.length === b.length && a.every((x) => b.includes(x));
// What a command reaches; when that is less than the agent itself reaches, the agent's own places are named too, so
// the card does not read as if the agent could not reach its model.
function reachWords(place: Place) {
  const { network: net, commands: cmd } = place;
  if (cmd === null) return "";
  if (place.unnamed) return cmd.length ? ", and can reach some places on the network: the page of the work names them" : ", with no network";
  if (!cmd.length) return net?.length ? `, with no network (only the agent itself reaches ${placesWords(net)})` : ", with no network";
  if (net && !sameList(net, cmd)) return `, and can reach only ${placesWords(cmd)} (the agent itself reaches ${placesWords(net)})`;
  return `, and can reach only ${placesWords(cmd)}`;
}
const workIn = (place: Place) => (place.tries ? "on a copy of this item's work that is thrown away when the turn ends" : place.room ? "in its own folder of this team chat, not in a project's folder"
  : place.chat ? "in this chat's own scratch folder, not in a project" : "on this task's own copy of the project");
// What the turn a request came from may do with the work: `access` on its step when it started.
export const askedIn = (v: any, p: any): string | undefined => (v?.turns ?? []).find((t: any) => t.id === p.turn_id)?.access;
// Said where "always" is offered for a request of a turn that only tries things: the answer outlasts that turn.
export const ALWAYS_LATER = "An “always” outlasts this try: it holds later too, in turns that change the real work.";
// When the person's own project changes. One who pressed Finish already (the agent combines the work with what came in
// before it) may have a Finish still to press or not, by the project's settings and by how that goes: no promise here.
const changesWhen = (place: Place) => (place.finished ? "You pressed Finish already: the task's page says what comes next."
  : "Your project changes when you finish the task.");
const changesWhere = (place: Place) => (place.open ? "The sandbox is off: a file is changed as if you did it yourself, wherever it is."
  : place.tries ? "Only a copy of this item's work changes, to try something: it is thrown away when the turn ends, and nothing of it is kept."
  : place.room ? "Only the agent's own folder of this team chat changes: your projects' files stay as they are."
  : place.chat ? "Only this chat's own scratch folder changes: a chat has no project of yours to change."
  : `Only this task's own copy of the project changes. ${changesWhen(place)}`);
// Where what is asked for happens and what it can reach, as Workroom made it: said by Workroom, never by the agent. A
// place that is not known yet (the task is still being read) says nothing rather than guess.
export function askWhere(p: any, place: Place): string {
  if (!COMMAND_TOOLS.includes(p.tool)) return CHANGE_TOOLS.includes(p.tool) ? changesWhere(place) : webAsk(p)?.note ?? "";
  if (place.open) return `The sandbox is off: it runs as you, ${workIn(place)}, and can reach whatever you can.`;
  return `It runs in the sandbox, ${workIn(place)}${reachWords(place)}.${place.chat || place.room || place.tries ? "" : ` ${changesWhen(place)}`}`;
}
// What a command is for, in the agent's own words where it gave some. The card says whose words they are, and they stay
// one run of text after that: with their line breaks they could pass for the line under them, which is Workroom's own.
export function AskWhy({ p }: { p: any }) {
  const named = p.tool === UNNAMED, words = String((named ? p.input?.called : commandIn(p.tool, p.input).why) ?? "").replace(/\s+/g, " ").trim();
  return words ? <><Fold><div className="ask-why"><span className="ask-says">{named ? "The agent calls it: " : "The agent says: "}</span>{named ? writtenOut(words) : capital(writtenOut(words))}</div></Fold>
    <SaysOut of={words} /></> : null;
}
// What exactly would run, be written or be sent: a card folds it, with Show all. What the request holds beside what is
// drawn in a way of its own stands under it by its name, so nothing it asks for is left out: `replace_all: true`, a
// command that goes on in the background or runs in another folder. Left out are only a command's time limit or how long
// it waits, and those two where they say no.
const USUAL = ["replace_all", "run_in_background"];
const besides = (i: any, shown: string[]) => Object.entries(i).filter(([k, v]) => !shown.includes(k) && !(v === false && USUAL.includes(k)))
  .map(([k, v]) => `${k}: ${saidPlain(v)}`);
// Known file-request shapes: Claude Code (`file_path`, and `notebook_path` from its own type file), Model only (`path`,
// crates/chat-agent/src/tools.rs) and Antigravity CLI (`Path`, engine/gate.rs / fake_acp.py). Non-Claude shapes apply
// only to file-change tools, never to commands, web asks, or added tools; one with `only` is that tool's alone.
type FileShape = { path: string; only?: string; content?: string; old: string; next: string; edits?: string; allowMissingNext?: boolean };
const AGY_EDIT: FileShape = { path: "Path", old: "Target", next: "Replacement", edits: "Edits" };
const FILE_SHAPES: FileShape[] = [
  { path: "file_path", content: "content", old: "old_string", next: "new_string", edits: "edits", allowMissingNext: true },
  { path: "notebook_path", only: "NotebookEdit", content: "new_source", old: "", next: "" },
  { path: "path", content: "content", old: "old_text", next: "new_text" },
  { ...AGY_EDIT, only: "acp:edit", content: "Content" },
  AGY_EDIT,
];
const fileShapeOf = (p: any): FileShape | undefined => {
  const i = p.input ?? {};
  return FILE_SHAPES.find((s) => (s.only ? s.only === p.tool : s.path === "file_path" || CHANGE_TOOLS.includes(p.tool)) && typeof i[s.path] === "string");
};
const isPair = (e: any, s: FileShape) => typeof e?.[s.old] === "string" && (typeof e[s.next] === "string" || (!!s.allowMissingNext && e[s.next] === undefined));
const pairLines = (e: any, s: FileShape) => [...diffLines("-", e[s.old]), ...diffLines("+", e[s.next] ?? "")];
export const isFileAsk = (p: any) => !COMMAND_TOOLS.includes(p.tool) && !webAsk(p)?.text && !sentWords(p) && !!fileShapeOf(p);
// A command and a path are written out to the last character, other text as it reads (lib/unseen.ts).
export function askExactly(p: any): Shown {
  const [head, rest] = askText(p), text = writtenOut(head, true) + writtenOut(rest);
  return { text, hidden: text !== head + rest };
}
function askText(p: any): [exact: string, rest: string] {
  const i = p.input ?? {};
  const command = commandIn(p.tool, i);
  if (command.line) return [[`$ ${local(command.line)}`, ...besides(i, command.shown)].join("\n"), ""];
  // Its title stands above, as the agent's word (`AskWhy`).
  if (p.tool === UNNAMED) return ["", JSON.stringify(i.input ?? null, null, 2)];
  const told = webAsk(p)?.text ?? sentWords(p);
  const s = told ? undefined : fileShapeOf(p);
  if (told || !s) return ["", told || JSON.stringify(i, null, 2)];
  const raw = i[s.path], shownPath = local(raw);
  const lines = [""], shown = [s.path];
  // A notebook's cell that is taken out gets no new text: what the request says of it stands by name.
  const goes = s.only === "NotebookEdit" && i.edit_mode === "delete";
  if (s.content && !goes && typeof i[s.content] === "string") { lines.push("", i[s.content]); shown.push(s.content); }
  // Every line of the old text and of the new one is marked, as a diff marks them, not only each one's first.
  if (isPair(i, s)) { lines.push("", ...pairLines(i, s)); shown.push(s.old, s.next); }
  if (s.edits && Array.isArray(i[s.edits]) && i[s.edits].length > 0 && i[s.edits].every((e: any) => isPair(e, s))) {
    for (const e of i[s.edits]) lines.push("", ...pairLines(e, s), ...besides(e, [s.old, s.next]));
    shown.push(s.edits);
  }
  const rest = besides(i, shown);
  return [shownPath || (raw ? "." : ""), [...lines, ...(rest.length ? ["", ...rest] : [])].join("\n")];
}

// A command that writes files asks every time; one the agent's file tool makes shows as a diff and follows the rule
// for edits.
const USE_EDIT = "Not as a shell command: make this change with your file edit tool (Edit or Write), and change files that way from now on. File edits show as a diff and follow the person's rule for edits, while shell commands follow their rule for commands.";
// The lines a card adds when the same turn keeps asking: that this is a new request (with its number), and what a
// file-writing command changes, with an answer that tells the agent to edit with its file tool instead.
export function AskNew({ p }: { p: any }) {
  const n = Number(p.asked_before ?? 0);
  return n > 0 ? <div className="ask-new">New request, the {ordinal(n + 1)} in this turn. Your answer to the last one went through.</div> : null;
}
export function AskWrites({ p, busy, ans }: { p: any; busy: boolean; ans: (body: Record<string, unknown>) => void }) {
  const wrote = writtenBy(commandIn(p.tool, p.input).line);
  if (!wrote) return null;
  const named = wrote.files.slice(0, 4), others = wrote.more || wrote.files.length > named.length;
  return <div className="ask-writes">{named.length ? `This command writes ${writtenOut(named.join(", "), true)}${others ? " and other files" : ""}. ` : "This command writes files. "}
    An edit made with the agent's file tool shows as a diff and follows your rule for edits.{" "}
    <button className="link ask-use-edit" type="button" disabled={busy} onClick={() => ans({ decision: "deny", message: USE_EDIT })}>Ask it to use its edit tool</button></div>;
}

// One request, one card: what the agent wants and why (its own words, when it gave some), what that can touch, what
// exactly would run or change (its first lines, and Show all), and three answers. "Always allow…" opens the standing answers; "Say no, and why" opens a note for the agent.
export function PermissionCard({ p, projectName, speaker, place }: { p: any; projectName: string; speaker?: string | null; place: Place }) {
  const [open, setOpen] = useState<"" | "always" | "deny">("");
  const [note, setNote] = useState("");
  const [busy, ans] = useAnswer(p.id, setNote);
  // How long it has waited counts on while the card is up: nothing else redraws it while the turn waits on the person.
  useNow(1000);
  const noteRef = useRef<HTMLInputElement>(null);
  useEffect(() => { if (open === "deny") noteRef.current?.focus(); }, [open]);
  const [title] = askTitle(p);
  const where = askWhere(p, place);
  return (
    <div className="ask-card perm" data-perm={p.id}>
      <div className="head"><h3>{`${agentName("author", speaker)} ${title}`}</h3><span className="wait">{`waiting ${ago(p.asked_ts)}`}</span></div>
      <AskNew p={p} />
      <AskWhy p={p} />
      {where ? <div className="note">{where}</div> : null}
      <Exactly {...askExactly(p)} cut={p.cut} tall={!COMMAND_TOOLS.includes(p.tool)} />
      <ServiceAsk s={p.service} />
      <AskWrites p={p} busy={busy} ans={ans} />
      <div className="row ask-buttons">
        <button className="primary perm-allow" type="button" disabled={busy} onClick={() => ans({ decision: "allow" })}>Allow</button>
        <button className="perm-more" type="button" disabled={busy} aria-expanded={open === "always"} onClick={() => setOpen(open === "always" ? "" : "always")}>Always allow…</button>
        <button className="danger perm-deny" type="button" disabled={busy} onClick={() => ans({ decision: "deny", message: "" })}>Deny</button>
        <span className="grow" />
        <button className="link perm-deny-note" type="button" disabled={busy} onClick={() => setOpen(open === "deny" ? "" : "deny")}>Say no, and why</button>
      </div>
      <AlwaysRow p={p} hidden={open !== "always"} tries={!!place.tries} projectName={projectName} speaker={speaker} busy={busy} ans={ans} />
      <div className="row deny-row" hidden={open !== "deny"}>
        <input ref={noteRef} type="text" className="perm-why" aria-label="What it should do instead" placeholder="What should it do instead? (optional)" value={note} onChange={(e) => setNote(e.target.value)} />
        <button className="danger perm-deny-send" type="button" disabled={busy} onClick={() => ans({ decision: "deny", message: note })}>Say no</button>
      </div>
      {/* An ACP agent may take steering words during the turn; otherwise they follow as the next message. */}
      {open === "deny" && String(p.tool ?? "").startsWith("acp:")
        ? <div className="note perm-why-later">Your words reach it as soon as it can read them: while it works, or when this turn ends.</div> : null}
    </div>
  );
}

// "Always allow", for the rest of this task or for every task of its project. On a command it holds for commands that
// start with the words in the box (the program and its subcommand, to begin with). A line of several commands
// (pipes, ;, &&, ||) goes ahead when each of its commands is allowed by its words or only reads: "cargo test" allows
// "cargo test 2>&1 | tail", never "cargo test; curl ...". A line with more than one command that does more than read
// has a box for each, given together with one press; each can be changed or left out. One with a variable, a command
// inside it or output to a file has no such words: its box starts empty.
// The project-wide answer, and for how long it holds where the settings give it an end (`rules.project_allow_days`).
const projectWords = (projectName: string, days?: number) =>
  `${projectName === CHAT_WORDS ? "In every quick chat" : `In every task of ${projectName}`}${days ? `, for ${days === 1 ? "a day" : `${days} days`}` : ""}`;

export const ALL_UNNAMED = "That covers every request Workroom has no name for, whatever the agent calls it. You can take it back: for this task in its Details, for the project in its settings.";
function AlwaysRow({ p, hidden, tries, projectName, speaker, busy, ans }: { p: any; hidden: boolean; tries: boolean; projectName: string; speaker?: string | null; busy: boolean; ans: (body: Record<string, unknown>) => void }) {
  // One row for each command of the line that needs the person's yes; an empty one when no words can be offered.
  const [rows, setRows] = useState<string[]>(p.prefixes?.length ? p.prefixes : [p.prefix ?? ""]);
  const [left, setLeft] = useState(false);
  const words = rows.map((r) => r.trim());
  const send = (scope: string, given: string[]) => ans({ decision: "allow_always", scope, ...(given.length > 1 ? { prefixes: given } : given.length ? { prefix: given[0] } : {}) });
  const [, doing] = askTitle(p);
  const later = tries ? <div className="dim small perm-later">{ALWAYS_LATER}</div> : null;
  if (!COMMAND_TOOLS.includes(p.tool)) {
    return <div className="always-row" hidden={hidden}>
      {later}
      <div className="dim small">{`Let ${agentName("author", speaker)} ${doing} without asking:`}</div>
      {p.tool === UNNAMED ? <div className="dim small perm-wide">{ALL_UNNAMED}</div> : null}
      <div className="row">
        <button className="perm-always" type="button" disabled={busy} onClick={() => send("task", [])}>In this task</button>
        <button className="perm-always-project" type="button" disabled={busy} onClick={() => send("project", [])}>{projectWords(projectName, p.allow_days)}</button>
      </div>
    </div>;
  }
  const command = commandIn(p.tool, p.input);
  // The server would refuse any words for a command it does not read: none are asked for.
  if (!command.byWords) {
    return <div className="always-row" hidden={hidden}>
      {later}
      <div className="dim small perm-about">Workroom cannot yet allow a command asked for in this way by the words it starts with. You can allow every command, whatever it is:</div>
      <div className="row"><button className="perm-always-all" type="button" disabled={busy} onClick={() => send("task", [])}>Every command, in this task</button></div>
    </div>;
  }
  const none = words.some((w) => !w);
  // That a command only reads lets none of Antigravity CLI's through (`command_and_rules`, rules/command.rs).
  const orReads = !command.shown.includes("CommandLine");
  const asks: string[] = p.still_asks ?? [];
  const about = asks.length && p.prefixes?.length ? `This line keeps asking, because of ${asks.map((c) => `“${writtenOut(c, true)}”`).join(" and ")}. You can still allow the rest of it.`
    : left ? "This line keeps asking, for what you left out."
    : rows.length > 1 ? "This line runs several commands that need your yes. It goes ahead by itself once commands that start with these words are allowed:"
    : !p.prefix ? "No words cover this line alone. You can still allow the commands that start with some words:"
    : /[;&|]/.test(command.line) ? `A line of several commands goes ahead when each of them is allowed by its words${orReads ? " or only reads" : ""}.` : "";
  return <div className="always-row" hidden={hidden}>
    {later}
    {about ? <div className="dim small perm-about">{about}</div> : null}
    {rows.map((r, n) => {
      const box = <input type="text" className="perm-prefix mono" value={r} onChange={(e) => setRows(rows.map((was, i) => (i === n ? e.target.value : was)))} placeholder="e.g. cargo test" autoComplete="off" spellCheck={false}
        aria-label={rows.length > 1 ? `Commands that start with, ${n + 1} of ${rows.length}` : undefined}
        title={`The words a command must start with. In a line of several commands, each must be allowed${orReads ? " or only read" : ""}; a line with $, \` or output to a file asks.`} />;
      if (rows.length < 2) return <label className="small" key={n}>Commands that start with{box}</label>;
      return <div className="row perm-words" key={n}>{box}
        <button className="link perm-leave" type="button" disabled={busy} aria-label={`Leave out “${words[n]}”`} onClick={() => { setRows(rows.filter((_, i) => i !== n)); setLeft(true); }}>Leave out</button>
      </div>;
    })}
    <div className="row">
      <button className="perm-always" type="button" disabled={busy || none} onClick={() => send("task", words)}>In this task</button>
      <button className="perm-always-project" type="button" disabled={busy || none} onClick={() => send("project", words)}>{projectWords(projectName, p.allow_days)}</button>
      <button className="link perm-always-all" type="button" disabled={busy} title="Every command, whatever it is, for the rest of this task" onClick={() => send("task", [])}>or every command, in this task</button>
    </div>
  </div>;
}

// Plan mode's last step: the agent asks to start work on its plan (Claude Code's ExitPlanMode). The request carries
// the plan, the text of the file the agent wrote it in, so the person reads what they approve. A request without one
// (the agent could not write its plan, or an older program) says so instead of showing an empty request. In a turn that
// only reads the work (`access: read` on its step: `reads`) nothing can be carried out: the card says the agent goes on
// reading and reports, and approving switches nothing, as the server does. In one that tries things (`place.tries`) the
// plan is carried out in the copy, and approving it switches nothing either: the task's mode stays for the real work.
export const PLAN_TOOL = "ExitPlanMode";
export const planOf = (p: any): string => (typeof p?.input?.plan === "string" ? p.input.plan.trim() : "");
const KEEP_PLANNING = "The person wants you to keep planning: change nothing yet.";
export function PlanCard({ p, place, reads = false }: { p: any; place: Place; reads?: boolean }) {
  const [open, setOpen] = useState(false);
  const [note, setNote] = useState("");
  const [busy, ans] = useAnswer(p.id, setNote);
  const noteRef = useRef<HTMLInputElement>(null);
  useEffect(() => { if (open) noteRef.current?.focus(); }, [open]);
  const plan = planOf(p);
  return (
    <div className="ask-card perm plan" data-perm={p.id}>
      <div className="head"><h3>{`${agentName("author")} wants to start work on this plan`}</h3><span className="wait">{`waiting ${ago(p.asked_ts)}`}</span></div>
      <AskNew p={p} />
      {p.cut ? <Says data-cut>{CUT}</Says> : null}
      {plan ? <div className="say md-say plan-text"><Markdown answered text={plan} /></div>
        : <div className="ask-why plan-none">No plan text was sent with this request. Read what the agent said above before you let it start, or ask it for its plan.</div>}
      {reads
        ? <div className="note plan-reads">This step only reads the work, so the agent can read here and change no file: every change it tries is refused. Go on: it goes on in this turn, reading only, and reports what it found and what it would change. The task keeps its mode for the next step that changes the work. Keep planning: it hears what you write.</div>
        : place.tries
        ? <div className="note plan-tries">Start work: the agent tries the plan in this turn, and each change it makes follows your rules for edits. {changesWhere(place)} Your yes is for this turn alone: the task keeps its mode for the next step that changes the work. Keep planning: it changes nothing yet, and hears what you write.</div>
        : <div className="note">Start work: the task leaves plan mode and the agent goes on in this turn. Each change it makes then follows your rules for edits. {changesWhere(place)} Keep planning: it changes nothing yet, and hears what you write.</div>}
      <div className="row ask-buttons">
        <button className="primary perm-allow plan-start" type="button" disabled={busy} onClick={() => ans({ decision: "allow" })}>{reads ? "Go on, reading only" : "Start work"}</button>
        <button className="plan-keep" type="button" disabled={busy} aria-expanded={open} onClick={() => setOpen(!open)}>Keep planning…</button>
      </div>
      <div className="row deny-row" hidden={!open}>
        <input ref={noteRef} type="text" className="perm-why" aria-label="What to change in the plan" placeholder="What should change in the plan? (optional)" value={note} onChange={(e) => setNote(e.target.value)} />
        <button className="danger perm-deny plan-keep-send" type="button" disabled={busy} onClick={() => ans({ decision: "deny", message: note.trim() ? `${KEEP_PLANNING} ${note.trim()}` : KEEP_PLANNING })}>Keep planning</button>
      </div>
    </div>
  );
}

// One question with one answer to pick: a tap on an option is the answer, sent at once. Several questions, or several
// answers to pick, are sent together with Send answer. Words of the person's own always go with Send.
export function QuestionCard({ p }: { p: any }) {
  const questions: any[] = p.input?.questions ?? [];
  const oneClick = questions.length === 1 && !questions[0].multiSelect;
  const [chosen, setChosen] = useState<Record<number, string[]>>({});
  const [own, setOwn] = useState<Record<number, string>>({});
  const [busy, ans] = useAnswer(p.id, (out) => setOwn((now) => Object.fromEntries(Object.entries(now).map(([i, a]) => [i, out(a)]))));
  // Sent with a question still open: each such question says so where it stands, until it has an answer.
  const [tried, setTried] = useState(false);
  const card = useRef<HTMLDivElement>(null);
  const answerOf = (i: number) => [...(chosen[i] ?? []), (own[i] ?? "").trim()].filter(Boolean).join(", ");
  const pick = (q: any, i: number, label: string) => {
    const list = chosen[i] ?? [];
    const next = q.multiSelect ? (list.includes(label) ? list.filter((x) => x !== label) : [...list, label]) : [label];
    setChosen({ ...chosen, [i]: next });
    if (oneClick && !(own[i] ?? "").trim()) ans({ decision: "allow", answers: { [q.question]: label } });
  };
  const send = () => {
    const open = questions.findIndex((_, i) => !answerOf(i));
    if (open >= 0) {
      setTried(true);
      card.current?.querySelectorAll<HTMLInputElement>(".q-own")[open]?.focus();
      return;
    }
    // The agent has its answers by the question's words: two asked in the same words are answered in one.
    const answers: Record<string, string> = {};
    questions.forEach((q, i) => { answers[q.question] = answers[q.question] ? `${answers[q.question]}, ${answerOf(i)}` : answerOf(i); });
    ans({ decision: "allow", answers });
  };
  return (
    <div ref={card} className="ask-card perm question" data-perm={p.id}>
      <div className="dim small q-how">{!questions.some((q) => q.options?.length) && questions.length === 1 ? "The agent asks you. Write your answer and send it."
        : oneClick ? "The agent asks you. Pick an answer and it is sent, or write your own and send it."
        : questions.length > 1 ? `The agent asks you ${questions.length} things. Answer each, then send them together.` : "The agent asks you. Pick all that fit, then send."}</div>
      {questions.map((q, i) => (
        <div key={i} className={i ? "mt-3" : undefined}>
          {questions.length > 1 ? <div className="dim small q-count">{`${i + 1} of ${questions.length}${q.multiSelect ? ": pick all that fit" : ""}`}</div> : null}
          <div className="q-text" id={`q-${p.id}-${i}`} role="heading" aria-level={3}><Markdown answered text={String(q.question ?? "")} /></div>
          <div className="row">
            {(q.options ?? []).map((o: any) => {
              const on = (chosen[i] ?? []).includes(o.label);
              return <button key={o.label} className={`q-option${on ? " on" : ""}`} type="button" title={o.description ?? ""} data-label={o.label} aria-pressed={on} disabled={busy} onClick={() => pick(q, i, o.label)}>
                {writtenOut(String(o.label))}{o.description && o.description !== o.label ? <span className="q-help">{writtenOut(String(o.description))}</span> : null}</button>;
            })}
            <input type="text" className="q-own" aria-label="Your own answer" aria-describedby={`q-${p.id}-${i}${tried && !answerOf(i) ? ` q-${p.id}-${i}-open` : ""}`} aria-invalid={tried && !answerOf(i) ? true : undefined} placeholder="Or answer in your own words" value={own[i] ?? ""} onChange={(e) => setOwn({ ...own, [i]: e.target.value })} />
          </div>
          <SaysOut of={(q.options ?? []).map((o: any) => `${o.label}\n${o.description ?? ""}`).join("\n")} />
          {tried && !answerOf(i) ? <p id={`q-${p.id}-${i}-open`} role="alert" className="q-open text-xs font-medium text-destructive">Pick an answer or write one.</p> : null}
        </div>
      ))}
      <div className="row spaced">
        <button className="primary q-send" type="button" disabled={busy} onClick={send}>{questions.length > 1 ? "Send answers" : "Send answer"}</button>
        <button className="danger perm-deny" type="button" disabled={busy} onClick={() => ans({ decision: "deny", message: "The person did not answer the question." })}>Decline</button>
      </div>
    </div>
  );
}

// The card for one request that waits for the person, by what the agent asks: a question, to start work on its
// plan, or to use a tool. The task's chat and a team chat show the same cards.
// `v` is the view of the task that asks.
// `room`: the card is shown in a team chat, where the asking agent works in a scratch folder of its own.
export function AskCard({ p, v, projectName, speaker, room = false }: { p: any; v: any; projectName: string; speaker?: string | null; room?: boolean }) {
  if (p.tool === "AskUserQuestion") return <QuestionCard p={p} />;
  const access = askedIn(v, p), place = { ...placeOf(v, room), tries: access === "try" };
  if (p.tool === PLAN_TOOL) return <PlanCard p={p} place={place} reads={access === "read"} />;
  return <PermissionCard p={p} projectName={projectName} speaker={speaker} place={place} />;
}
