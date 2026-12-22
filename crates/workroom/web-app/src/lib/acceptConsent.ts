import { act, api } from "./api";
import { getConsent, loadConsent, setConsent } from "./consent";
import { hide } from "./overlay";
import { checkRecord } from "./record";

// Accepting "Before you start" (consent.ts) is something the person does, so it goes through `act`, which itself reads
// the consent again when a refusal asks for it: that is why it is not in consent.ts, below `act`.
export async function acceptConsent(): Promise<boolean> {
  const r = await act(() => api("POST", "/api/consent", { hash: getConsent()?.hash }), "Accepted. It is in the record.");
  if (r) { setConsent(r); hide("consent"); checkRecord(); return true; }
  await loadConsent(false).catch(() => {});
  return false;
}
