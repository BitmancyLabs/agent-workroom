// Starting a task that was just made, for every form whose button says it starts one.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { act, api } from "./api";

/** Start task `id`, as its own page's Start does. On a workflow whose first step starts its agent by itself nothing is
 *  asked: it is starting already. A refusal is said, and the task stays as it was made. */
export async function startMade(id: number) {
  const view: any = await api("GET", `/api/tasks/${id}`).catch(() => null);
  if (view?.workflow?.step?.starts === true) return;
  await act(() => api("POST", `/api/tasks/${id}/start`), null);
}
