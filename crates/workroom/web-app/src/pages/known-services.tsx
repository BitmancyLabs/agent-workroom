// A short list of services people use, to add as a tool without looking for an address (known-services.json: from each
// service's own help pages, read on the day it says). Nothing on it is added by itself, and showing it asks nothing of
// the internet. Pressing one opens the form of a new tool, filled in, or the row of
// the tool that is there already.
import { ChevronRight, Globe } from "lucide-react";
import { Pill } from "@/components/app/pill";
import type { Tool } from "@/lib/queries";
import { ListCard } from "./accounts-shared";
import LIST from "./known-services.json";

export type KnownService = {
  id: string; name: string; group: string;
  /** What agents can do there, in a few plain words. */
  can: string;
  url: string; needs: "nothing" | "key" | "sign-in";
  /** Where the person gets the key and what to mind about it, or about signing in. */
  how?: string;
  /** The service's own page that names the address, and the day it was read. */
  page: string; read: string;
};
const KNOWN = LIST as KnownService[];
const GROUPS = [...new Set(KNOWN.map((s) => s.group))];

const plain = (url: string) => url.toLowerCase().replace(/\/+$/, "");

export function KnownServices({ tools, onPick, onOpen }: { tools: Tool[]; onPick: (s: KnownService) => void; onOpen: (t: Tool) => void }) {
  const have = (s: KnownService) => tools.find((t) => plain(t.url ?? "") === plain(s.url));
  return (
    <ListCard id="known-services" title="Services you can add">
      <div className="space-y-4 border-t px-2 py-4">
        {GROUPS.map((group) => (
          <section key={group} aria-label={group}>
            <h3 className="px-3 text-xs font-semibold text-muted-foreground">{group}</h3>
            <ul className="mt-1 grid gap-x-4 gap-y-1 @min-[40rem]/main:grid-cols-2 @min-[64rem]/main:grid-cols-3">
              {KNOWN.filter((s) => s.group === group).map((s) => {
                const t = have(s);
                return <KnownRow key={s.id} s={s} added={!!t} onPick={() => (t ? onOpen(t) : onPick(s))} />;
              })}
            </ul>
          </section>
        ))}
      </div>
      <p className="border-t px-5 py-3 text-pretty text-xs text-muted-foreground">
        These are other companies’ services, listed by name. Workroom is not connected with them, and agents reach none until you add it. For any other service, press “Add a tool”.
      </p>
    </ListCard>
  );
}

function KnownRow({ s, added, onPick }: { s: KnownService; added: boolean; onPick: () => void }) {
  return (
    <li data-known={s.id} className="min-w-0">
      <button type="button" onClick={onPick}
        className="flex w-full items-start gap-3 rounded-xl px-3 py-2.5 text-left hover:bg-accent/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring">
        <span className="grid size-10 shrink-0 place-items-center rounded-xl bg-primary/10 text-primary"><Globe className="size-4" /></span>
        <span className="min-w-0 flex-1">
          <span className="block text-sm font-semibold">{s.name}</span>
          <span className="block text-pretty text-xs text-muted-foreground">{s.can}</span>
          <Pill tone={added ? "green" : "muted"} className="mt-1">{added ? "Added" : s.needs === "key" ? "Needs a key" : s.needs === "sign-in" ? "You sign in" : "Needs no key"}</Pill>
        </span>
        <ChevronRight className="mt-3 size-4 shrink-0 text-muted-foreground" aria-hidden />
      </button>
    </li>
  );
}
