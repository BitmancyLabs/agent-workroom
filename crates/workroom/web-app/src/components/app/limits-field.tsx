// The limits of an organization or of one of its workspaces, in the form of either: one row each, with the same words. An
// organization says of each limit it sets whether its workspaces and projects may be stricter, or whether it is the same
// for everyone. A workspace is offered only what is as strict as its organization or stricter, and reads what that holds it
// to; what is the same for everyone it can only take its own word out of.
import type { ReactNode } from "react";
import { Lock } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Choose, type Option } from "@/lib/Choose";
import { LIMIT_KEYS, valueWords } from "@/lib/levels";
import { RULE_WORDS, settingWords } from "@/lib/settingWords";
import { Segmented } from "./form";

/** The limits set, by key, and which of them are the same for everyone (an organization's alone). */
export type Limits = { limits: Record<string, string>; only: string[] };
export const NO_LIMITS: Limits = { limits: {}, only: [] };

const SANDBOX = "sandbox.off";
// What each limit may hold a value to: the words stricter than no limit at all (docs/agents.md, "Limits only narrow"). Of
// those a workspace has too, the strictest is last.
const LIMIT_WORDS: Record<string, string[]> = {
  "rules.edits": ["ask", "deny"], "rules.commands": ["ask", "deny"], "rules.read_commands": ["ask"], "rules.other_tools": ["ask", "deny"],
  "messages.reach": ["project", "family", "off"], "sessions.reach": ["project", "family", "off"], [SANDBOX]: ["never", "attended"],
};
const strictness = (key: string, word: string | undefined) => LIMIT_WORDS[key].indexOf(word ?? "");
export const limitLabel = (key: string) => RULE_WORDS[key]?.[0] ?? settingWords(key)?.label ?? key;
export const limitWords = (key: string, w: string) => key === "rules.read_commands" && w === "ask" ? "Asks as other commands do" : valueWords(settingWords(key), w);
const most = (key: string, w: string) => `At most: ${limitWords(key, w)}`;

/** What a save asks for: only what was changed in this form, so that what another page saved meanwhile stays. A limit whose
 *  word changed says with it whether it is the same for everyone. */
export function limitChanges(was: Limits, now: Limits): { limits: Record<string, string>; only: Record<string, boolean> } {
  const limits: Record<string, string> = {}, only: Record<string, boolean> = {};
  for (const k of LIMIT_KEYS) {
    const word = now.limits[k] ?? "", changed = word !== (was.limits[k] ?? ""), same = now.only.includes(k);
    if (changed) limits[k] = word;
    if (word && k !== SANDBOX && (changed || same !== was.only.includes(k))) only[k] = same;
  }
  return { limits, only };
}

const Row = ({ k, note, children }: { k: string; note?: string; children: ReactNode }) => (
  <div className="flex min-w-0 flex-wrap items-center justify-between gap-2" data-limit={k}>
    <span className="min-w-0 text-sm">{limitLabel(k)}{note ? <span className="limit-note block text-xs text-muted-foreground">{note}</span> : null}</span>
    {children}
  </div>
);

export function OrgLimits({ value, onChange }: { value: Limits; onChange: (v: Limits) => void }) {
  const set = (k: string, word: string) => onChange({ ...value, limits: { ...value.limits, [k]: word } });
  const same = (k: string, yes: boolean) => onChange({ ...value, only: [...value.only.filter((x) => x !== k), ...(yes ? [k] : [])] });
  return (
    <fieldset id="org-limits" className="flex flex-col gap-2">
      <legend className="text-sm font-medium">Limits for every project in it</legend>
      <p className="text-xs text-muted-foreground">The most its agents may do, whatever a project or this computer allows. A limit only makes things stricter: a project set to ask stays at ask.</p>
      {LIMIT_KEYS.map((k) => (
        <Row key={k} k={k} note={k === SANDBOX ? "Holds for this whole computer, not only for this organization: what runs without a sandbox can reach everything on it." : undefined}>
          <Choose id={`org-limit-${k.replace(".", "-")}`} name={`org-limit-${k}`} variant="field" className="w-56" label={limitLabel(k)}
            options={[["", "No limit"], ...LIMIT_WORDS[k].map((w): Option => [w, most(k, w)])]} value={value.limits[k] ?? ""} onChange={(w) => set(k, w)} />
          {value.limits[k] && k !== SANDBOX ? (
            <Segmented name={`org-only-${k}`} label={`Who may change it: ${limitLabel(k)}`} value={value.only.includes(k) ? "same" : "stricter"} onChange={(v) => same(k, v === "same")}
              options={[{ value: "stricter", label: "Workspaces and projects may be stricter" }, { value: "same", label: "The same for everyone" }]} />
          ) : null}
        </Row>
      ))}
    </fieldset>
  );
}

/** `held`: the organization's name and its limits. `was`: the workspace's own limits as they are saved. */
export function WorkspaceLimits({ held, was, value, onChange }: { held: Limits & { name: string }; was: Limits; value: Limits; onChange: (v: Limits) => void }) {
  const set = (k: string, word: string) => onChange({ ...value, limits: { ...value.limits, [k]: word } });
  const row = (k: string) => {
    // What the organization holds it to, and that in words.
    const cap: string | undefined = held.limits[k], its = cap ? limitWords(k, cap) : "";
    const own = was.limits[k] ?? "", now = value.limits[k] ?? "";
    if (held.only.includes(k)) {
      const counts = strictness(k, own) > strictness(k, cap) ? "It is stricter, so it still holds." : "It changes nothing.";
      return (
        <Row key={k} k={k} note={own ? (now ? `This workspace has a word of its own, ${limitWords(k, own)}. ${counts}` : `Its own word, ${limitWords(k, own)}, is taken out when you save.`) : undefined}>
          <span className="flex min-w-0 flex-wrap items-center gap-2 text-sm">
            <span className="limit-everyone inline-flex min-w-0 items-start gap-1.5"><Lock className="mt-0.5 size-3.5 flex-none text-muted-foreground" aria-hidden /><span className="min-w-0 wrap-anywhere">{`${held.name} sets this for everyone: at most ${its}`}</span></span>
            {/* The same button both ways, so that a keyboard stays where it was. */}
            {own ? <Button type="button" variant="outline" size="sm" className="limit-take-out rounded-full" aria-label={`${now ? "Take it out" : "Keep it"}: ${limitLabel(k)}`} onClick={() => set(k, now ? "" : own)}>{now ? "Take it out" : "Keep it"}</Button> : null}
          </span>
        </Row>
      );
    }
    const words = LIMIT_WORDS[k].filter((w) => strictness(k, w) >= strictness(k, cap));
    // How far agents reach other items is no project's to set: this computer's Settings say it.
    const open = k.endsWith(".reach") ? "as in Settings" : "projects decide";
    const options: Option[] = [["", its ? `Not set: at most ${its}` : `Not set: ${open}`],...words.map((w): Option => [w, most(k, w)])];
    // A word it has from before its organization was stricter is shown for what it is.
    if (own && !words.includes(own)) options.push([own, most(k, own), its ? `${held.name} is stricter` : undefined]);
    return (
      <Row key={k} k={k} note={its ? `${held.name} holds this to at most ${its}.` : undefined}>
        <Choose id={`workspace-limit-${k.replace(".", "-")}`} name={`workspace-limit-${k}`} variant="field" className="w-60" label={limitLabel(k)} options={options} value={now} onChange={(w) => set(k, w)} />
      </Row>
    );
  };
  return (
    <fieldset id="workspace-limits" className="flex flex-col gap-2">
      <legend className="text-sm font-medium">Limits for every project in it</legend>
      <p className="text-xs text-muted-foreground">{`The most its agents may do, whatever a project or this computer allows. A limit only makes things stricter: this workspace can ask for more than ${held.name} does, never for less.`}</p>
      {LIMIT_KEYS.filter((k) => k !== SANDBOX).map(row)}
    </fieldset>
  );
}
