// The bare call to Workroom's API, below everything that reads or changes something there. What a person does goes
// through `act` or `send` (api.ts), which also say what happened and read the page's state again.
import { askAboutKey, nothingTaken } from "./keyNotice";
import { signInEnded } from "./signin";

/** A refusal: its words, its status, and what a caller can do about it apart from the words (the answer's `api`). Its
 *  status is 0 where the person chose, at the notice of a key, not to send. */
export class ApiError extends Error { status = 0; api: Record<string, unknown> | null = null; }

// How a call is refused when this browser's sign-in ended: 401, 403 once there is no password at all, and 413 for a body
// longer than a browser that is not signed in may send. Each has other causes too, so the server is asked.
const MAY_HAVE_ENDED = [401, 403, 413];

// The organization open on the page, named with every call: the server refuses what is not in it, and answers a list with
// its part. lib/org.ts says which it is.
let open = "default";
export const callsFrom = (org: string) => { open = org; };
export const openNow = () => open;
/** In place of an organization, for a page that shows every one's things: a list with all of them. */
export const EVERY = "*";
/** A call about a thing of an organization that need not be the open one, from a page that shows every organization's:
 *  it names that one. The server refuses a thing that is not in the organization a call names. */
export const at = (org: string, path: string) => `${path}${path.includes("?") ? "&" : "?"}org=${encodeURIComponent(org)}`;
// The organization a call is about: the one its address names (an organization's own files, or `at`), else the open one.
const orgOf = (path: string) => {
  const own = /^\/api\/orgs\/([^/?]+)\/|[?&]org=([^&]*)/.exec(path);
  return own ? decodeURIComponent(own[1] ?? own[2]) : open;
};

// One call to Workroom's API. A refusal comes back as an error in the server's own words. When the sign-in ended, the
// answer waits until the person signed in again: a read is then made again, so no part of the page is replaced by an
// error; a change was not made, and is not made later by itself: its error says so, and the caller keeps what was typed.
// `signal` ends a call nobody waits for any more; it then fails like one that was not answered.
export async function api<T = any>(method: "GET" | "POST", path: string, body?: unknown, signal?: AbortSignal): Promise<T> { // eslint-disable-line @typescript-eslint/no-explicit-any
  const org = orgOf(path);
  const call = () => fetch(path, { method, signal, headers: { "content-type": "application/json", "workroom-org": org }, body: method === "GET" ? undefined : JSON.stringify(body ?? {}) });
  if (method === "POST") nothingTaken();
  let res = await call();
  if (MAY_HAVE_ENDED.includes(res.status) && await signInEnded()) {
    if (method === "POST") { const e = new ApiError("Not done: your sign-in had ended. Do it again now that you are signed in."); e.status = 401; throw e; }
    res = await call();
  }
  // Every answer is JSON. One that is not whole (Workroom went away while it wrote it) is no answer, and never an empty
  // one: a page that takes `{}` for its list breaks. A refusal says enough by its status.
  const data = await res.json().catch((e) => {
    if (!res.ok) return {};
    if (signal?.aborted) throw e;
    throw new Error(`Workroom's answer broke off on its way.${method === "POST" ? " It may be done all the same: look before you do it again." : ""}`);
  });
  if (data.api?.key) {
    const said = await askAboutKey(data.error, data.api.key);
    if (said === "anyway") return api(method, path, { ...(body as object), key_anyway: true }, signal);
    throw new ApiError(said ? "Taken out. Nothing was sent yet." : "Not sent.");
  }
  if (!res.ok) { const e = new ApiError(data.error ?? `${res.status}`); e.status = res.status; e.api = data.api ?? null; throw e; }
  return data as T;
}
