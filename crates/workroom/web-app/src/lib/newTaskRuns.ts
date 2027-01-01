// What a new task runs as in the New task form: the agent it stands on, the program and model menus, and the file-edits
// choice, as one value with one function for each event that changes it, and the functions that work out what the form
// shows and sends from it. No React: the form (views/NewTask.tsx) holds the value and only draws what comes out of it.
import type { Carry } from "./newTask";

/** An agent that can be picked, as the form reads them: its id, the program it runs as, and the account or model it fixes. */
export type Agent = { id: string; kind: string; account?: string | null; model?: string | null };
/** One attempt given to an agent, as the row of several holds it. */
export type Attempt = { named: string; kind: string; model: string; effort: string };
/** The agent the project's new tasks get, as far as these rules ask: an empty id is none, `problem` why it cannot be used. */
export type GivenAgent = { id: string; name: string; problem: string | null } | null;
/** What the menus stood on: the program and the model. */
export type Menus = { kind: string; model: string };
/** What Workroom put in the form (a task it offers, or a chat) and what the person had written when it did. */
export type Offer = { chat: boolean; prompt: string; title: string; was: { prompt: string; title: string } & Menus };

/** What the form stands on, as one value. */
export type Runs = {
  /** What the agent menu shows: the program a choice stands for, the empty one the project's own. */
  kind: string;
  /** What the model menu shows. */
  model: string;
  /** What the person chose under File edits themselves; "" while they have not. An agent's own is never put in here, so
   *  that its leave to edit without asking goes when the agent does. */
  mode: string;
  /** The named agent the form stands on, "" for none. */
  named: string;
  /** One asked for (from the Agents page, or the one a chat was held with) that is picked once its file has been read. */
  pending: string;
  /** Whether the person said which named agent, or none: until then the form stands on what the project's new tasks get. */
  said: boolean;
  /** What the menus stood on before an agent was picked for them: the person chose the agent, not these, so what stood
   *  there before is there again when the form opens afresh. */
  before: Menus | null;
  /** Whether the person set the model by hand since the form opened: an agent that is picked for them later leaves it. */
  mine: boolean;
  /** Whether the agent that new tasks of the project get stands in the form as if it were picked. */
  given: boolean;
  /** What the first of several stood on when they were begun: back to one agent with the same, the form is as it was. */
  begun: Attempt | null;
  /** The project the form stood on, for the time a chat's task has none. */
  stood: string;
  /** What Workroom put in the form and what was there when it did, or null; whether it goes back when the form opens
   *  afresh is `offerGoes`. */
  offer: Offer | null;
};

/** The form as it opens, from what a load of the page kept of it: what stood in the menus is what an earlier task stood on. */
export function initialRuns(kept: { kind?: string; model?: string; project?: string }): Runs {
  return { kind: kept.kind ?? "", model: kept.model ?? "", mode: "", named: "", pending: "", said: false,
    before: null, mine: false, given: false, begun: null, stood: kept.project ?? "", offer: null };
}

// Picking a named agent sets the form's choices to its own; they can still be changed before the task is made.
// The agent menu shows what it runs as: its account where it names one (a model server, a second plan), else its
// program's own login. `forThem`: put in for the person, who has not chosen; their file-edits choice and the word on
// the model stay theirs.
function pick(r: Runs, a: Agent, forThem: boolean): Runs {
  const next: Runs = { ...r, named: a.id, before: r.before ?? { kind: r.kind, model: r.model } };
  if (!forThem) { next.mine = false; next.mode = ""; }
  next.kind = a.account || a.kind;
  if (!next.mine) next.model = a.model ?? "";
  return next;
}

// The agent that new tasks of the project get stands in the form as if it were picked, until the person says another or
// none. Taken away again, the menus are what they were.
function dropGiven(r: Runs): Runs {
  const next: Runs = { ...r, given: false, named: "" };
  if (r.before) { next.kind = r.before.kind; if (!r.mine) next.model = r.before.model; next.before = null; }
  return next;
}

/** Whether an offer goes back when the form opens afresh: a chat's, also when the person wrote in it (that form knows
 *  nothing of the chat, and may be another organization's), or one they left as it was and did not create (their own
 *  words are there instead). */
export const offerGoes = (offer: Offer | null, prompt: string, title: string): boolean =>
  !!offer && (offer.chat || (prompt === offer.prompt && title === offer.title));

export type RunsEvent =
  /** The form opens afresh: with or without a chat or an earlier message, or an agent asked for. `fresh` only when a
   *  new opening was asked for and not the same ask twice; `project` is the one asked for, and stands in place of stood. */
  | { what: "open"; fresh: boolean; carry: Carry | null; agent?: string; project?: string; prompt: string; title: string }
  /** The person said which named agent, or none. */
  | { what: "sayAs"; id: string; agents: Agent[] }
  /** The person picked the program. `namedWord`: the program the named agent stands for, "" for none. */
  | { what: "program"; kind: string; namedWord: string }
  /** The person picked the model; it is theirs from then on. */
  | { what: "model"; model: string; program: (k: string) => string }
  | { what: "edits"; mode: string }
  /** Another project is picked. `carryAgent`: the agent a carried chat was held with, "" for none. */
  | { what: "project"; picked: string; carryAgent: string }
  /** The agents were read again: one asked for is picked once its file has been read. `runIt`: whether this project's
   *  tasks can run the one asked for. */
  | { what: "asked"; agents: Agent[]; reading: boolean; carried: string; runIt: boolean }
  /** The agent new tasks of the project get is known or has changed, or what the person said changed under it.
   *  `itsThere`: it is among the agents read. */
  | { what: "its"; agents: Agent[]; getsId: string; itsThere: boolean }
  /** An agent the person picked is no longer among those read: another project may not use it. */
  | { what: "gone" }
  /** The row of several went back to one line: the same picks as the one they were begun with leave the form as it was. */
  | { what: "several"; list: Attempt[]; one: Attempt }
  | { what: "beginSeveral"; one: Attempt }
  /** The task was made: a chat's agent was the chat's, so the next task starts from what the person had chosen themselves. */
  | { what: "made"; keep: boolean };

// What the form stands on when it opens afresh: the carry's words and agent, what stood in the menus before, and what an
// offer left as it was puts back.
function openNow(r: Runs, ev: Extract<RunsEvent, { what: "open" }>): Runs {
  // A carry of any kind: what the form is filled with. `from` or `before` also makes it a chat's or an earlier
  // message's, which the form stands on until the person says otherwise.
  const carry = ev.carry;
  let next: Runs = { ...r, mode: "", named: "", given: false, mine: false, pending: carry?.agent ?? "",
    said: !!(carry?.from || carry?.before || carry?.agent) };
  // What the menus stood on before is there again: the person chose the agent, not these. What they choose in them
  // after that is theirs, and stays.
  if (r.before) next = { ...next, kind: r.before.kind, model: r.before.model, before: null };
  // Whether the offer goes back is `offerGoes`; what it put back is what the next offer stands on.
  const o = r.offer;
  let was: { prompt: string; title: string } = { prompt: ev.prompt, title: ev.title };
  if (o) {
    if (offerGoes(o, ev.prompt, ev.title)) {
      next = { ...next, kind: o.was.kind, model: o.was.model };
      was = { prompt: o.was.prompt, title: o.was.title };
    }
    next = { ...next, offer: null };
  }
  // A chat's or an earlier message's agent, or none, is the one the form stands on.
  if (carry) {
    next = { ...next, offer: { chat: !!(carry.from || carry.before), prompt: carry.prompt, title: carry.title,
      was: { ...was, kind: next.kind, model: next.model } }, kind: carry.kind ?? "" };
    // One from an earlier message runs as that task does until the person says otherwise, also with its model.
    if (carry.before) next = { ...next, model: carry.model ?? "", mine: true };
  }
  if (ev.agent) next = { ...next, pending: ev.agent, said: true };
  return next;
}

export function runsNow(r: Runs, ev: RunsEvent): Runs {
  switch (ev.what) {
    case "open": {
      const stood = ev.project ? { ...r, stood: ev.project } : r;
      // An agent asked for is waited for even when the form does not open afresh: it stands on the form all the same.
      if (!ev.fresh) return ev.agent ? { ...stood, pending: ev.agent, said: true } : stood;
      return openNow(stood, ev);
    }
    case "sayAs": {
      const next: Runs = { ...r, pending: "", named: ev.id, said: true, given: false };
      // None: what stands in the form is taken away again. Another: the agent's own choices are put in, and the person's
      // model word is theirs no more.
      if (!ev.id) return r.given ? dropGiven(next) : next;
      const a = ev.agents.find((x) => x.id === ev.id);
      return a ? pick(next, a, false) : next;
    }
    case "program": {
      let next: Runs = { ...r, kind: ev.kind, pending: "", given: false, said: true };
      if (next.before) next = { ...next, before: { ...next.before, kind: ev.kind } };
      // The program the person picked is not the one the named agent runs as: the agent is let go.
      if (ev.namedWord && ev.kind !== ev.namedWord) next = { ...next, named: "" };
      return next;
    }
    case "model": {
      let next: Runs = { ...r, model: ev.model, mine: true };
      // Picking the model that was kept changes no state of the form, but whose word it is.
      if (next.before && ev.program(next.kind) === ev.program(next.before.kind)) next = { ...next, before: { ...next.before, model: ev.model } };
      return next;
    }
    case "edits":
      return { ...r, mode: ev.mode };
    case "project": {
      // A chat's agent is picked anew in another project, with all it brings: one that can't run it goes on without.
      let next = ev.picked ? { ...r, stood: ev.picked } : r;
      if (r.named && ev.carryAgent === r.named) {
        next = { ...next, named: "", pending: r.named };
        if (r.before) next = { ...next, kind: r.before.kind, model: r.mine ? r.model : r.before.model };
      }
      return next;
    }
    case "asked": {
      if (!r.pending || ev.reading) return r;
      const a = ev.agents.find((x) => x.id === r.pending);
      if (!a || (ev.carried === r.pending && !ev.runIt)) return r;
      return pick({ ...r, pending: "" }, a, true);
    }
    case "its": {
      // Until the person says, the agent that new tasks of the project get stands in the form as if it were picked,
      // where it is among the agents read. What the person said, or picked, stands instead.
      const its = r.said ? "" : ev.getsId;
      if (r.given && (r.said || r.named !== its)) return r.said ? { ...r, given: false } : dropGiven(r);
      if (its && !r.named && ev.itsThere) {
        const a = ev.agents.find((x) => x.id === its);
        if (a) return { ...pick(r, a, true), given: true };
      }
      return r;
    }
    case "gone":
      return { ...dropGiven(r), said: false };
    case "several": {
      const next: Runs = { ...r, begun: null };
      const first = ev.list[0];
      if (!first) return next;
      const was = r.begun ?? ev.one;
      if (first.named === was.named && first.kind === was.kind) {
        return first.model !== was.model ? { ...next, model: first.model, mine: true } : next;
      }
      return { ...next, given: false, said: true, named: first.named, kind: first.kind, model: first.model, mine: !!first.model };
    }
    case "beginSeveral":
      return { ...r, begun: ev.one };
    case "made": {
      const was = r.offer?.was;
      const next: Runs = { ...r, offer: null };
      return ev.keep && was ? { ...next, kind: was.kind, model: was.model, before: null } : next;
    }
  }
}

// ---- What the form shows and sends, worked out from that one value ----

/** Why what it would get cannot be used: then the form names no agent, and says so, until the person does. */
export function itsProblemOf(r: Runs, agent: GivenAgent, itsThere: boolean, reading: boolean): string {
  if (r.said || !agent) return "";
  return agent.problem || (agent.id && !itsThere && !reading ? `${agent.name || agent.id} is not ready to work, and the Agents page says why` : "");
}

/** Whether "None" is sent in so many words, or the task would get what its workspace gives. Where that could not be read or
 *  cannot be used, and the person has not chosen, nothing is said: the server gives the workspace's, or refuses with the reason. */
export function sayNoneOf(r: Runs, getsOn: boolean, agent: GivenAgent, itsProblem: string): boolean {
  return getsOn && (r.said || (!!agent && !itsProblem));
}

/** Then the program and the model kept from an earlier task are not this task's either: the menus show the project's own, and
 *  neither is sent. A model picked since the form opened is the person's word, and goes along. */
export function unsettledOf(r: Runs, getsFailed: boolean, itsProblem: string): boolean {
  return !r.said && (getsFailed || !!itsProblem);
}

/** What the menus show, and what a task on a project is sent for them (`kindNow` and `modelNow`). */
export function menusNow(r: Runs, unsettled: boolean): Menus {
  return { kind: unsettled ? "" : r.kind, model: unsettled && !r.mine ? "" : r.model };
}

/** What a load of the page keeps of the menus: what stood in them before an agent was picked for them. */
export const menusKept = (r: Runs): Menus => r.before ?? { kind: r.kind, model: r.model };

/** An agent the person picked that another project may not use is let go: the form stands on what that project's tasks get. */
export const isLetGo = (r: Runs, namedNow: Agent | null, reading: boolean, getsOn: boolean): boolean =>
  getsOn && r.said && !!r.named && !reading && !r.pending && !namedNow;
