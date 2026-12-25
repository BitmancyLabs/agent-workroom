/** One notice behind the bell, as the server gives it (GET /api/notices, docs/notices.md). */
export type Notice = {
  id: number; key: string; kind: string; task_id: number; room_id: number; title: string; body: string; ts: number;
  read: boolean; open: string; waiting: boolean | null;
  // For an item told ready: where it stands now, when that changed what is left (docs/notices.md).
  now?: "merged" | "done" | "discarded" | "finish" | null; into?: string;
};
