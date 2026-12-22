// The name of what a task on a project runs as, by the word a task names (a kind's word or an account's id): its
// project's list, the quick chats' for a chat, else any list that has it. The word itself only when none has.
/* eslint-disable @typescript-eslint/no-explicit-any */
export const runsAsName = (st: any, projectId: number, word: string): string => {
  const lists: any[][] = [st?.projects?.find((p: any) => p.id === projectId)?.kinds ?? [], st?.chats_project === projectId ? st?.chat_kinds ?? [] : [],
    ...(st?.projects ?? []).map((p: any) => p.kinds ?? []), st?.chat_kinds ?? []];
  for (const l of lists) { const k = l.find((x: any) => x.word === word); if (k?.name) return k.name; }
  return word;
};
