import { useSyncExternalStore } from "react";
import { api } from "./call";
import { byId, hide, show } from "./overlay";

// "Before you start": what Workroom does, in plain words, read once before any agent starts. The server builds the
// text from the settings it runs with and refuses to start an agent until this text, as it reads now, is accepted.
export type Consent = any; // eslint-disable-line @typescript-eslint/no-explicit-any
let consent: Consent = null;
const fns = new Set<() => void>();
export function setConsent(c: Consent) { consent = c; for (const fn of fns) fn(); }
export const getConsent = () => consent;
export function useConsent(): Consent {
  return useSyncExternalStore((fn) => { fns.add(fn); return () => fns.delete(fn); }, () => consent);
}

// Read it again. Not accepted, it is shown (unless the setup steps are open, which show it as one of their steps).
export async function loadConsent(showIt = true) {
  setConsent(await api("GET", "/api/consent"));
  if (!consent.accepted) { if (showIt && byId("setup")?.hidden !== false) showConsent(); }
  else hide("consent");
  return consent;
}
// What a page says when a change lets agents do more than was accepted, and what says it before anything was.
export const ASKS_AGAIN = "What agents may do has changed, so “Before you start” asks you again before the next agent starts.";
export const NOT_READ = "No agent starts until you read “Before you start”.";
/** Read it again and show it, whether or not it was accepted. */
export async function openConsent() {
  await loadConsent(false);
  showConsent();
}
export function showConsent() {
  show("consent");
  // The button is at the end of what is to be read: focusing it must not scroll the reading away.
  setTimeout(() => byId("consent-accept")?.focus({ preventScroll: true }));
}
