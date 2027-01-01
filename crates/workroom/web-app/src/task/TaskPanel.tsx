// What stands in a task's details beside its cards: the tabs, the pane of the one that is open, and the two groups of buttons.
/* eslint-disable @typescript-eslint/no-explicit-any */
import type { Tab } from "../lib/openTask";
import { isYours } from "../lib/move";
import { countOfWork } from "./Diff";
import { LaterMenu } from "./Later";
import type { useMessages } from "./Messages";
import type { Action, Actions, Offers } from "./offers";

export function TabBar({ tab, setTab, chat, diff, box }: { tab: Tab; setTab: (tab: Tab) => void; chat: boolean; diff: any; box: ReturnType<typeof useMessages>["data"] }) {
  const heldN = box?.held ?? 0;
  return (
    <div className="tabs" id="tabs">
      <button data-tab="session" className={tab === "session" ? "on" : undefined} type="button" onClick={() => setTab("session")}>Overview</button>
      <button data-tab="changes" className={tab === "changes" ? "on" : undefined} type="button" onClick={() => setTab("changes")}>{chat ? "Files" : "Changes"} <span id="tab-changes-n" className="dim">{countOfWork(diff) || ""}</span></button>
      <button data-tab="record" className={tab === "record" ? "on" : undefined} type="button" onClick={() => setTab("record")}>Record</button>
      {chat ? null : <button data-tab="messages" className={tab === "messages" ? "on" : undefined} type="button" onClick={() => setTab("messages")}>Messages <span id="tab-messages-n" className={heldN ? "count warn" : "dim"}>{heldN ? String(heldN) : box?.messages.length ? String(box.messages.length) : ""}</span></button>}
    </div>
  );
}

function Buttons({ keys, offers, actions }: { keys: Action[]; offers: Offers; actions: Actions }) {
  return keys.map((key) => {
    const { label, title, cls } = offers.buttons[key];
    return <button key={key} id={`act-${key}`} className={cls} type="button" hidden={!offers.show[key]} title={title} onClick={() => void actions[key]()}>{label}</button>;
  });
}

/** What takes the task further. */
export const MainButtons = (of: { offers: Offers; actions: Actions }) =>
  <Buttons keys={["start", "here", "done", "combine", "keep", "merge", "retry", "stop", "carry"]} {...of} />;

/** What else can be done with it. `asRead`: the task as the server has it, put aside or not. */
export const MoreButtons = ({ task, asRead, ...of }: { task: any; asRead: any; offers: Offers; actions: Actions }) => <>
  <Buttons keys={["check", "update"]} {...of} />
  {isYours(task) ? <LaterMenu task={asRead} trigger={<button id="act-later" type="button" title="Put this aside: it leaves Needs you and comes back by itself. Nothing else about it changes." />} /> : null}
  <Buttons keys={["archive", "unkeep", "discard"]} {...of} />
</>;
