// Signing in to a service on the Tools page, for one that wants that and not a key (POST /api/mcp/ID/connect). Two
// presses: Workroom finds out where the person signs in and shows that place and the rights it asks for, then the
// person opens it. They come back by themselves when this browser is on Workroom's computer; on another device the last
// page cannot open, and its address is pasted here. What comes of it never reaches the page: only that it is there.
import { useEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { ExternalLink, KeyRound, LogIn } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Field, FormDialog, Refusal, TextInput } from "@/components/app/form";
import { api, send } from "@/lib/api";
import { useOrg } from "@/lib/org";
import type { Tool, Tools } from "@/lib/queries";
import { dateTime } from "@/lib/time";
import { lookAt, signInWanted } from "./service-tools";
import { orgsMissing, useOrgNames, WhoseAgents } from "./tool-key";

const KEYS = [["mcp"]];
const pathOf = (id: string) => `/api/mcp/${encodeURIComponent(id)}`;

type Found = { site: string; address: string; rights: string[]; orgs: string[]; back: string; until: number };
type Stage = { stage: "none" | "waiting" | "changing" | "done" | "failed" | "late" | "left"; back?: string; why?: string; details?: string };

/** Is this browser on Workroom's own computer, as far as its address tells? The way back is open there alone. */
const onThisComputer = () => ["localhost", "127.0.0.1", "[::1]"].includes(location.hostname);

/** The right that only means: the sign-in holds on without the person. */
const STAY = "offline_access";

export const signOut = (id: string) => send(`${pathOf(id)}/disconnect`, {}, KEYS);

const ended = (s: Stage): string | null =>
  s.stage === "failed" ? `${s.why}${s.details ? `. ${s.details}` : ""}`
    : s.stage === "late" ? "That took longer than ten minutes, so it was given up."
    : s.stage === "left" || s.stage === "none" ? "It was given up, or begun again somewhere else."
    : null;

/** `onSaved`: signed in, and whether "Before you start" has to be read again. */
export function SignInDialog({ tool, name, onClose, onSaved }: { tool: Tool; name: string; onClose: () => void; onSaved: (consentNeeded: boolean) => void }) {
  const open = useOrg().id;
  const [orgs, setOrgs] = useState<string[]>(() => (tool.orgs?.length ? tool.orgs : [open]));
  const [found, setFound] = useState<Found | null>(null);
  const [opened, setOpened] = useState(false);
  const [pasted, setPasted] = useState("");
  const [busy, setBusy] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);
  const over = useRef(false);

  const heard = async (s: Stage) => {
    if (over.current || !found) return;
    // Another form's, for the same tool: this one is not waited for any more.
    if (s.back && s.back !== found.back) s = { stage: "left" };
    if (s.stage === "done") {
      over.current = true;
      setBusy(true);
      await lookAt(tool.id);
      const now = await api<Tools>("GET", "/api/mcp").catch(() => null);
      onSaved(!!now?.consent_needed);
      return;
    }
    const why = ended(s);
    if (why) { setFound(null); setOpened(false); setPasted(""); setRefused(why); }
  };
  // How far it is, asked for while it is on its way, and at once when the person is back in this tab.
  const stage = useQuery<Stage>({
    queryKey: ["tool-sign-in", tool.id, found?.address], queryFn: () => api("GET", `${pathOf(tool.id)}/connect`), enabled: !!found,
    refetchInterval: 1500, refetchOnWindowFocus: "always", gcTime: 0,
  });
  useEffect(() => { if (found && stage.data) void heard(stage.data); }, [found, stage.data]); // eslint-disable-line react-hooks/exhaustive-deps

  const begin = async () => {
    setRefused(null);
    if (orgsMissing({ orgs })) return;
    setBusy(true);
    const { r, error } = await send<Found & { said?: string }>(`${pathOf(tool.id)}/connect`, { orgs }, [], null);
    setBusy(false);
    if (r) setFound(r); else setRefused(error);
  };
  const finish = async () => {
    setRefused(null); setBusy(true);
    const { r, error } = await send<Stage & { said?: string }>(`${pathOf(tool.id)}/connect/back`, { address: pasted.trim() }, KEYS, null);
    setBusy(false);
    if (r) void heard(r); else setRefused(error);
  };
  const go = () => {
    if (!found) return void begin();
    if (pasted.trim()) return void finish();
    window.open(found.address, "_blank", "noopener,noreferrer");
    setOpened(true);
  };
  const close = () => {
    if (over.current) return;
    if (found) void send(`${pathOf(tool.id)}/connect/stop`, { back: found.back }, [], null);
    onClose();
  };
  const again = !!tool.sign_in, more = tool.sign_in?.more ?? [];
  const rights = found?.rights.filter((r) => r !== STAY) ?? [];
  return (
    <FormDialog id="tool-sign-in-form" open onOpenChange={(o) => !o && close()} busy={busy} onSubmit={go}
      busyText={found ? "Finishing…" : "Asking the service…"} submit={!found ? "Continue" : pasted.trim() ? "Finish" : opened ? "Open it again" : `Open ${found.site}`}
      title={again ? `Sign in to ${name} again` : `Sign in to ${name}`}
      description={found ? undefined : "You sign in on the service’s own page, in your browser. Workroom never sees your password. What the service gives it is kept on Workroom’s computer, away from every agent."}>
      {!found ? (
        <>
          <WhoseAgents orgs={orgs} onChange={setOrgs} error={orgsMissing({ orgs })} what="sign-in" />
          {more.length > 0 && <p data-more className="text-pretty text-sm">This time it also asks for what the service wanted and you had not given: <Rights rights={more} /></p>}
          {tool.key?.set && <p className="text-pretty text-xs text-muted-foreground">The sign-in takes the place of its key, which is deleted here.</p>}
          {!again && <p className="text-pretty text-xs text-muted-foreground">Signed in, agents can do more, so “Before you start” asks you again, and each tool of the service asks you first until you allow it.</p>}
        </>
      ) : (
        <>
          <div id="tool-sign-in-where" className="grid gap-2 rounded-xl border px-4 py-3">
            <p className="text-sm">You sign in at <strong className="break-all">{found.site}</strong>. Is that the service you mean? If not, press Cancel.</p>
            <p className="text-pretty text-xs text-muted-foreground">{rights.length ? <>Workroom asks there for, in the service’s own words: <Rights rights={rights} /></> : "The service does not name what Workroom may do there. Its own page may say more."}
              {found.rights.includes(STAY) && " And to stay signed in."}</p>
          </div>
          {opened && (
            <div className="grid gap-3">
              <p role="status" className="text-sm font-medium">Say yes on the page that opened. This one goes on by itself.</p>
              <Field label="Did the last page not open?" optional
                hint={`${onThisComputer() ? "Then your browser could not reach Workroom." : "On another device than Workroom’s computer it can’t, and that is fine."} Copy the address of that page, which begins with ${found.back}, and paste it here.`}>
                {(p) => <TextInput {...p} name="tool-sign-in-back" mono autoComplete="off" spellCheck={false} value={pasted} onChange={(e) => setPasted(e.target.value)} />}
              </Field>
            </div>
          )}
        </>
      )}
      <Refusal text={refused} />
    </FormDialog>
  );
}

const Rights = ({ rights }: { rights: string[] }) => <>{rights.map((r) => <span key={r} className="mr-1 inline-block max-w-full break-all rounded bg-muted px-1.5 py-0.5 font-mono text-[11px] text-foreground">{r}</span>)}</>;

/** The sign-in in the open row of a service, or that it wants one. */
export function SignInLine({ t, onSignIn, onKey }: { t: Tool; onSignIn: () => void; onKey: () => void }) {
  const names = useOrgNames();
  const s = t.sign_in, wanted = signInWanted(t), orgs = t.orgs ?? [];
  const there = s?.usable && `Signed in${s.site ? ` at ${s.site}` : ""}${s.since ? `, ${dateTime(s.since)}` : ""}.`;
  return (
    <div data-sign-in={!s ? "wanted" : s.usable ? "kept" : "ended"} className="flex flex-wrap items-center gap-x-3 gap-y-1">
      <p className="min-w-0 text-pretty">{[there, wanted?.said, s && (orgs.length ? `It is for the agents of ${names(orgs)}.` : "It is for no organization, so nobody can use it.")].filter(Boolean).join(" ")}</p>
      <Button id={`tool-sign-in-line-${t.id}`} variant={wanted ? "default" : "outline"} className="wb-press h-10 rounded-full px-4 text-xs" onClick={onSignIn}>
        {s ? <LogIn className="size-3.5" /> : <ExternalLink className="size-3.5" />} {s ? "Sign in again" : "Sign in"}
      </Button>
      {!s && <Button id={`tool-key-line-${t.id}`} variant="outline" className="wb-press h-10 rounded-full px-4 text-xs" onClick={onKey}><KeyRound className="size-3.5" /> Give it a key</Button>}
    </div>
  );
}
