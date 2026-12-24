// The key of a service on the Tools page: whether it has one, the form that gives, replaces or moves it to other
// organizations (POST /api/mcp/ID/key), and the fields of it that the form of a new tool uses too. A key goes to the
// server and is never shown again; which organizations' agents it works for is always said, and starts with the open one.
import { useEffect, useState } from "react";
import { ChevronDown, KeyRound, LogIn } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { Field, FormDialog, Refusal, TextInput } from "@/components/app/form";
import { send } from "@/lib/api";
import { orgName } from "@/lib/here";
import { useOrg, useOrgs } from "@/lib/org";
import type { Tool } from "@/lib/queries";
import { dateTime } from "@/lib/time";
import { lookAt } from "./service-tools";

/** What a changed key makes the page read again. */
const KEYS = [["mcp"]];
const pathOf = (id: string) => `/api/mcp/${encodeURIComponent(id)}/key`;
/** The header most services take a key in. */
const USUAL = "authorization";
const listed = (names: string[]) => (names.length < 2 ? names.join("") : `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`);

/** The organizations a key works in, by name: `names(ids)` is "Ours" or "Ours and Theirs". */
export function useOrgNames() {
  const orgs = useOrgs().data?.orgs ?? [];
  return (ids: string[]) => listed(ids.map((id) => { const o = orgs.find((x) => x.id === id); return o ? `“${orgName(o)}”` : id; }));
}

export type KeyForm = { key: string; header: string; orgs: string[] };
type Given = { said?: string; consent_needed?: boolean };

/** Give the tool `id` a key as the form has it, then ask the service what it offers with it. */
export async function giveKey(id: string, f: KeyForm) {
  // The header is always named: one that was emptied goes back to the usual one, not to the one before.
  const body = { orgs: f.orgs, ...(f.key.trim() ? { key: f.key.trim() } : {}), header: f.header.trim() || USUAL };
  const { r, error } = await send<Given>(pathOf(id), body, KEYS);
  if (r) void lookAt(id);
  return { r, error };
}
export const removeKey = (id: string) => send(`${pathOf(id)}/remove`, {}, KEYS);

/** The form as it starts: as it was left (`start`), else with the organizations the key works in now, else the open one. */
export function useKeyForm(tool: Tool | null, start?: KeyForm) {
  const { id } = useOrg();
  return useState<KeyForm>(() => start ?? ({ key: "", header: tool?.key_header === USUAL ? "" : tool?.key_header ?? "", orgs: tool?.orgs?.length ? tool.orgs : [id] }));
}

/** What keeps the form from being sent, in words. */
export const orgsMissing = (f: { orgs: string[] }) => (f.orgs.length ? null : "Choose one at least: for no organization it works for nobody.");

/** The organizations whose agents may use a key or a sign-in. */
export function WhoseAgents({ orgs: picked, onChange, error, what }: { orgs: string[]; onChange: (orgs: string[]) => void; error?: string | null; what: string }) {
  const query = useOrgs();
  // Asked anew each time the form opens: an organization made a moment ago is offered too.
  const { refetch } = query;
  useEffect(() => { void refetch(); }, [refetch]);
  const orgs = query.data?.orgs ?? [];
  const names = useOrgNames();
  const flip = (id: string) => onChange(picked.includes(id) ? picked.filter((x) => x !== id) : [...picked, id]);
  return (
    <div id="tool-key-orgs" role="group" aria-label={`Whose agents may use the ${what}`} className="grid gap-1.5">
      <span className="text-sm font-semibold">Whose agents may use it</span>
      {orgs.length > 1 && (
        <div className="flex flex-wrap gap-1.5">
          {orgs.map((o) => (
            <Button key={o.id} type="button" variant={picked.includes(o.id) ? "default" : "outline"} className="h-10 rounded-full px-4" data-org={o.id}
              aria-pressed={picked.includes(o.id)} onClick={() => flip(o.id)}>{orgName(o)}</Button>
          ))}
        </div>
      )}
      {error ? <p className="text-xs font-medium text-destructive">{error}</p>
        : <p className="text-pretty text-xs text-muted-foreground">Only the agents of the {picked.length === 1 ? "organization" : "organizations"} {names(picked)}. What they do with this tool, the service takes as done by you.</p>}
    </div>
  );
}

/** `optional`: the form can be sent without a key. `wanted`: the service does nothing without one, so it isn't called optional. */
export function KeyFields({ f, set, error, orgsError, hint, optional, wanted }: {
  f: KeyForm; set: (f: KeyForm) => void; error?: string | null; orgsError?: string | null; hint: string; optional?: boolean; wanted?: boolean;
}) {
  return (
    <div className="grid gap-4">
      <Field label="Key" optional={optional && !wanted} error={error ?? null} hint={hint}>
        {(p) => <TextInput {...p} name="tool-key" type="password" mono autoComplete="new-password" spellCheck={false} value={f.key} onChange={(e) => set({ ...f, key: e.target.value })} />}
      </Field>
      {(!optional || f.key) && (
        <>
          <WhoseAgents orgs={f.orgs} onChange={(orgs) => set({ ...f, orgs })} error={orgsError} what="key" />
          <Collapsible defaultOpen={!!f.header && f.header !== USUAL}>
            <CollapsibleTrigger id="tool-key-more" className="group flex min-h-10 items-center gap-1.5 rounded text-sm font-medium focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
              More about the key <ChevronDown className="size-4 text-muted-foreground transition-transform group-data-[panel-open]:rotate-180" aria-hidden />
            </CollapsibleTrigger>
            <CollapsibleContent className="pt-2">
              <Field label="Header" optional hint="The name the key is sent under. Leave this empty unless the service’s help pages name one, such as X-API-Key.">
                {(p) => <TextInput {...p} name="tool-key-header" mono autoComplete="off" spellCheck={false} placeholder="Authorization" value={f.header} onChange={(e) => set({ ...f, header: e.target.value })} />}
              </Field>
            </CollapsibleContent>
          </Collapsible>
        </>
      )}
    </div>
  );
}

/** `refused`: why a key that was given with a new tool was not taken, when the form opens for that. */
export function ToolKeyDialog({ tool, name, start, refused: first = null, onClose, onSaved }: {
  tool: Tool; name: string; start?: KeyForm; refused?: string | null; onClose: () => void; onSaved: (consentNeeded: boolean) => void;
}) {
  const [f, setF] = useKeyForm(tool, start);
  const [tried, setTried] = useState(false);
  const [busy, setBusy] = useState(false);
  const [refused, setRefused] = useState<string | null>(first);
  const k = tool.key;
  // With a key that can be used, its organizations can be changed without giving it again.
  const kept = !!k?.set && k.usable && (f.header.trim().toLowerCase() || USUAL) === tool.key_header;
  const save = async () => {
    setTried(true); setRefused(null);
    if ((!f.key.trim() && !kept) || orgsMissing(f)) return;
    setBusy(true);
    const { r, error } = await giveKey(tool.id, f);
    setBusy(false);
    if (r) onSaved(!!r.consent_needed); else setRefused(error);
  };
  return (
    <FormDialog id="tool-key-form" open onOpenChange={(o) => !o && onClose()} busy={busy} onSubmit={() => void save()}
      title={k?.set ? `The key of ${name}` : `Give ${name} a key`} submit="Save"
      description={<>Workroom keeps it on this computer, away from every agent, and sends it only to <span className="break-all font-mono">{tool.url}</span>. No page shows it again.</>}>
      {k?.set && <p id="tool-key-now" className="text-sm text-muted-foreground">{keySaid(tool)}</p>}
      <KeyFields f={f} set={setF} hint={kept ? "Paste another one to replace it, or leave this empty to keep it." : "The service gives you one, often under Settings or API. If it can, make one for this use alone."}
        error={tried && !f.key.trim() && !kept ? "Paste the key." : null} orgsError={tried ? orgsMissing(f) : null} />
      {!kept && !k?.set && <p className="text-pretty text-xs text-muted-foreground">{tool.sign_in ? "The key takes the place of the sign-in, which is deleted here. " : ""}With a key agents can do more, so “Before you start” asks you again, and each tool of the service asks you first until you allow it.</p>}
      <Refusal text={refused} />
    </FormDialog>
  );
}

/** What is told of a key that is there. */
const keySaid = (t: Tool) => {
  const k = t.key;
  if (!k?.set) return "";
  return `It has a key${k.last4 ? ` ending in ${k.last4}` : ""}${k.set_at ? `, given ${dateTime(k.set_at)}` : ""}${k.usable ? "." : `, which cannot be used: ${k.why}.`}`;
};

/** The key in the open row of a service: that there is one and for whom, or how to give one. */
export function KeyLine({ t, onKey, onSignIn }: { t: Tool; onKey: () => void; onSignIn: () => void }) {
  const names = useOrgNames();
  const orgs = t.orgs ?? [];
  const words = !t.key ? "It is used without a key."
    : !t.key.set ? "Its key or sign-in was taken away. Nothing is sent to it until you give it one."
    : keySaid(t);
  return (
    <div data-key={!t.key ? "none" : t.key.set && t.key.usable ? "kept" : "missing"} className="flex flex-wrap items-center gap-x-3 gap-y-1">
      <p className="min-w-0 text-pretty">{words}{t.key && orgs.length > 0 && ` It is for the agents of ${names(orgs)}.`}{t.key && !orgs.length && " It is for no organization, so nobody can use it."}</p>
      <Button id={`tool-key-line-${t.id}`} variant="outline" className="wb-press h-10 rounded-full px-4 text-xs" onClick={onKey}>
        <KeyRound className="size-3.5" /> {t.key?.set ? "Change" : "Give it a key"}
      </Button>
      {t.key && !t.key.set && <Button id={`tool-sign-in-line-${t.id}`} variant="outline" className="wb-press h-10 rounded-full px-4 text-xs" onClick={onSignIn}><LogIn className="size-3.5" /> Sign in</Button>}
    </div>
  );
}
