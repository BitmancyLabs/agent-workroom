// What saving an account's form does: the requests in their order, and the one value that says how it ended. The
// requests go through the functions the dialog gives (lib/api's `send`, and one call to the account in place), so a
// check can stand in for the server. No key or password is in any value here: a key is sent to the server and kept by
// it, and never held by the save.
import { bodyOf, changedOf, type Form } from "./accountForm";
import { modelNotListed, type Account, type ApiFacts, type KindFacts } from "./accounts";

/** What a change to an account makes the page ask again. */
export const KEYS = [["accounts"], ["agent-programs"]];

export type Saved = { said?: string; account?: { id: string; sign_in_command: string | null }; model_check?: ModelCheck | null };
/** `password`: the server asks for one, and says nothing of its models without it. */
type ModelCheck = { model: string; listed?: boolean; offers?: string[]; password?: "wanted" };
export type PasswordKept = { said?: string; usage?: Account["usage"] };
/** A key that the server refused is said in the form, where it is typed again, and not as something done. */
export const unlessRefused = (r: PasswordKept) => (r.usage?.password === "refused" ? null : r.said || "Saved.");
const checkWords = (c: ModelCheck) => (c.password === "wanted" ? "The server asks for an API key, and none was given." : !c.listed ? modelNotListed(c.model, c.offers) : null);

/** What the save asks Workroom for, each as the dialog asks it today: `send` is lib/api's, with the queries to read
 *  again and what is shown; `post` is one call to the account in place, refusing with what the server said. */
export type SaveCalls = {
  send: <T extends { said?: string }>(path: string, body: unknown, keys: string[][], say: string | null | ((r: T) => string | null)) => Promise<{ r: T | null; error: string | null }>;
  post: (path: string, body: Record<string, unknown>) => Promise<Saved>;
};

/** What the answer after saving shows: the account's id and sign-in command, what the server said, and a note of its
 *  key and of a model it does not list. `added`: it was added as a new account in place of one in use. */
export type SavedWords = { id: string; command: string | null; said: string; keyNote: string | null; modelNote: string | null; offered: boolean; added: boolean };
/** How the save ended. `saved`: nothing for the dialog to show, and it closes. */
export type SaveEnd =
  | { how: "nothing-changed" }
  | { how: "saved" }
  | { how: "saved-with-words"; words: SavedWords }
  | { how: "refused"; words: string }
  | { how: "in-use"; words: string; to: string };

/** What the save was asked for: the offer switches of a new account, or one of the two the question offers where an
 *  account in use would become another program. */
export type SaveAsks = { form: Form; kinds: KindFacts[]; apis: ApiFacts[]; start: Form; calls: SaveCalls } & (
  | { account: Account; chosen: { kind: "switch-anyway" } | { kind: "add-instead" } }
  | { account: Account | null; chosen: { kind: "save"; offer: boolean; useIt: boolean } });

/** What a refusal of the server looks like to the save: its words, and for a refusal that would make the account
 *  another program, the program it would become. */
type Refused = { status?: number; message: string; api?: { switch?: { to?: string } | null } | null };

/** A change of the account in place: refused with the server's words, and `inUse` when the refusal says the account
 *  would become another program. */
async function inPlace(id: string, changed: Record<string, unknown>, calls: SaveCalls): Promise<{ r: Saved | null; error: string | null; inUse: { words: string; to: string } | null }> {
  try {
    return { r: await calls.post(`/api/accounts/${encodeURIComponent(id)}`, changed), error: null, inUse: null };
  } catch (e) {
    const err = e as Refused;
    const sw = err.api?.switch;
    return { r: null, error: err.message, inUse: err.status === 409 && sw ? { words: err.message, to: sw.to ?? "the new program" } : null };
  }
}

/** The account saved, with what the answer after saving shows. */
const said = (words: SavedWords): SaveEnd => ({ how: "saved-with-words", words });

export async function saveAccount(asks: SaveAsks): Promise<SaveEnd> {
  const { form: f, kinds, apis, start, calls } = asks;
  const editing = asks.account !== null;
  // The key a model server asks for, as typed: sent to the account after it is saved, and kept by the server, not here.
  const password = f.way === "server" ? f.password.trim() : "";
  const body = bodyOf(f, kinds, apis);

  // An account in use would become another program: the two the question offers, each one request.
  if (asks.chosen.kind === "switch-anyway") {
    // The question is only offered where an account is in use, so one is there (the union's first case).
    const account = asks.account!;
    const changed = changedOf(body, bodyOf(start, kinds, apis));
    const { r, error } = await inPlace(account.id, { ...changed, fresh: true }, calls);
    if (!r) return { how: "refused", words: error ?? "" };
    return said({ id: account.id, command: r.account?.sign_in_command ?? null, said: r.said ?? "", keyNote: null, modelNote: null, offered: true, added: false });
  }
  if (asks.chosen.kind === "add-instead") {
    const account = asks.account!;
    const program = kinds.find((k) => k.kind === f.kind)?.name ?? f.kind;
    const fresh = Object.fromEntries(Object.entries(body).filter(([, v]) => v !== ""));
    const { r, error } = await calls.send<Saved>("/api/accounts", { ...fresh, label: `${f.label.trim() || account.label} (${program})`, offer: true }, KEYS, null);
    if (!r) return { how: "refused", words: error ?? "" };
    return said({ id: r.account?.id ?? "", command: r.account?.sign_in_command ?? null, said: r.said ?? "", keyNote: null, modelNote: null, offered: true, added: true });
  }

  let r: Saved | null = null, error: string | null = null;
  let id = asks.account?.id ?? "";
  if (editing) {
    const changed = changedOf(body, bodyOf(start, kinds, apis));
    if (!Object.keys(changed).length && !password) return { how: "nothing-changed" };
    if (Object.keys(changed).length) {
      const end = await inPlace(id, changed, calls);
      r = end.r; error = end.error;
      if (!r && end.inUse) return { how: "in-use", words: end.inUse.words, to: end.inUse.to };
    } else r = {};
  } else {
    const fresh = Object.fromEntries(Object.entries(body).filter(([, v]) => v !== ""));
    if (f.id.trim()) fresh.id = f.id.trim();
    const { offer, useIt } = asks.chosen;
    ({ r, error } = await calls.send<Saved>("/api/accounts", { ...fresh, offer, default: offer && useIt }, KEYS, null));
  }
  if (!r) return { how: "refused", words: error ?? "" };
  id = r.account?.id ?? id;
  let keyNote: string | null = null;
  if (!editing && f.way === "key" && f.key.trim()) {
    const k = await calls.send<{ said?: string }>(`/api/accounts/${encodeURIComponent(id)}/key`, { key: f.key.trim() }, KEYS, null);
    keyNote = k.r ? "Its key is kept outside every sandbox." : `The account is saved, but its key was not kept: ${k.error ?? ""}`;
  }
  // The server was asked for its models: a model it does not list is said, and the account is kept as typed.
  let modelNote = r.model_check && !password ? checkWords(r.model_check) : null;
  if (password) {
    const k = await calls.send<PasswordKept>(`/api/accounts/${encodeURIComponent(id)}/key`, { key: password }, KEYS, unlessRefused);
    keyNote = k.r ? k.r.said ?? null : null;
    // The server was asked again with it: what it says now is what counts.
    if (!k.r) modelNote = `The account is saved, but its key was not kept: ${k.error ?? ""}`;
    else if (k.r.usage?.password === "refused") { modelNote = k.r.said ?? "The server didn’t accept the key."; keyNote = null; }
    else if (k.r.usage?.ok && k.r.usage.model_listed === false) modelNote = modelNotListed(f.model.trim(), k.r.usage.models);
  }
  if (editing && !modelNote) return { how: "saved" };
  return said({ id, command: r.account?.sign_in_command ?? null, said: r.said ?? "", keyNote, modelNote, offered: asks.chosen.offer, added: false });
}
