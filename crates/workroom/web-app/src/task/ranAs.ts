// What an agent runs as in words, as the page of several attempts and the card of a suggestion both say it.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { kindsOf } from "../views/agentChoice";
import { modelsOf } from "./chatView";

/** `answered`: the model that answered, as its program said, for one that was left to the agent's own choice. */
export type RunsAs = { named?: string; runs_as: string; runs_as_name: string; model: string; effort?: string; answered?: string | null };

/** The model by its name. An account that runs one model, as one of a model server does, is said as the form for a new
 *  task says it, and not as its program names it. */
export function modelWords(st: any, agent: RunsAs, project: string): string {
  const models = modelsOf(st?.agent_reports?.[agent.runs_as]);
  const word = agent.model || agent.answered;
  return kindsOf(st, project).find((k) => k.word === agent.runs_as)?.model
    || (word ? models.find((m: any) => m.value === word)?.name ?? word : "its default model");
}
