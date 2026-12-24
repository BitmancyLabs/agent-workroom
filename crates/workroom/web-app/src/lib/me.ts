// What the person on this page is called, as the state says it (`me`), and the two answers to the page's question for it.
// Workroom keeps the name with the person, never in this browser: it is there on every device they sign in from.
import { getAppState, setAppState, useAppState } from "./appState";
import { api } from "./call";

export const ASK_NAME = "What should we call you?";

/** `name` is empty when not said; `ask`: they have neither said it nor put the question off. */
export type Me = { name: string; ask: boolean };
export const useMe = (): Me | undefined => useAppState()?.me;

/** The name of who did a step of the record, when it was somebody else who has said one; null for the person here. */
export const otherName = (personId: unknown): string | null => getAppState()?.others?.[String(personId ?? "")] ?? null;

// The answer shows at once; the live connection has the state read again, here and in other tabs.
const take = ({ me }: { me: Me }) => { const st = getAppState(); if (st) setAppState({ ...st, me }); };
/** An empty name takes it away. A refusal is an error in the server's words. */
export const sayName = async (name: string) => take(await api("POST", "/api/me", { name }));
export const nameLater = async () => take(await api("POST", "/api/me/later"));
