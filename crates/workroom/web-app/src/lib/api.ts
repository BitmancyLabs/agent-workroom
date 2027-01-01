import { loadState } from "./appState";
import { api, type ApiError } from "./call";
import { loadConsent } from "./consent";
import { onKeyNotice } from "./keyNotice";
import { queryClient } from "./query";
import { progress, settle, shown, toast, whereNow } from "./toast";

// The bare call is a file of its own (call.ts), below the state and the consent that `act` reads again. What those two
// need of the API they take from there; everything else takes it from here.
export { api, ApiError, at, EVERY } from "./call";
export { takenOut } from "./keyNotice";

// An action that is not answered after this long says so, so that a page that waits (for a busy disk, say) does not look
// as if the press was lost. Not over a note that is still showing, which may say what is under way: it waits for that.
const STILL_MS = 3000;
const STILL = "Still working on it. You need not press it again.";

// Run an action; show what the program answered, refusals included, in its own words. Then everything shown is asked
// for again.
export async function act<T>(fn: () => Promise<T>, okText?: string | null): Promise<T | null> {
  // The note is about the view the action was taken in: an answer that comes after the person left it says nothing there.
  const from = whereNow();
  let still = 0, late: ReturnType<typeof setTimeout>;
  const sayStill = () => {
    if (whereNow() !== from) return;
    if (!shown || shown.gone) still = progress(STILL, true);
    else late = setTimeout(sayStill, 1000);
  };
  // While the notice of a key is up Workroom waits for the person: nothing is said then, and the time starts anew after it.
  const quiet = () => { clearTimeout(late); if (still) settle(still); still = 0; };
  const count = (asking: boolean) => { quiet(); if (!asking) late = setTimeout(sayStill, STILL_MS); };
  const unheard = onKeyNotice(count);
  const answered = () => { unheard(); quiet(); };
  try { const r = await fn(); answered(); if (okText) toast(okText, false, null, from); return r; }
  catch (e) {
    answered();
    const err = e as ApiError;
    toast(err.message, err.status !== 0);
    if (err.status === 409 && /Before you start/.test(err.message)) loadConsent().catch(() => {});
    return null;
  } finally {
    void loadState().catch(() => {});
    void queryClient.invalidateQueries({ queryKey: ["task"] });
  }
}

// A POST whose answer says in words what happened (`said`): the words are shown, a refusal in its own words (by act,
// which also opens "Before you start" when the refusal asks for it), and the parts of the page named by `keys` are read
// again, refused or not. `r` is null when it was refused, and `error` then holds the refusal, for the form that sent it
// to show too. `say` is what is shown when the answer says nothing (null: nothing), or, as a function of the answer,
// what is shown instead of its words. `can`: what the refusal says can be done about it, apart from its words.
export async function send<T extends { said?: string }>(path: string, body: unknown, keys: string[][],
  say: string | null | ((r: T) => string | null) = "Saved."): Promise<{ r: T | null; error: string | null; can: ApiError["api"] }> {
  let error: string | null = null, can: ApiError["api"] = null;
  const from = whereNow();
  const r = await act(async () => {
    try { return await api<T>("POST", path, body); } catch (e) { error = (e as Error).message; can = (e as ApiError).api ?? null; throw e; }
  });
  for (const k of keys) void queryClient.invalidateQueries({ queryKey: k });
  const words = r && (typeof say === "function" ? say(r) : r.said || say);
  if (words) toast(words, false, null, from);
  return { r, error, can };
}
