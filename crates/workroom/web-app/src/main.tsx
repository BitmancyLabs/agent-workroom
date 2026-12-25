// The page's React program: the whole page. It owns the live connection to Workroom, draws the frame (#app) and draws
// the dialogs and the setup steps into the places index.html keeps for them.
import { CSPProvider } from "@base-ui/react/csp-provider";
import { setNonce } from "get-nonce";
import { createRoot } from "react-dom/client";
import { QueryClientProvider } from "@tanstack/react-query";
import { ErrorBoundary } from "@/components/workbench/error-boundary";
// First of the page's own files: the built page keeps the order they are first imported in, and packs smallest this way.
import { markReady, Shell } from "./shell/Shell";
import { live, type LiveEvent } from "./live";
import { messagesChanged } from "./task/Messages";
import { getAppState, loadState, reloadSoon, setAppState } from "./lib/appState";
import { getConsent, loadConsent, showConsent } from "./lib/consent";
import { fetchSoon, pagesFrom } from "./lib/later";
import { openWhereTheWorkIs, readOrgs } from "./lib/org";
import { queryClient } from "./lib/query";
import { taskChanged, tasksNamingChanged } from "./lib/queries";
import { getBeside, getRoute } from "./lib/route";
import { setTheme, themeChoice } from "./lib/theme";
import { toast } from "./lib/toast";
import { KeyNotice } from "./shell/KeyNotice";
import { SignInAgain } from "./shell/SignIn";
import { startViewport } from "./shell/viewport";
import { firstRun, openSetup } from "./lib/openSetup";
import "./ui.css";

// Components that add a <style> element (a menu's scroll lock) mark it with this response's nonce, so the page's
// rules apply it; style="…" attributes stay refused.
const nonce = document.querySelector<HTMLMetaElement>('meta[name="csp-nonce"]')?.content;
const given = nonce && nonce !== "__CSP_NONCE__" ? nonce : undefined;
if (given) setNonce(given);

setTheme(themeChoice());
startViewport();

pagesFrom(() => import("./pages/registry"));

// A render error anywhere in the page shows a panel with Try again and Reload instead of an empty page.
createRoot(document.getElementById("app")!).render(<ErrorBoundary name="page"><CSPProvider nonce={given}><QueryClientProvider client={queryClient}><Shell /><KeyNotice /><SignInAgain /></QueryClientProvider></CSPProvider></ErrorBoundary>);

// What the live connection says that changes the page's state. The open task follows the connection itself.
function onEvent(e: LiveEvent) {
  // What an agent offers, asked when Workroom starts: the menus of a task that has no report of its own fill now.
  const st = getAppState();
  if (e.kind === "agent_offer" && e.data?.agent && st) setAppState({ ...st, agent_reports: { ...(st.agent_reports ?? {}), [e.data.agent]: e.data.report } });
  // Read again after an offer too: a read under way since before it would take it away.
  if (["state", "ask", "answer", "check", "message", "message_state", "agent_offer"].includes(e.kind)) reloadSoon();
  // Whatever happened to a task, what the page read of it is out of date, also where it does not show now.
  if (typeof e.task_id === "number" && e.task_id > 0) { taskChanged(e.task_id); if (e.kind === "state") tasksNamingChanged(e.task_id); }
  // A line for room moved, a restart was asked for or called off, or a project's settings: it names no task, and any
  // task may wait for it or be shown by them.
  else if (e.kind === "state" && (e.data?.line || e.data?.restart || e.data?.project)) taskChanged();
  // A message between agents sent, given, released or dropped: that item's messages are read again, now where they
  // show, and when they next show where they do not (task/Messages.tsx).
  if ((e.kind === "message" || e.kind === "message_state") && e.task_id) messagesChanged(e.task_id);
  else if (["tool", "say"].includes(e.kind) && [getRoute().view, getBeside()?.route.view].some((v) => v === "overview" || v === "needs")) reloadSoon();
}

async function boot() {
  const orgs = readOrgs();
  // A consent that cannot be read stops no one from seeing their tasks: an agent's start asks for it again anyway.
  await loadConsent(false).catch((e) => toast(`"Before you start" could not be read: ${e.message}`, true));
  let last = 0;
  try { last = (await loadState()).last_event ?? 0; }
  catch (e) { toast(`The program did not answer: ${(e as Error).message}`, true); }
  await orgs;
  await openWhereTheWorkIs().catch(() => {});
  markReady();
  // A first run (no project yet, setup not done or skipped in this browser) opens the setup steps.
  const st = getAppState();
  const consent = getConsent();
  if (firstRun(st)) openSetup();
  else if (consent && !consent.accepted) showConsent();
  // When the connection drops, the page asks for the state again before it reconnects from the last event it has.
  live.listen({ event: onEvent, gap: () => { taskChanged(); return loadState(); } });
  live.start(last);
  fetchSoon();
}
void boot();
