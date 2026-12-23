// A page about this whole computer (its accounts, tools, usage, the record) starts with the open organization's part
// and what is no organization's, says that it shows a part, and shows all of it on the person's word: for this visit,
// until they switch organization. With one organization there is nothing to choose, and the line is not there.
import { useState } from "react";
import { Button } from "@/components/ui/button";
import { logAction } from "@/components/workbench/log";
import { usableIn } from "@/lib/accounts";
import { useHere } from "@/lib/here";

export type Scope = {
  // Whether every organization's things are shown.
  all: boolean;
  // Whether a thing of an organization is shown; one that names none is this computer's, and is.
  shows: (org: string | null | undefined) => boolean;
  // The same for a thing only some organizations may use: none named is every one.
  offers: (orgs: string[] | undefined) => boolean;
  // The part asked of the server: "&org=ID", or nothing for all.
  query: string; name: string; many: boolean; flip: () => void;
};

export function useScope(): Scope {
  const here = useHere();
  // For which organization all was asked for: another one opened starts with its own part again.
  const [allFor, setAllFor] = useState<string | null>(null);
  const id = here?.id ?? "default";
  const many = !!here?.many;
  const all = !many || allFor === id;
  return {
    all, many, name: here?.name ?? id, query: all ? "" : `&org=${encodeURIComponent(id)}`,
    shows: (org) => all || !org || !!here?.holdsOrg(org), offers: (orgs) => all || usableIn({ orgs }, id),
    flip: () => { logAction("scope.flip", { all: !all }); setAllFor(all ? null : id); },
  };
}

// `more`: how many things the others have here, where the page knows; with none it has nothing to say. Left out, the
// line says only whose part this is.
export function ScopeLine({ id, scope, more }: { id: string; scope: Scope; more?: number }) {
  if (!scope.many || more === 0) return null;
  return (
    <p className="flex flex-wrap items-center gap-x-2 text-sm text-muted-foreground" data-scope={scope.all ? "all" : "org"}>
      <span>{scope.all ? "Showing every organization." : <>Showing {scope.name}.{more ? <> <span className="wb-num">{more}</span> more in other organizations.</> : null}</>}</span>
      <Button id={id} variant="link" className="h-10 px-1" onClick={scope.flip}>{scope.all ? `Only ${scope.name}` : "Show all"}</Button>
    </p>
  );
}
