import { logAction } from "@/components/workbench/log";
import { toast } from "./toast";
import { act, api } from "./api";

// Whether a task (as /api/state or /api/tasks/ID gives it) is archived.
export const isArchived = (t: { archived_ts?: number } | null | undefined): boolean => (t?.archived_ts ?? 0) > 0;

// Archive a task or bring it back, as in Claude Code: it leaves or rejoins its project's list in the side column
// and Needs you (the server says so: lib/move.ts), and nothing else changes (its work, branch and conversation stay; a message
// to it brings it back). Undo is offered.
export async function setArchived(id: number, archived: boolean): Promise<void> {
  logAction(archived ? "task.archive" : "task.unarchive", { id });
  // `act` says what went wrong, reads the state and the open task again either way.
  const done = await act(() => api("POST", `/api/tasks/${id}/archive`, { archived }));
  if (!done) return;
  toast(archived ? "Archived. It left the list; its work stays." : "Back in the list.", false,
    { label: "Undo", run: () => void setArchived(id, !archived) });
}
