// The bare call to Workroom's API, below everything that reads or changes something there. What a person does goes
// through `act` or `send` (api.ts), which also say what happened and read the page's state again.

/** A refusal: its words, its status, and what a caller can do about it apart from the words (the answer's `api`). */
export class ApiError extends Error { status = 0; api: Record<string, unknown> | null = null; }

// One call to Workroom's API. A refusal comes back as an error in the server's own words.
export async function api<T = any>(method: "GET" | "POST", path: string, body?: unknown): Promise<T> { // eslint-disable-line @typescript-eslint/no-explicit-any
  const res = await fetch(path, { method, headers: { "content-type": "application/json" }, body: method === "GET" ? undefined : JSON.stringify(body ?? {}) });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) { const e = new ApiError(data.error ?? `${res.status}`); e.status = res.status; e.api = data.api ?? null; throw e; }
  return data as T;
}
