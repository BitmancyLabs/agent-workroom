// The conversation a task's page shows, made from the task's events: its blocks, an earlier part that was asked for, and
// what the agent does now.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useMemo } from "react";
import type { Want } from "../lib/openTask";
import { ACCESS_WORDS, accessOf } from "../lib/workflows";
import { contextOf, reportOf } from "./chatView";
import { buildConversation, nowDoing, type Ev, type TurnAccess } from "./conversation";
import { useEarlyPart } from "./useEarlyPart";

export function useConversation({ id, v, st, events, want, now }: { id: number; v: any; st: any; events: Ev[]; want?: Want; now: number }) {
  const task = v?.task;
  const roles = useMemo(() => Object.fromEntries((v?.sessions ?? []).map((s: any) => [s.id, s.role])), [v?.sessions]);
  // An older note that the base is behind gets its button from the task's project (a quick chat has none).
  const whereProject = v?.task && !v.chat ? Number(v.task.project_id) : 0;
  // On a workflow of the person's own, each turn says what its agent may do with the work.
  const ownFlow = !!v?.workflow && !v.workflow.builtin;
  const access = useMemo<TurnAccess>(() => (ownFlow ? Object.fromEntries((v?.turns ?? []).map((t: any) => [t.id, ACCESS_WORDS[accessOf(t.access)].turn])) : {}), [ownFlow, v?.turns]);
  const blocks = useMemo(() => buildConversation(events, roles, v?.task?.speaker, whereProject ? { project: whereProject, task: id } : undefined, access),
    [events, roles, v?.task?.speaker, whereProject, id, access]);
  const asked = useMemo(() => (want?.place ? { ...want.place, n: want.n } : undefined), [want?.n]);
  const early = useEarlyPart(id, asked, v?.events_cut ? events[0]?.id : undefined);
  const earlyBlocks = useMemo(() => (early ? buildConversation(early.events, roles, early.speaker, undefined, access) : []), [early, roles, access]);
  // How long the conversation was after the agent's last answer: a long one is what a wait for its first word is.
  const held = contextOf(task ? reportOf(st, task) : null)?.used ?? null;
  // A long wait is said once it has gone on a while: looked at every ten seconds, not with every tick of the clock.
  const tens = Math.floor(now / 10) * 10;
  const doing = useMemo(() => nowDoing(events, held, tens), [events, held, tens]);
  return { roles, blocks, asked, early: early && { blocks: earlyBlocks, more: early.earlier }, doing };
}
