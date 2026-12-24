// Signing this browser out: from the menu beside Settings, and from its line in Settings, Signing in.
import { forgetDrafts } from "../chat/drafts";
import { api } from "../lib/api";
import { toast } from "../lib/toast";

const SIGNED_IN = "workroom.signed-in";

/** A browser that signed in with the page password (the sign-in page marks it: the session cookie is out of the page's
 *  reach, and this user's own browser on the machine never signs in) is offered Sign out. */
export const signedIn = () => { try { return localStorage.getItem(SIGNED_IN) === "1"; } catch { return false; } };

/** Ends the session on the server (POST /api/signout); the page then loads again, which shows the sign-in page. */
export async function signOut() {
  try { await api("POST", "/api/signout"); } catch (e) { return toast((e as Error).message, true); }
  try { localStorage.removeItem(SIGNED_IN); } catch { /* nothing kept */ }
  forgetDrafts();
  location.reload();
}
